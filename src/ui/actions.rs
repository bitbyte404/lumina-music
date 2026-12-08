use std::sync::Arc;

use gpui_kit::*;

use crate::core::cd::{eject_cd_drive, list_cd_drives, load_cd_disc};
use crate::core::lyrics::load_lyrics_for_track;
use crate::core::models::{Track, TrackSource};
use crate::core::scanner::scan_folder;
use crate::ui::{parse_hex_color, MusicAppView, RepeatMode, SidebarNav};

impl MusicAppView {
    pub(crate) fn reload_library(&mut self) {
        self.tracks = self.db.list_tracks().unwrap_or_default();
        self.recent_tracks = self.db.list_recent_tracks(50).unwrap_or_default();
        self.playlists = self.db.list_playlists().unwrap_or_default();
        self.folders = self.db.list_folders().unwrap_or_default();
        if let SidebarNav::Playlist(id) = self.nav {
            self.playlist_tracks = self.db.get_playlist_tracks(id).unwrap_or_default();
        }
    }

    pub(crate) fn import_folder(&mut self, cx: &mut Context<Self>) {
        if self.is_scanning {
            return;
        }
        let Some(folder) = rfd::FileDialog::new()
            .set_title("选择本地音乐文件夹")
            .pick_folder()
        else {
            return;
        };
        self.is_scanning = true;
        self.status_msg = Some("正在扫描本地音乐…".to_string());
        cx.notify();

        let db = Arc::clone(&self.db);
        let covers_dir = self.covers_dir.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { scan_folder(&db, &folder, &covers_dir) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.is_scanning = false;
                match result {
                    Ok(summary) => {
                        view.reload_library();
                        view.status_msg =
                            Some(format!("已导入 {} 首曲目", summary.imported_tracks));
                    }
                    Err(err) => {
                        view.status_msg = Some(format!("扫描失败: {err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn load_cd(&mut self, drive: String, cx: &mut Context<Self>) {
        self.cd_error = None;
        self.status_msg = Some(format!("正在读取光盘 {drive}…"));
        cx.notify();

        let db = Arc::clone(&self.db);
        let covers_dir = self.covers_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { load_cd_disc(&drive, &db, &covers_dir) })
                .await;
            let _ = this.update(cx, |view, cx| {
                match res {
                    Ok(disc) => {
                        view.status_msg = Some(format!(
                            "已加载 {} ({} 首)",
                            disc.album,
                            disc.tracks.len()
                        ));
                        view.cd_disc = Some(disc);
                        view.cd_error = None;
                    }
                    Err(e) => {
                        view.cd_disc = None;
                        view.cd_error = Some(e.clone());
                        view.status_msg = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn eject_cd(&mut self, drive: &str, cx: &mut Context<Self>) {
        let _ = self.audio.stop();
        let _ = eject_cd_drive(drive);
        self.cd_disc = None;
        self.is_playing = false;
        self.cd_drives = list_cd_drives();
        cx.notify();
    }

    pub(crate) fn play_from_list(
        &mut self,
        list: Vec<Track>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = list.get(index).cloned() else {
            return;
        };
        if track.id > 0 {
            let _ = self.db.mark_played(track.id);
        }
        let _ = self
            .audio
            .play(track.id, track.source.clone(), track.duration_secs);
        self.lyrics = match &track.source {
            TrackSource::LocalFile { path } => Some(load_lyrics_for_track(path)),
            TrackSource::AudioCd { .. } => None,
        };
        self.queue = list;
        self.current_index = Some(index);
        self.duration_secs = track.duration_secs;
        self.position_secs = 0.0;
        self.is_playing = true;
        self.current_track = Some(track);
        cx.notify();
    }

    pub(crate) fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
        if self.current_track.is_none() {
            if !self.tracks.is_empty() {
                let list = self.tracks.clone();
                self.play_from_list(list, 0, cx);
            }
            return;
        }
        if self.is_playing {
            let _ = self.audio.pause();
            self.is_playing = false;
        } else {
            let _ = self.audio.resume();
            self.is_playing = true;
        }
        cx.notify();
    }

    pub(crate) fn play_next(&mut self, auto_triggered: bool, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        let cur = self.current_index.unwrap_or(0);
        if auto_triggered && self.repeat_mode == RepeatMode::One {
            let list = self.queue.clone();
            self.play_from_list(list, cur, cx);
            return;
        }
        let next_idx = if self.shuffle && self.queue.len() > 1 {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(1);
            let candidate = ts % self.queue.len();
            if candidate == cur {
                (cur + 1) % self.queue.len()
            } else {
                candidate
            }
        } else if cur + 1 < self.queue.len() {
            cur + 1
        } else if self.repeat_mode == RepeatMode::All || !auto_triggered {
            0
        } else {
            self.is_playing = false;
            cx.notify();
            return;
        };
        let list = self.queue.clone();
        self.play_from_list(list, next_idx, cx);
    }

    pub(crate) fn play_prev(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        if self.position_secs > 3.0 {
            let _ = self.audio.seek(0.0);
            self.position_secs = 0.0;
            cx.notify();
            return;
        }
        let cur = self.current_index.unwrap_or(0);
        let prev = if cur == 0 {
            self.queue.len() - 1
        } else {
            cur - 1
        };
        let list = self.queue.clone();
        self.play_from_list(list, prev, cx);
    }

    pub(crate) fn toggle_favorite(&mut self, track_id: i64, cx: &mut Context<Self>) {
        if track_id <= 0 {
            return;
        }
        if let Ok(next_fav) = self.db.toggle_favorite(track_id) {
            for list in [
                &mut self.tracks,
                &mut self.recent_tracks,
                &mut self.playlist_tracks,
            ] {
                for t in list.iter_mut() {
                    if t.id == track_id {
                        t.is_favorite = next_fav;
                    }
                }
            }
            if let Some(ref mut cur) = self.current_track {
                if cur.id == track_id {
                    cur.is_favorite = next_fav;
                }
            }
            cx.notify();
        }
    }

    pub(crate) fn visible_tracks(&self) -> Vec<Track> {
        let base: Vec<Track> = match &self.nav {
            SidebarNav::All => self.tracks.clone(),
            SidebarNav::Recent => self.recent_tracks.clone(),
            SidebarNav::Favorites => self
                .tracks
                .iter()
                .filter(|t| t.is_favorite)
                .cloned()
                .collect(),
            SidebarNav::Playlist(_) => self.playlist_tracks.clone(),
            SidebarNav::Cd => self
                .cd_disc
                .as_ref()
                .map(|d| d.tracks.clone())
                .unwrap_or_default(),
        };
        if let Some(ref album) = self.selected_album {
            return base.into_iter().filter(|t| &t.album == album).collect();
        }
        if let Some(ref artist) = self.selected_artist {
            return base.into_iter().filter(|t| &t.artist == artist).collect();
        }
        base
    }

    pub(crate) fn accent_rgb(&self) -> u32 {
        self.current_track
            .as_ref()
            .map(|t| parse_hex_color(&t.palette[0], 0xe5e5e7))
            .unwrap_or(0xd4d4d8)
    }

    pub(crate) fn create_quick_playlist(&mut self, cx: &mut Context<Self>) {
        let name = format!("我的歌单 {}", self.playlists.len() + 1);
        if let Ok(pl) = self.db.create_playlist(&name) {
            self.reload_library();
            self.nav = SidebarNav::Playlist(pl.id);
            self.playlist_tracks.clear();
            self.status_msg = Some(format!("已创建「{name}」"));
            cx.notify();
        }
    }

    pub(crate) fn delete_playlist(&mut self, playlist_id: i64, cx: &mut Context<Self>) {
        if self.db.delete_playlist(playlist_id).is_ok() {
            if self.nav == SidebarNav::Playlist(playlist_id) {
                self.nav = SidebarNav::All;
            }
            self.reload_library();
            cx.notify();
        }
    }

    pub(crate) fn add_to_first_playlist(&mut self, track_id: i64, cx: &mut Context<Self>) {
        let Some(first) = self.playlists.first() else {
            return;
        };
        let pid = first.id;
        let pname = first.name.clone();
        if self.db.add_track_to_playlist(pid, track_id).is_ok() {
            self.reload_library();
            self.status_msg = Some(format!("已添加到「{pname}」"));
            cx.notify();
        }
    }

    pub(crate) fn remove_from_current_playlist(&mut self, track_id: i64, cx: &mut Context<Self>) {
        if let SidebarNav::Playlist(pid) = self.nav {
            if self.db.remove_track_from_playlist(pid, track_id).is_ok() {
                self.reload_library();
                cx.notify();
            }
        }
    }

    pub(crate) fn clear_all_library(&mut self, cx: &mut Context<Self>) {
        let _ = self.audio.stop();
        if self.db.clear_library().is_ok() {
            self.current_track = None;
            self.current_index = None;
            self.queue.clear();
            self.is_playing = false;
            self.position_secs = 0.0;
            self.duration_secs = 0.0;
            self.lyrics = None;
            self.immersive_mode = false;
            self.reload_library();
            self.status_msg = Some("已清空本地曲库索引".to_string());
            cx.notify();
        }
    }
}
