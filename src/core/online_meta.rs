use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use sha2::{Digest, Sha256};

use crate::core::lyrics::parse_lrc;
use crate::core::models::LyricsResult;
use crate::core::scanner::save_cover_bytes_and_palette;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct OnlineCandidate {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<f64>,
    pub kugou_id: Option<String>,
    pub kugou_accesskey: Option<String>,
    pub cover_url: Option<String>,
    pub synced_lrc: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EnrichResult {
    pub cover_path: Option<String>,
    pub palette: Option<[String; 3]>,
    pub lyrics: Option<LyricsResult>,
    pub source_label: String,
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

pub fn lyrics_cache_path(lyrics_dir: &Path, track_key: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(track_key.as_bytes());
    let hash = hex::encode(hasher.finalize());
    lyrics_dir.join(format!("{}.lrc", &hash[..24]))
}

#[cfg(windows)]
pub fn to_simplified_chinese(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    const LCMAP_SIMPLIFIED_CHINESE: u32 = 0x0200_0000;
    unsafe extern "system" {
        fn LCMapStringEx(
            lp_locale_name: *const u16,
            dw_map_flags: u32,
            lp_src_str: *const u16,
            cch_src: i32,
            lp_dest_str: *mut u16,
            cch_dest: i32,
            lp_version_information: *const std::ffi::c_void,
            lp_reserved: *const std::ffi::c_void,
            sort_handle: isize,
        ) -> i32;
    }

    let locale: Vec<u16> = "zh-CN\0".encode_utf16().collect();
    let src: Vec<u16> = input.encode_utf16().collect();
    if src.is_empty() {
        return String::new();
    }
    let src_len = src.len() as i32;
    let needed = unsafe {
        LCMapStringEx(
            locale.as_ptr(),
            LCMAP_SIMPLIFIED_CHINESE,
            src.as_ptr(),
            src_len,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if needed <= 0 {
        return input.to_string();
    }
    let mut dst = vec![0u16; needed as usize];
    let written = unsafe {
        LCMapStringEx(
            locale.as_ptr(),
            LCMAP_SIMPLIFIED_CHINESE,
            src.as_ptr(),
            src_len,
            dst.as_mut_ptr(),
            needed,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if written <= 0 {
        return input.to_string();
    }
    let mut result = String::from_utf16_lossy(&dst[..written as usize]);
    // Patch common Traditional variants that Win32 LCMapStringEx keeps due to surname/GBK rules
    const EXTRA_MAP: &[(char, char)] = &[
        ('於', '于'),
        ('臺', '台'),
        ('裏', '里'),
        ('爲', '为'),
        ('衆', '众'),
        ('羣', '群'),
        ('峯', '峰'),
        ('採', '采'),
        ('迴', '回'),
    ];
    if result.chars().any(|c| EXTRA_MAP.iter().any(|(t, _)| *t == c)) {
        result = result
            .chars()
            .map(|c| {
                EXTRA_MAP
                    .iter()
                    .find(|(t, _)| *t == c)
                    .map(|(_, s)| *s)
                    .unwrap_or(c)
            })
            .collect();
    }
    result
}

#[cfg(not(windows))]
pub fn to_simplified_chinese(input: &str) -> String {
    input.to_string()
}

pub fn load_cached_online_lyrics(lyrics_dir: &Path, track_key: &str) -> Option<LyricsResult> {
    let p = lyrics_cache_path(lyrics_dir, track_key);
    if !p.is_file() {
        return None;
    }
    let content = std::fs::read_to_string(p).ok()?;
    if content.trim().is_empty() {
        return None;
    }
    let simplified = to_simplified_chinese(&content);
    Some(parse_lrc(&simplified))
}

fn save_cached_online_lyrics(lyrics_dir: &Path, track_key: &str, raw_lrc: &str) -> String {
    let simplified = to_simplified_chinese(raw_lrc);
    let _ = std::fs::create_dir_all(lyrics_dir);
    let p = lyrics_cache_path(lyrics_dir, track_key);
    let _ = std::fs::write(p, &simplified);
    simplified
}

fn http_get_json(url: &str) -> Option<serde_json::Value> {
    let resp = ureq::get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(6))
        .call()
        .ok()?;
    resp.into_json().ok()
}

fn http_get_bytes(url: &str) -> Option<Vec<u8>> {
    let resp = ureq::get(url)
        .set("User-Agent", UA)
        .timeout(Duration::from_secs(8))
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(10 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// 1. KuGou direct no-login lyric candidate search (krcs.kugou.com)
fn search_kugou(title: &str, artist: &str, duration_secs: f64) -> Vec<OnlineCandidate> {
    let kw = if artist.trim().is_empty() || artist == "未知歌手" {
        title.to_string()
    } else {
        format!("{artist}-{title}")
    };
    let dur_ms = (duration_secs.max(0.0) * 1000.0) as u64;
    let url = format!(
        "https://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword={}&duration={dur_ms}",
        percent_encode(&kw)
    );
    let Some(json) = http_get_json(&url) else {
        return Vec::new();
    };
    let Some(items) = json.get("candidates").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    items
        .iter()
        .take(5)
        .filter_map(|item| {
            let id = item.get("id").and_then(|v| v.as_str())?.to_string();
            let key = item.get("accesskey").and_then(|v| v.as_str())?.to_string();
            let song = item
                .get("song")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(title)
                .to_string();
            let singer = item
                .get("singer")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(artist)
                .to_string();
            let dur = item.get("duration").and_then(|v| v.as_f64()).map(|ms| ms / 1000.0);
            Some(OnlineCandidate {
                source: "酷狗".to_string(),
                title: song,
                artist: singer,
                duration_secs: dur,
                kugou_id: Some(id),
                kugou_accesskey: Some(key),
                cover_url: None,
                synced_lrc: None,
            })
        })
        .collect()
}

/// Download standard .lrc lyrics from KuGou (no login required)
fn download_kugou_lrc(id: &str, accesskey: &str) -> Option<String> {
    let dl_url = format!(
        "https://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={accesskey}&fmt=lrc&charset=utf8"
    );
    let dl_json = http_get_json(&dl_url)?;
    let content_b64 = dl_json.get("content")?.as_str()?;
    let decoded = BASE64.decode(content_b64.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// 2. LRCLIB open-source synced lyrics fallback (no login required)
fn search_lrclib(title: &str, artist: &str) -> Vec<OnlineCandidate> {
    let mut url = format!(
        "https://lrclib.net/api/search?track_name={}",
        percent_encode(title)
    );
    if !artist.trim().is_empty() && artist != "未知歌手" {
        url.push_str(&format!("&artist_name={}", percent_encode(artist)));
    }
    let Some(json) = http_get_json(&url) else {
        return Vec::new();
    };
    let Some(arr) = json.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .take(5)
        .filter_map(|item| {
            let lrc = item
                .get("syncedLyrics")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    item.get("plainLyrics")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                })?
                .to_string();
            Some(OnlineCandidate {
                source: "LRCLIB".to_string(),
                title: item
                    .get("trackName")
                    .and_then(|v| v.as_str())
                    .unwrap_or(title)
                    .to_string(),
                artist: item
                    .get("artistName")
                    .and_then(|v| v.as_str())
                    .unwrap_or(artist)
                    .to_string(),
                duration_secs: item.get("duration").and_then(|v| v.as_f64()),
                kugou_id: None,
                kugou_accesskey: None,
                cover_url: None,
                synced_lrc: Some(lrc),
            })
        })
        .collect()
}

/// 3. iTunes Search API HD cover lookup (no login required, 600x600 artwork)
fn search_itunes_cover(title: &str, artist: &str) -> Option<String> {
    let term = if artist.trim().is_empty() || artist == "未知歌手" {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let url = format!(
        "https://itunes.apple.com/search?term={}&media=music&entity=song&limit=3",
        percent_encode(&term)
    );
    let json = http_get_json(&url)?;
    let first = json.get("results")?.as_array()?.first()?;
    let art = first.get("artworkUrl100")?.as_str()?;
    Some(art.replace("100x100bb", "600x600bb"))
}

/// Search candidates across KuGou + LRCLIB for manual selection in UI.
pub fn search_online_candidates(title: &str, artist: &str, duration_secs: f64) -> Vec<OnlineCandidate> {
    let mut results = search_kugou(title, artist, duration_secs);
    let lrc_results = search_lrclib(title, artist);
    results.extend(lrc_results);
    results
}

/// Apply a selected candidate (download cover & lyrics, save to local cache).
pub fn apply_candidate(
    cand: &OnlineCandidate,
    track_key: &str,
    need_cover: bool,
    covers_dir: &Path,
    lyrics_dir: &Path,
) -> EnrichResult {
    let mut cover_path = None;
    let mut palette = None;
    let mut lyrics = None;

    // 1. Lyrics
    let raw_lrc = if let Some(ref pre) = cand.synced_lrc {
        Some(pre.clone())
    } else if let (Some(id), Some(key)) = (&cand.kugou_id, &cand.kugou_accesskey) {
        download_kugou_lrc(id, key)
    } else {
        None
    };

    if let Some(lrc_text) = raw_lrc {
        let simplified = save_cached_online_lyrics(lyrics_dir, track_key, &lrc_text);
        lyrics = Some(parse_lrc(&simplified));
    }

    // 2. Cover art
    if need_cover {
        let cover_url = cand
            .cover_url
            .clone()
            .or_else(|| search_itunes_cover(&cand.title, &cand.artist));

        if let Some(url) = cover_url {
            if let Some(bytes) = http_get_bytes(&url) {
                if let Some((cp, pal)) = save_cover_bytes_and_palette(&bytes, covers_dir) {
                    cover_path = Some(cp);
                    palette = Some(pal);
                }
            }
        }
    }

    EnrichResult {
        cover_path,
        palette,
        lyrics,
        source_label: cand.source.clone(),
    }
}

/// Automatic one-shot background enrichment for tracks missing cover or lyrics.
pub fn auto_enrich_track(
    title: &str,
    artist: &str,
    duration_secs: f64,
    track_key: &str,
    need_cover: bool,
    need_lyrics: bool,
    covers_dir: &Path,
    lyrics_dir: &Path,
) -> Option<EnrichResult> {
    if !need_cover && !need_lyrics {
        return None;
    }

    let mut cover_path = None;
    let mut palette = None;
    let mut lyrics = None;
    let mut source_label = String::new();

    // 1. KuGou synced .lrc lyrics (no login)
    if need_lyrics {
        let kg_list = search_kugou(title, artist, duration_secs);
        let best_kg = kg_list.iter().min_by_key(|c| {
            let d = c.duration_secs.unwrap_or(duration_secs);
            ((d - duration_secs).abs() * 10.0) as u64
        });
        if let Some(cand) = best_kg {
            if let (Some(id), Some(key)) = (&cand.kugou_id, &cand.kugou_accesskey) {
                if let Some(lrc_text) = download_kugou_lrc(id, key) {
                    let simplified = save_cached_online_lyrics(lyrics_dir, track_key, &lrc_text);
                    lyrics = Some(parse_lrc(&simplified));
                    source_label = "酷狗".to_string();
                }
            }
        }
    }

    // 2. Fallback to LRCLIB for lyrics
    if need_lyrics && lyrics.is_none() {
        if let Some(cand) = search_lrclib(title, artist).into_iter().next() {
            if let Some(lrc_text) = cand.synced_lrc {
                let simplified = save_cached_online_lyrics(lyrics_dir, track_key, &lrc_text);
                lyrics = Some(parse_lrc(&simplified));
                source_label = "LRCLIB".to_string();
            }
        }
    }

    // 3. iTunes Search API for HD 600x600 album cover
    if need_cover {
        if let Some(url) = search_itunes_cover(title, artist) {
            if let Some(bytes) = http_get_bytes(&url) {
                if let Some((cp, pal)) = save_cover_bytes_and_palette(&bytes, covers_dir) {
                    cover_path = Some(cp);
                    palette = Some(pal);
                    if source_label.is_empty() {
                        source_label = "iTunes".to_string();
                    }
                }
            }
        }
    }

    if cover_path.is_none() && lyrics.is_none() {
        None
    } else {
        Some(EnrichResult {
            cover_path,
            palette,
            lyrics,
            source_label,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_traditional_to_simplified_chinese() {
        let input = "[00:15.20]燒烤店的老闆說 '嗨，美女來坐坐'\n[00:20.00]回到十平的房間 一點逼仄擠著油脂味\n[00:25.00]緣起緣滅於唾液腸胃";
        let out = to_simplified_chinese(input);
        println!("Converted:\n{out}");
        assert!(out.contains("[00:15.20]烧烤店的老板说 '嗨，美女来坐坐'"));
        assert!(out.contains("回到十平的房间 一点逼仄挤着油脂味"));
        assert!(out.contains("缘起缘灭于唾液肠胃"));
    }

    #[test]
    fn test_live_kugou_no_login_search_and_lrc() {
        let cands = search_kugou("五块钱的伞", "ChiliChill", 218.0);
        println!("KuGou candidates: {}", cands.len());
        assert!(!cands.is_empty(), "Expected KuGou candidates");
        let first = &cands[0];
        println!("Top match: {} - {}", first.title, first.artist);
        let lrc = download_kugou_lrc(
            first.kugou_id.as_deref().unwrap(),
            first.kugou_accesskey.as_deref().unwrap(),
        )
        .expect("Should download KuGou LRC without login");
        let parsed = parse_lrc(&lrc);
        println!("Downloaded LRC: {} synced={} lines={}", lrc.len(), parsed.synced, parsed.lines.len());
        assert!(parsed.synced && parsed.lines.len() > 5);
    }
}
