use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TrackSource {
    LocalFile {
        path: String,
    },
    AudioCd {
        drive: String,
        disc_id: String,
        track_number: u8,
        start_lba: u32,
        end_lba: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    pub source: TrackSource,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: f64,
    pub track_number: Option<u32>,
    pub year: Option<u32>,
    pub format: String,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub cover_path: Option<String>,
    pub palette: [String; 3],
    pub is_favorite: bool,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicFolder {
    pub id: i64,
    pub path: String,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_secs: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsResult {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
    pub raw_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSummary {
    pub scanned_files: usize,
    pub imported_tracks: usize,
    pub skipped_files: usize,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackProgressEvent {
    pub track_id: Option<i64>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub is_playing: bool,
    pub ended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdDriveInfo {
    pub drive: String,
    pub label: String,
    pub has_disc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdDiscInfo {
    pub drive: String,
    pub disc_id: String,
    pub album: String,
    pub artist: String,
    pub year: Option<u32>,
    pub cover_path: Option<String>,
    pub palette: [String; 3],
    pub tracks: Vec<Track>,
}
