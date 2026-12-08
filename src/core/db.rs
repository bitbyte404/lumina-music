use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::core::models::{MusicFolder, Playlist, Track, TrackSource};

pub struct Database {
    conn: Mutex<Connection>,
}

fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn default_palette() -> [String; 3] {
    [
        "#38bdf8".to_string(),
        "#6366f1".to_string(),
        "#0f172a".to_string(),
    ]
}

fn parse_palette(raw: Option<String>) -> [String; 3] {
    raw.and_then(|s| serde_json::from_str::<[String; 3]>(&s).ok())
        .unwrap_or_else(default_palette)
}

fn row_to_track(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    let path: String = row.get(1)?;
    let source = TrackSource::LocalFile { path: path.clone() };
    let palette_raw: Option<String> = row.get(11)?;
    let fav: i64 = row.get(12)?;
    Ok(Track {
        id: row.get(0)?,
        source,
        path,
        title: row.get(2)?,
        artist: row.get(3)?,
        album: row.get(4)?,
        duration_secs: row.get(5)?,
        track_number: row.get(6)?,
        year: row.get(7)?,
        format: row.get(8)?,
        sample_rate: row.get(9)?,
        bit_depth: row.get(10)?,
        cover_path: row.get(14)?,
        palette: parse_palette(palette_raw),
        is_favorite: fav != 0,
        added_at: row.get(13)?,
    })
}

const TRACK_SELECT: &str = "
    SELECT id, path, title, artist, album, duration_secs, track_number, year,
           format, sample_rate, bit_depth, palette_json, is_favorite, added_at, cover_path
    FROM tracks
";

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create db dir: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("Failed to open sqlite: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                duration_secs REAL NOT NULL DEFAULT 0,
                track_number INTEGER,
                year INTEGER,
                format TEXT NOT NULL DEFAULT 'AUDIO',
                sample_rate INTEGER,
                bit_depth INTEGER,
                cover_path TEXT,
                palette_json TEXT,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL,
                last_played_at INTEGER
            );

            CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album);
            CREATE INDEX IF NOT EXISTS idx_tracks_last_played ON tracks(last_played_at);

            CREATE TABLE IF NOT EXISTS folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                added_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS playlist_tracks (
                playlist_id INTEGER NOT NULL,
                track_id INTEGER NOT NULL,
                position INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (playlist_id, track_id),
                FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE,
                FOREIGN KEY (track_id) REFERENCES tracks(id) ON DELETE CASCADE
            );

            -- Pre-created for Phase 6 Audio CD DiscID offline metadata caching
            CREATE TABLE IF NOT EXISTS cd_cache (
                disc_id TEXT PRIMARY KEY,
                album TEXT NOT NULL,
                artist TEXT NOT NULL,
                year INTEGER,
                cover_path TEXT,
                palette_json TEXT,
                tracks_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| format!("Failed to initialize schema: {e}"))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_track(
        &self,
        path: &str,
        title: &str,
        artist: &str,
        album: &str,
        duration_secs: f64,
        track_number: Option<u32>,
        year: Option<u32>,
        format: &str,
        sample_rate: Option<u32>,
        bit_depth: Option<u32>,
        cover_path: Option<&str>,
        palette: &[String; 3],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let palette_json = serde_json::to_string(palette).unwrap_or_default();
        conn.execute(
            "
            INSERT INTO tracks (
                path, title, artist, album, duration_secs, track_number, year,
                format, sample_rate, bit_depth, cover_path, palette_json, added_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(path) DO UPDATE SET
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                duration_secs = excluded.duration_secs,
                track_number = excluded.track_number,
                year = excluded.year,
                format = excluded.format,
                sample_rate = excluded.sample_rate,
                bit_depth = excluded.bit_depth,
                cover_path = COALESCE(excluded.cover_path, tracks.cover_path),
                palette_json = excluded.palette_json
            ",
            params![
                path,
                title,
                artist,
                album,
                duration_secs,
                track_number,
                year,
                format,
                sample_rate,
                bit_depth,
                cover_path,
                palette_json,
                now_ts()
            ],
        )
        .map_err(|e| format!("upsert_track failed: {e}"))?;
        Ok(())
    }

    pub fn list_tracks(&self) -> Result<Vec<Track>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(&format!("{TRACK_SELECT} ORDER BY added_at DESC, album ASC, track_number ASC, title ASC"))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], row_to_track)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn list_recent_tracks(&self, limit: i64) -> Result<Vec<Track>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(&format!(
                "{TRACK_SELECT} WHERE last_played_at IS NOT NULL ORDER BY last_played_at DESC LIMIT ?1"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], row_to_track)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn toggle_favorite(&self, track_id: i64) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let current: Option<i64> = conn
            .query_row(
                "SELECT is_favorite FROM tracks WHERE id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let next = if current.unwrap_or(0) == 0 { 1 } else { 0 };
        conn.execute(
            "UPDATE tracks SET is_favorite = ?1 WHERE id = ?2",
            params![next, track_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(next != 0)
    }

    pub fn mark_played(&self, track_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE tracks SET last_played_at = ?1 WHERE id = ?2",
            params![now_ts(), track_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_track_cover(
        &self,
        track_id: i64,
        cover_path: &str,
        palette: &[String; 3],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let palette_json = serde_json::to_string(palette).unwrap_or_default();
        conn.execute(
            "UPDATE tracks SET cover_path = ?1, palette_json = ?2 WHERE id = ?3",
            params![cover_path, palette_json, track_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_folder(&self, path: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO folders (path, added_at) VALUES (?1, ?2)",
            params![path, now_ts()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_folders(&self) -> Result<Vec<MusicFolder>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, path, added_at FROM folders ORDER BY added_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(MusicFolder {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    added_at: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn remove_folder(&self, folder_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let folder_path: Option<String> = conn
            .query_row(
                "SELECT path FROM folders WHERE id = ?1",
                params![folder_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM folders WHERE id = ?1", params![folder_id])
            .map_err(|e| e.to_string())?;
        if let Some(p) = folder_path {
            let prefix = format!("{p}%");
            conn.execute("DELETE FROM tracks WHERE path LIKE ?1", params![prefix])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn list_playlists(&self) -> Result<Vec<Playlist>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "
                SELECT p.id, p.name, COUNT(pt.track_id) as track_count, p.created_at
                FROM playlists p
                LEFT JOIN playlist_tracks pt ON p.id = pt.playlist_id
                GROUP BY p.id
                ORDER BY p.created_at DESC
                ",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Playlist {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    track_count: row.get(2)?,
                    created_at: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Playlist name cannot be empty".to_string());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let ts = now_ts();
        conn.execute(
            "INSERT INTO playlists (name, created_at) VALUES (?1, ?2)",
            params![trimmed, ts],
        )
        .map_err(|e| e.to_string())?;
        let id = conn.last_insert_rowid();
        Ok(Playlist {
            id,
            name: trimmed.to_string(),
            track_count: 0,
            created_at: ts,
        })
    }

    pub fn delete_playlist(&self, playlist_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM playlists WHERE id = ?1", params![playlist_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_track_to_playlist(&self, playlist_id: i64, track_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let max_pos: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) FROM playlist_tracks WHERE playlist_id = ?1",
                params![playlist_id],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        conn.execute(
            "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position) VALUES (?1, ?2, ?3)",
            params![playlist_id, track_id, max_pos + 1],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn remove_track_from_playlist(&self, playlist_id: i64, track_id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
            params![playlist_id, track_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> Result<Vec<Track>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "
                SELECT t.id, t.path, t.title, t.artist, t.album, t.duration_secs, t.track_number,
                       t.year, t.format, t.sample_rate, t.bit_depth, t.palette_json,
                       t.is_favorite, t.added_at, t.cover_path
                FROM tracks t
                INNER JOIN playlist_tracks pt ON pt.track_id = t.id
                WHERE pt.playlist_id = ?1
                ORDER BY pt.position ASC
                ",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![playlist_id], row_to_track)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }

    pub fn clear_library(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            DELETE FROM playlist_tracks;
            DELETE FROM tracks;
            DELETE FROM folders;
            ",
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_cd_cache(&self, disc_id: &str) -> Result<Option<crate::core::cd::CachedCdMeta>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row = conn
            .query_row(
                "SELECT album, artist, year, cover_path, palette_json, tracks_json FROM cd_cache WHERE disc_id = ?1",
                params![disc_id],
                |r| {
                    let palette_raw: Option<String> = r.get(4)?;
                    let tracks_raw: String = r.get(5)?;
                    let track_titles: Vec<String> =
                        serde_json::from_str(&tracks_raw).unwrap_or_default();
                    Ok(crate::core::cd::CachedCdMeta {
                        album: r.get(0)?,
                        artist: r.get(1)?,
                        year: r.get(2)?,
                        cover_path: r.get(3)?,
                        palette: parse_palette(palette_raw),
                        track_titles,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row)
    }

    pub fn save_cd_cache(
        &self,
        disc_id: &str,
        meta: &crate::core::cd::CachedCdMeta,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let palette_json = serde_json::to_string(&meta.palette).unwrap_or_default();
        let tracks_json = serde_json::to_string(&meta.track_titles).unwrap_or_default();
        conn.execute(
            "
            INSERT INTO cd_cache (disc_id, album, artist, year, cover_path, palette_json, tracks_json, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(disc_id) DO UPDATE SET
                album = excluded.album,
                artist = excluded.artist,
                year = excluded.year,
                cover_path = excluded.cover_path,
                palette_json = excluded.palette_json,
                tracks_json = excluded.tracks_json,
                updated_at = excluded.updated_at
            ",
            params![
                disc_id,
                meta.album,
                meta.artist,
                meta.year,
                meta.cover_path,
                palette_json,
                tracks_json,
                now_ts()
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_cd_cache_cover(
        &self,
        disc_id: &str,
        cover_path: &str,
        palette: &[String; 3],
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let palette_json = serde_json::to_string(palette).unwrap_or_default();
        conn.execute(
            "UPDATE cd_cache SET cover_path = ?1, palette_json = ?2, updated_at = ?3 WHERE disc_id = ?4",
            params![cover_path, palette_json, now_ts(), disc_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
