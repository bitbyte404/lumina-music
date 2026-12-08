use std::path::Path;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};

use crate::core::db::Database;
use crate::core::models::{CdDiscInfo, CdDriveInfo, Track, TrackSource};
use crate::core::scanner::save_cover_bytes_and_palette;

pub const SECTOR_SIZE: usize = 2352;
pub const SECTORS_PER_SECOND: f64 = 75.0;

#[derive(Debug, Clone)]
pub struct RawCdTrack {
    pub track_number: u8,
    pub start_lba: u32,
    pub end_lba: u32,
    pub duration_secs: f64,
}

#[derive(Debug, Clone)]
pub struct RawCdToc {
    pub disc_id: String,
    pub tracks: Vec<RawCdTrack>,
}

#[cfg(target_os = "windows")]
pub mod win {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use super::{RawCdToc, RawCdTrack, SECTOR_SIZE, SECTORS_PER_SECOND, compute_musicbrainz_disc_id};
    use crate::core::models::CdDriveInfo;

    pub type Handle = *mut c_void;
    pub const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;

    const DRIVE_CDROM: u32 = 5;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;

    const IOCTL_CDROM_READ_TOC: u32 = 0x0002_4000;
    const IOCTL_CDROM_RAW_READ: u32 = 0x0002_403E;
    const IOCTL_STORAGE_CHECK_VERIFY: u32 = 0x002D_4800;
    const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;
    const TRACK_MODE_CDDA: u32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TrackData {
        reserved: u8,
        control_adr: u8,
        track_number: u8,
        reserved1: u8,
        address: [u8; 4],
    }

    #[repr(C)]
    struct CdromToc {
        length: [u8; 2],
        first_track: u8,
        last_track: u8,
        track_data: [TrackData; 100],
    }

    #[repr(C)]
    struct RawReadInfo {
        disk_offset: i64,
        sector_count: u32,
        track_mode: u32,
    }

    unsafe extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: Handle,
        ) -> Handle;
        fn DeviceIoControl(
            h_device: Handle,
            dw_io_control_code: u32,
            lp_in_buffer: *const c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    pub struct DriveHandle(Handle);

    // Safe to move into the dedicated audio thread; each playback opens its own handle.
    unsafe impl Send for DriveHandle {}

    impl DriveHandle {
        pub fn open(drive: &str) -> Result<Self, String> {
            let trimmed = drive.trim_end_matches('\\').trim_end_matches(':');
            let dev_path: Vec<u16> = format!("\\\\.\\{trimmed}:\0").encode_utf16().collect();
            let handle = unsafe {
                CreateFileW(
                    dev_path.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    null_mut(),
                    OPEN_EXISTING,
                    0,
                    null_mut(),
                )
            };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(format!("无法打开光驱 {trimmed}:"));
            }
            Ok(Self(handle))
        }

        pub fn has_media(&self) -> bool {
            let mut returned: u32 = 0;
            let ok = unsafe {
                DeviceIoControl(
                    self.0,
                    IOCTL_STORAGE_CHECK_VERIFY,
                    null_mut(),
                    0,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                )
            };
            ok != 0
        }

        pub fn eject(&self) -> Result<(), String> {
            let mut returned: u32 = 0;
            let ok = unsafe {
                DeviceIoControl(
                    self.0,
                    IOCTL_STORAGE_EJECT_MEDIA,
                    null_mut(),
                    0,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                )
            };
            if ok == 0 {
                Err("弹出光驱失败".to_string())
            } else {
                Ok(())
            }
        }

        pub fn read_raw_sectors(&self, start_lba: u32, count: u32, out: &mut [u8]) -> Result<usize, String> {
            let expected = (count as usize) * SECTOR_SIZE;
            if out.len() < expected {
                return Err("Buffer too small for raw CD sectors".to_string());
            }
            let info = RawReadInfo {
                // Windows RAW_READ_INFO DiskOffset is ALWAYS lba * 2048
                disk_offset: (start_lba as i64) * 2048,
                sector_count: count,
                track_mode: TRACK_MODE_CDDA,
            };
            let mut returned: u32 = 0;
            let ok = unsafe {
                DeviceIoControl(
                    self.0,
                    IOCTL_CDROM_RAW_READ,
                    (&info as *const RawReadInfo).cast(),
                    std::mem::size_of::<RawReadInfo>() as u32,
                    out.as_mut_ptr().cast(),
                    expected as u32,
                    &mut returned,
                    null_mut(),
                )
            };
            if ok == 0 {
                Err(format!("读取 CD 扇区失败 (LBA={start_lba}, count={count})"))
            } else {
                Ok(returned as usize)
            }
        }
    }

    impl Drop for DriveHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn msf_to_frames(addr: [u8; 4]) -> u32 {
        (addr[1] as u32) * 60 * 75 + (addr[2] as u32) * 75 + (addr[3] as u32)
    }

    pub fn detect_cd_drives() -> Vec<CdDriveInfo> {
        let mut drives = Vec::new();
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u8 {
            if (mask & (1 << i)) == 0 {
                continue;
            }
            let letter = (b'A' + i) as char;
            let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            let drive_type = unsafe { GetDriveTypeW(root.as_ptr()) };
            if drive_type == DRIVE_CDROM {
                let drive = format!("{letter}:");
                let has_disc = DriveHandle::open(&drive)
                    .map(|h| h.has_media())
                    .unwrap_or(false);
                drives.push(CdDriveInfo {
                    drive: drive.clone(),
                    label: format!("Audio CD ({drive})"),
                    has_disc,
                });
            }
        }
        drives
    }

    pub fn read_toc(drive: &str) -> Result<RawCdToc, String> {
        let handle = DriveHandle::open(drive)?;
        let mut toc: CdromToc = unsafe { std::mem::zeroed() };
        let mut returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                handle.0,
                IOCTL_CDROM_READ_TOC,
                null_mut(),
                0,
                (&mut toc as *mut CdromToc).cast(),
                std::mem::size_of::<CdromToc>() as u32,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err("未检测到光盘或无法读取 CD TOC".to_string());
        }

        let first = toc.first_track;
        let last = toc.last_track;
        if first == 0 || last < first {
            return Err("光盘不包含有效音轨".to_string());
        }

        let total_entries = ((last - first) as usize + 2).min(100);
        let mut audio_starts: Vec<(u8, u32)> = Vec::new();
        let mut leadout_frames: u32 = 0;

        for idx in 0..total_entries {
            let entry = toc.track_data[idx];
            let frames = msf_to_frames(entry.address);
            if entry.track_number == 0xAA {
                leadout_frames = frames;
                break;
            }
            let is_data = (entry.control_adr & 0x04) != 0;
            if !is_data && entry.track_number >= first && entry.track_number <= last {
                audio_starts.push((entry.track_number, frames));
            }
        }

        if audio_starts.is_empty() || leadout_frames == 0 {
            return Err("此光盘不是标准 Audio CD（未找到音频轨）".to_string());
        }

        let first_audio = audio_starts.first().unwrap().0;
        let last_audio = audio_starts.last().unwrap().0;
        let offsets: Vec<u32> = audio_starts.iter().map(|(_, f)| *f).collect();
        let disc_id = compute_musicbrainz_disc_id(first_audio, last_audio, leadout_frames, &offsets);

        let mut tracks = Vec::with_capacity(audio_starts.len());
        for i in 0..audio_starts.len() {
            let (track_num, start_frames) = audio_starts[i];
            let next_frames = if i + 1 < audio_starts.len() {
                audio_starts[i + 1].1
            } else {
                leadout_frames
            };
            let start_lba = start_frames.saturating_sub(150);
            let end_lba = next_frames.saturating_sub(150);
            let sectors = end_lba.saturating_sub(start_lba);
            tracks.push(RawCdTrack {
                track_number: track_num,
                start_lba,
                end_lba,
                duration_secs: sectors as f64 / SECTORS_PER_SECOND,
            });
        }

        Ok(RawCdToc {
            disc_id,
            tracks,
        })
    }

    pub fn eject_drive(drive: &str) -> Result<(), String> {
        let handle = DriveHandle::open(drive)?;
        handle.eject()
    }
}

pub fn compute_musicbrainz_disc_id(
    first_track: u8,
    last_track: u8,
    leadout_offset: u32,
    track_offsets: &[u32],
) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("{first_track:02X}").as_bytes());
    hasher.update(format!("{last_track:02X}").as_bytes());
    hasher.update(format!("{leadout_offset:08X}").as_bytes());

    for i in 0..99usize {
        let offset = track_offsets.get(i).copied().unwrap_or(0);
        hasher.update(format!("{offset:08X}").as_bytes());
    }

    let digest = hasher.finalize();
    BASE64
        .encode(digest)
        .replace('+', ".")
        .replace('/', "_")
        .replace('=', "-")
}

pub fn list_cd_drives() -> Vec<CdDriveInfo> {
    #[cfg(target_os = "windows")]
    {
        win::detect_cd_drives()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

pub fn eject_cd_drive(drive: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::eject_drive(drive)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = drive;
        Err("当前系统暂不支持弹出光驱".to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedCdMeta {
    pub album: String,
    pub artist: String,
    pub year: Option<u32>,
    pub cover_path: Option<String>,
    pub palette: [String; 3],
    pub track_titles: Vec<String>,
}

fn fetch_musicbrainz_meta(disc_id: &str, track_count: usize, covers_dir: &Path) -> Option<CachedCdMeta> {
    let url = format!(
        "https://musicbrainz.org/ws/2/discid/{disc_id}?inc=artists+recordings&fmt=json"
    );
    let resp = ureq::get(&url)
        .set("User-Agent", "LuminaMusic/0.1.0 (https://github.com/bitbyte404)")
        .timeout(std::time::Duration::from_secs(6))
        .call()
        .ok()?;
    let json: serde_json::Value = resp.into_json().ok()?;
    let release = json.get("releases")?.as_array()?.first()?;

    let release_id = release.get("id").and_then(|v| v.as_str());
    let album = release
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Audio CD")
        .to_string();
    let artist = release
        .get("artist-credit")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("name").and_then(|v| v.as_str()))
        .unwrap_or("未知歌手")
        .to_string();
    let year = release
        .get("date")
        .and_then(|v| v.as_str())
        .and_then(|d| d.get(0..4))
        .and_then(|y| y.parse::<u32>().ok());

    let mut track_titles: Vec<String> = Vec::new();
    if let Some(media) = release.get("media").and_then(|v| v.as_array()) {
        'outer: for m in media {
            if let Some(tracks) = m.get("tracks").and_then(|v| v.as_array()) {
                if tracks.len() == track_count {
                    for t in tracks {
                        let title = t
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Track")
                            .to_string();
                        track_titles.push(title);
                    }
                    break 'outer;
                }
            }
        }
    }

    // Attempt to fetch album cover from Cover Art Archive
    let mut cover_path: Option<String> = None;
    let mut palette = [
        "#38bdf8".to_string(),
        "#818cf8".to_string(),
        "#0f172a".to_string(),
    ];
    if let Some(mbid) = release_id {
        let cover_url = format!("https://coverartarchive.org/release/{mbid}/front-500");
        if let Ok(c_resp) = ureq::get(&cover_url)
            .set("User-Agent", "LuminaMusic/0.1.0 (https://github.com/bitbyte404)")
            .timeout(std::time::Duration::from_secs(6))
            .call()
        {
            let mut bytes = Vec::new();
            if std::io::Read::read_to_end(&mut c_resp.into_reader(), &mut bytes).is_ok()
                && !bytes.is_empty()
            {
                if let Some((cp, pal)) = save_cover_bytes_and_palette(&bytes, covers_dir) {
                    cover_path = Some(cp);
                    palette = pal;
                }
            }
        }
    }

    Some(CachedCdMeta {
        album,
        artist,
        year,
        cover_path,
        palette,
        track_titles,
    })
}

pub fn load_cd_disc(drive: &str, db: &Database, covers_dir: &Path) -> Result<CdDiscInfo, String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (drive, db, covers_dir);
        return Err("当前系统暂不支持物理 Audio CD 读取".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let toc = win::read_toc(drive)?;

        // 1. Check local SQLite cd_cache first (instant offline load)
        let meta = if let Some(cached) = db.get_cd_cache(&toc.disc_id)? {
            Some(cached)
        } else {
            // 2. Online MusicBrainz DiscID + Cover Art Archive lookup
            let fetched = fetch_musicbrainz_meta(&toc.disc_id, toc.tracks.len(), covers_dir);
            if let Some(ref m) = fetched {
                let _ = db.save_cd_cache(&toc.disc_id, m);
            }
            fetched
        };

        let album = meta
            .as_ref()
            .map(|m| m.album.clone())
            .unwrap_or_else(|| format!("Audio CD ({drive})"));
        let artist = meta
            .as_ref()
            .map(|m| m.artist.clone())
            .unwrap_or_else(|| "未知歌手".to_string());
        let year = meta.as_ref().and_then(|m| m.year);
        let cover_path = meta.as_ref().and_then(|m| m.cover_path.clone());
        let palette = meta.as_ref().map(|m| m.palette.clone()).unwrap_or_else(|| {
            [
                "#d6d3d1".to_string(),
                "#57534e".to_string(),
                "#141416".to_string(),
            ]
        });

        let tracks: Vec<Track> = toc
            .tracks
            .iter()
            .enumerate()
            .map(|(idx, rt)| {
                let title = meta
                    .as_ref()
                    .and_then(|m| m.track_titles.get(idx))
                    .cloned()
                    .unwrap_or_else(|| format!("Track {:02}", rt.track_number));
                // Negative synthetic track IDs keep CD tracks distinct from SQLite positive IDs
                let synthetic_id = -1000 - (rt.track_number as i64);
                Track {
                    id: synthetic_id,
                    source: TrackSource::AudioCd {
                        drive: drive.to_string(),
                        disc_id: toc.disc_id.clone(),
                        track_number: rt.track_number,
                        start_lba: rt.start_lba,
                        end_lba: rt.end_lba,
                    },
                    path: format!("cdda://{drive}/track/{}", rt.track_number),
                    title,
                    artist: artist.clone(),
                    album: album.clone(),
                    duration_secs: rt.duration_secs,
                    track_number: Some(rt.track_number as u32),
                    year,
                    format: "CDDA".to_string(),
                    sample_rate: Some(44100),
                    bit_depth: Some(16),
                    cover_path: cover_path.clone(),
                    palette: palette.clone(),
                    is_favorite: false,
                    added_at: 0,
                }
            })
            .collect();

        Ok(CdDiscInfo {
            drive: drive.to_string(),
            disc_id: toc.disc_id,
            album,
            artist,
            year,
            cover_path,
            palette,
            tracks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_live_cd_drive_and_toc_if_present() {
        let drives = list_cd_drives();
        println!("Detected CD drives: {drives:?}");
        if let Some(d) = drives.iter().find(|x| x.has_disc) {
            #[cfg(target_os = "windows")]
            {
                let toc = win::read_toc(&d.drive).expect("Should read TOC from inserted Audio CD");
                println!(
                    "DiscID={} tracks={} first_lba={}..{}",
                    toc.disc_id,
                    toc.tracks.len(),
                    toc.tracks[0].start_lba,
                    toc.tracks[0].end_lba
                );
                assert!(!toc.tracks.is_empty());
                assert_eq!(toc.disc_id.len(), 28);

                // Verify reading first 4 raw Red Book PCM sectors from Track 1
                let handle = win::DriveHandle::open(&d.drive).expect("Open drive");
                let mut buf = vec![0u8; 4 * SECTOR_SIZE];
                let bytes = handle
                    .read_raw_sectors(toc.tracks[0].start_lba, 4, &mut buf)
                    .expect("Read raw CD-DA sectors");
                assert_eq!(bytes, 4 * SECTOR_SIZE);
                println!("Successfully read {bytes} raw CD-DA PCM bytes from {}", d.drive);
            }
        }
    }
}
