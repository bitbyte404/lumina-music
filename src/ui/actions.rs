use std::sync::Arc;

use gpui_kit::*;

use crate::core::cd::{eject_cd_drive, list_cd_drives, load_cd_disc};
use crate::core::lyrics::load_lyrics_for_track;
use crate::core::models::{Track, TrackSource};
use crate::core::online_meta::{
    apply_candidate, auto_enrich_track, load_cached_online_lyrics, search_online_candidates,
    EnrichResult,
};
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
        let local_lyrics = match &track.source {
            TrackSource::LocalFile { path } => {
                let res = load_lyrics_for_track(path);
                if !res.lines.is_empty() {
                    Some(res)
                } else {
                    load_cached_online_lyrics(&self.lyrics_dir, &track.path)
                }
            }
            TrackSource::AudioCd { .. } => load_cached_online_lyrics(&self.lyrics_dir, &track.path),
        };
        let need_cover = track.cover_path.is_none();
        let need_lyrics = local_lyrics.as_ref().map(|l| l.lines.is_empty()).unwrap_or(true);

        self.lyrics = local_lyrics;
        self.last_scrolled_lyric_idx = None;
        self.last_lyric_scroll_at = None;
        self.last_observed_lyric_offset = None;
        self.online_candidates.clear();
        self.queue = list;
        self.current_index = Some(index);
        self.duration_secs = track.duration_secs;
        self.position_secs = 0.0;
        self.is_playing = true;
        self.current_track = Some(track.clone());
        cx.notify();

        // Automatically enrich missing cover or lyrics in the background (no login required)
        if need_cover || need_lyrics {
            self.spawn_auto_enrich(track, need_cover, need_lyrics, cx);
        }
    }

    fn apply_enrichment_to_state(&mut self, track_id: i64, res: EnrichResult) {
        if let (Some(cp), Some(pal)) = (&res.cover_path, &res.palette) {
            if track_id > 0 {
                let _ = self.db.update_track_cover(track_id, cp, pal);
            }
            for list in [
                &mut self.tracks,
                &mut self.recent_tracks,
                &mut self.playlist_tracks,
                &mut self.queue,
            ] {
                for t in list.iter_mut() {
                    if t.id == track_id {
                        t.cover_path = Some(cp.clone());
                        t.palette = pal.clone();
                    }
                }
            }
            if let Some(ref mut cur) = self.current_track {
                if cur.id == track_id {
                    cur.cover_path = Some(cp.clone());
                    cur.palette = pal.clone();
                }
            }
            // Also update Audio CD album header, all CD tracks on this disc, and SQLite cd_cache
            if track_id < 0 {
                if let Some(ref mut disc) = self.cd_disc {
                    if disc.cover_path.is_none() || disc.tracks.iter().any(|t| t.id == track_id) {
                        disc.cover_path = Some(cp.clone());
                        disc.palette = pal.clone();
                        for t in &mut disc.tracks {
                            if t.id == track_id || t.cover_path.is_none() {
                                t.cover_path = Some(cp.clone());
                                t.palette = pal.clone();
                            }
                        }
                        let _ = self.db.update_cd_cache_cover(&disc.disc_id, cp, pal);
                    }
                }
            }
        }
        if let Some(lyrics) = res.lyrics {
            if self.current_track.as_ref().map(|t| t.id) == Some(track_id) {
                self.lyrics = Some(lyrics);
            }
        }
        if !res.source_label.is_empty() {
            self.status_msg = Some(format!("已通过{}补全歌词/封面", res.source_label));
        }
    }

    fn spawn_auto_enrich(
        &mut self,
        track: Track,
        need_cover: bool,
        need_lyrics: bool,
        cx: &mut Context<Self>,
    ) {
        let covers_dir = self.covers_dir.clone();
        let lyrics_dir = self.lyrics_dir.clone();
        let track_id = track.id;
        let title = track.title;
        let artist = track.artist;
        let dur = track.duration_secs;
        let track_key = track.path;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    auto_enrich_track(
                        &title,
                        &artist,
                        dur,
                        &track_key,
                        need_cover,
                        need_lyrics,
                        &covers_dir,
                        &lyrics_dir,
                    )
                })
                .await;

            if let Some(res) = result {
                let _ = this.update(cx, |view, cx| {
                    view.apply_enrichment_to_state(track_id, res);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn search_online_for_current(&mut self, cx: &mut Context<Self>) {
        let Some(ref track) = self.current_track else {
            return;
        };
        if self.is_matching_online {
            return;
        }
        self.is_matching_online = true;
        self.online_candidates.clear();
        self.status_msg = Some(format!("正在搜索「{}」的在线歌词与封面…", track.title));
        cx.notify();

        let title = track.title.clone();
        let artist = track.artist.clone();
        let dur = track.duration_secs;
        cx.spawn(async move |this, cx| {
            let candidates = cx
                .background_executor()
                .spawn(async move { search_online_candidates(&title, &artist, dur) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.is_matching_online = false;
                if candidates.is_empty() {
                    view.status_msg = Some("未搜索到匹配的在线歌词/封面".to_string());
                } else {
                    view.status_msg = Some(format!("找到 {} 个候选，点击即可应用", candidates.len()));
                    view.online_candidates = candidates;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply_online_candidate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(cand) = self.online_candidates.get(index).cloned() else {
            return;
        };
        let Some(ref track) = self.current_track else {
            return;
        };
        self.is_matching_online = true;
        self.status_msg = Some(format!("正在下载「{}」的歌词与封面…", cand.title));
        cx.notify();

        let track_id = track.id;
        let track_key = track.path.clone();
        let covers_dir = self.covers_dir.clone();
        let lyrics_dir = self.lyrics_dir.clone();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    apply_candidate(&cand, &track_key, true, &covers_dir, &lyrics_dir)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.is_matching_online = false;
                view.online_candidates.clear();
                view.apply_enrichment_to_state(track_id, res);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn batch_enrich_visible_tracks(&mut self, cx: &mut Context<Self>) {
        if self.is_matching_online {
            return;
        }
        let tracks = self.visible_tracks();
        if tracks.is_empty() {
            return;
        }

        let lyrics_dir = self.lyrics_dir.clone();
        let pending: Vec<(Track, bool, bool)> = tracks
            .into_iter()
            .filter_map(|t| {
                let need_cover = t.cover_path.is_none();
                let has_local_lrc = match &t.source {
                    TrackSource::LocalFile { path } => {
                        !load_lyrics_for_track(path).lines.is_empty()
                            || load_cached_online_lyrics(&lyrics_dir, &t.path).is_some()
                    }
                    TrackSource::AudioCd { .. } => {
                        load_cached_online_lyrics(&lyrics_dir, &t.path).is_some()
                    }
                };
                let need_lyrics = !has_local_lrc;
                if need_cover || need_lyrics {
                    Some((t, need_cover, need_lyrics))
                } else {
                    None
                }
            })
            .collect();

        if pending.is_empty() {
            self.status_msg = Some("当前列表所有曲目均已有封面与歌词".to_string());
            cx.notify();
            return;
        }

        let total = pending.len();
        self.is_matching_online = true;
        self.status_msg = Some(format!("批量匹配中 (0/{total})…"));
        cx.notify();

        let covers_dir = self.covers_dir.clone();
        cx.spawn(async move |this, cx| {
            let mut matched_count = 0usize;
            for (idx, (track, need_cover, need_lyrics)) in pending.into_iter().enumerate() {
                let c_dir = covers_dir.clone();
                let l_dir = lyrics_dir.clone();
                let tid = track.id;
                let title = track.title.clone();
                let artist = track.artist.clone();
                let dur = track.duration_secs;
                let key = track.path.clone();

                let res = cx
                    .background_executor()
                    .spawn(async move {
                        auto_enrich_track(
                            &title,
                            &artist,
                            dur,
                            &key,
                            need_cover,
                            need_lyrics,
                            &c_dir,
                            &l_dir,
                        )
                    })
                    .await;

                if res.is_some() {
                    matched_count += 1;
                }

                let done = idx + 1;
                let alive = this.update(cx, |view, cx| {
                    if let Some(r) = res {
                        view.apply_enrichment_to_state(tid, r);
                    }
                    view.status_msg = Some(format!("批量匹配中 ({done}/{total})…"));
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
            }

            let _ = this.update(cx, |view, cx| {
                view.is_matching_online = false;
                view.status_msg = Some(format!(
                    "批量匹配完成：已补全 {matched_count}/{total} 首"
                ));
                cx.notify();
            });
        })
        .detach();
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
