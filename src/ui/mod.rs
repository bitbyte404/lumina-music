mod actions;
mod player_panel;
mod sidebar;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::core::audio::AudioEngine;
use crate::core::cd::list_cd_drives;
use crate::core::db::Database;
use crate::core::models::{CdDiscInfo, CdDriveInfo, LyricsResult, MusicFolder, Playlist, Track};
use crate::core::online_meta::OnlineCandidate;
use crate::core::tray::{apply_window_icon, hide_window, show_window, SystemTray, TrayAction};

#[derive(Clone, PartialEq, Eq)]
pub enum SidebarNav {
    All,
    Recent,
    Favorites,
    Cd,
    Playlist(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Tracks,
    Albums,
    Artists,
    Folders,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    All,
    One,
    Off,
}

pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn parse_hex_color(hex: &str, fallback: u32) -> u32 {
    let clean = hex.trim_start_matches('#');
    u32::from_str_radix(clean, 16).unwrap_or(fallback)
}

pub fn with_alpha(rgb_hex: u32, alpha: u8) -> Rgba {
    rgba((rgb_hex << 8) | (alpha as u32))
}

/// Crisp vector SVG icons rendered natively on GPU via resvg (zero emojis).
pub mod svg_icons {
    use gpui_kit::component::Icon;

    pub fn disc() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><circle cx="12" cy="12" r="2.75"/></svg>"##)
    }

    pub fn music_note() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"##)
    }

    pub fn clock() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.5"/><polyline points="12 7 12 12 15.5 14"/></svg>"##)
    }

    pub fn list_music() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="14" y2="12"/><line x1="4" y1="18" x2="12" y2="18"/><circle cx="18" cy="17" r="2.5"/><path d="M20.5 17V10"/></svg>"##)
    }

    pub fn play() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg>"##)
    }

    pub fn pause() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/></svg>"##)
    }

    pub fn prev() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="19 20 9 12 19 4 19 20" fill="currentColor"/><line x1="5" y1="19" x2="5" y2="5"/></svg>"##)
    }

    pub fn next() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 4 15 12 5 20 5 4" fill="currentColor"/><line x1="19" y1="5" x2="19" y2="19"/></svg>"##)
    }

    pub fn shuffle() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 3 21 3 21 8"/><line x1="4" y1="20" x2="21" y2="3"/><polyline points="21 16 21 21 16 21"/><line x1="15" y1="15" x2="21" y2="21"/><line x1="4" y1="4" x2="9" y2="9"/></svg>"##)
    }

    pub fn repeat() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="17 1 21 5 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><polyline points="7 23 3 19 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/></svg>"##)
    }

    pub fn volume() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>"##)
    }

    pub fn volume_mute() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg>"##)
    }

    pub fn heart(filled: bool) -> Icon {
        if filled {
            Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/></svg>"##)
        } else {
            Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/></svg>"##)
        }
    }

    pub fn folder_plus() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/><line x1="12" y1="11" x2="12" y2="17"/><line x1="9" y1="14" x2="15" y2="14"/></svg>"##)
    }

    pub fn arrow_left() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="19" y1="12" x2="5" y2="12"/><polyline points="12 19 5 12 12 5"/></svg>"##)
    }

    pub fn maximize() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" y1="3" x2="14" y2="10"/><line x1="3" y1="21" x2="10" y2="14"/></svg>"##)
    }

    pub fn panel_right() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="15" y1="3" x2="15" y2="21"/></svg>"##)
    }

    pub fn plus() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>"##)
    }

    pub fn trash() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/></svg>"##)
    }

    pub fn search() -> Icon {
        Icon::empty().data(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7.5"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>"##)
    }
}

pub struct MusicAppView {
    pub(crate) db: Arc<Database>,
    pub(crate) audio: Arc<AudioEngine>,
    pub(crate) covers_dir: PathBuf,
    pub(crate) lyrics_dir: PathBuf,

    pub(crate) tracks: Vec<Track>,
    pub(crate) recent_tracks: Vec<Track>,
    pub(crate) playlists: Vec<Playlist>,
    pub(crate) playlist_tracks: Vec<Track>,
    pub(crate) folders: Vec<MusicFolder>,
    pub(crate) cd_drives: Vec<CdDriveInfo>,
    pub(crate) cd_disc: Option<CdDiscInfo>,
    pub(crate) cd_error: Option<String>,
    pub(crate) is_scanning: bool,
    pub(crate) is_matching_online: bool,
    pub(crate) online_candidates: Vec<OnlineCandidate>,
    pub(crate) status_msg: Option<String>,
    last_status_msg: Option<String>,
    status_msg_at: Option<Instant>,

    pub(crate) nav: SidebarNav,
    pub(crate) tab: MainTab,
    pub(crate) selected_album: Option<String>,
    pub(crate) selected_artist: Option<String>,
    pub(crate) show_inspector: bool,
    pub(crate) immersive_mode: bool,

    pub(crate) queue: Vec<Track>,
    pub(crate) current_index: Option<usize>,
    pub(crate) current_track: Option<Track>,
    pub(crate) is_playing: bool,
    pub(crate) position_secs: f64,
    pub(crate) duration_secs: f64,
    pub(crate) volume: f32,
    pub(crate) muted: bool,
    pub(crate) shuffle: bool,
    pub(crate) repeat_mode: RepeatMode,
    pub(crate) lyrics: Option<LyricsResult>,
    pub(crate) lyrics_scroll: ScrollHandle,
    pub(crate) immersive_lyrics_scroll: ScrollHandle,
    pub(crate) last_scrolled_lyric_idx: Option<usize>,
    pub(crate) last_lyric_scroll_at: Option<Instant>,
    pub(crate) last_observed_lyric_offset: Option<Pixels>,
    pub(crate) last_lyric_scroll_immersive: bool,
    pub(crate) ui_scale: f32,

    _tray: Option<SystemTray>,
    window_hwnd: isize,
    _progress_task: Task<()>,
}

fn extract_hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|h| match h.as_raw() {
            RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
            _ => None,
        })
        .unwrap_or(0)
}

impl MusicAppView {
    pub fn new(
        db: Arc<Database>,
        audio: Arc<AudioEngine>,
        covers_dir: PathBuf,
        lyrics_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tracks = db.list_tracks().unwrap_or_default();
        let recent_tracks = db.list_recent_tracks(50).unwrap_or_default();
        let playlists = db.list_playlists().unwrap_or_default();
        let folders = db.list_folders().unwrap_or_default();
        let cd_drives = list_cd_drives();
        let ui_scale = db
            .get_setting("ui_scale")
            .and_then(|s| s.parse::<f32>().ok())
            .map(|v| v.clamp(0.8, 1.8))
            .unwrap_or(1.0);
        window.set_rem_size(px(16.0 * ui_scale));

        let window_hwnd = extract_hwnd(window);
        apply_window_icon(window_hwnd);
        let tray = SystemTray::init().ok();

        // Intercept window close button -> hide to system tray and keep background playback alive
        if tray.is_some() && window_hwnd != 0 {
            window.on_window_should_close(cx, move |_, _| {
                hide_window(window_hwnd);
                false
            });
        }

        let progress_task = cx.spawn(async move |this, cx| {
            let mut tick_count: u32 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                tick_count = tick_count.wrapping_add(1);
                let check_cd = tick_count % 33 == 0;
                let Ok(_) = this.update(cx, |view, cx| {
                    // Process system tray clicks & context menu actions
                    if let Some(ref tray) = view._tray {
                        for action in tray.poll_actions() {
                            match action {
                                TrayAction::Show => show_window(view.window_hwnd),
                                TrayAction::TogglePlay => view.toggle_play_pause(cx),
                                TrayAction::Prev => view.play_prev(cx),
                                TrayAction::Next => view.play_next(false, cx),
                                TrayAction::Quit => {
                                    let _ = view.audio.stop();
                                    std::process::exit(0);
                                }
                            }
                        }
                    }

                    let snap = view.audio.snapshot();
                    let changed = (view.position_secs - snap.position_secs).abs() > 0.05
                        || view.is_playing != snap.is_playing
                        || snap.ended;
                    view.position_secs = snap.position_secs;
                    if snap.duration_secs > 0.0 {
                        view.duration_secs = snap.duration_secs;
                    }
                    view.is_playing = snap.is_playing;
                    if snap.ended {
                        view.play_next(true, cx);
                    }
                    let scrolled = view.sync_lyric_scroll();
                    let mut status_cleared = false;
                    if view.status_msg != view.last_status_msg {
                        view.last_status_msg = view.status_msg.clone();
                        view.status_msg_at = view.status_msg.as_ref().map(|_| Instant::now());
                    } else if view.status_msg.is_some()
                        && !view.is_scanning
                        && !view.is_matching_online
                    {
                        if let Some(at) = view.status_msg_at {
                            if at.elapsed() >= Duration::from_secs(4) {
                                view.status_msg = None;
                                view.last_status_msg = None;
                                view.status_msg_at = None;
                                status_cleared = true;
                            }
                        }
                    }
                    if check_cd {
                        let drives = list_cd_drives();
                        if drives.len() != view.cd_drives.len() {
                            view.cd_drives = drives;
                            if view.cd_drives.is_empty() && view.nav == SidebarNav::Cd {
                                view.nav = SidebarNav::All;
                            }
                            cx.notify();
                        }
                    }
                    if changed || scrolled || status_cleared {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        });

        Self {
            db,
            audio,
            covers_dir,
            lyrics_dir,
            tracks,
            recent_tracks,
            playlists,
            playlist_tracks: Vec::new(),
            folders,
            cd_drives,
            cd_disc: None,
            cd_error: None,
            is_scanning: false,
            is_matching_online: false,
            online_candidates: Vec::new(),
            status_msg: None,
            last_status_msg: None,
            status_msg_at: None,
            nav: SidebarNav::All,
            tab: MainTab::Tracks,
            selected_album: None,
            selected_artist: None,
            show_inspector: true,
            immersive_mode: false,
            queue: Vec::new(),
            current_index: None,
            current_track: None,
            is_playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume: 0.85,
            muted: false,
            shuffle: false,
            repeat_mode: RepeatMode::All,
            lyrics: None,
            lyrics_scroll: ScrollHandle::new(),
            immersive_lyrics_scroll: ScrollHandle::new(),
            last_scrolled_lyric_idx: None,
            last_lyric_scroll_at: None,
            last_observed_lyric_offset: None,
            last_lyric_scroll_immersive: false,
            ui_scale,
            _tray: tray,
            window_hwnd,
            _progress_task: progress_task,
        }
    }

    #[inline]
    pub(crate) fn spx(&self, v: f32) -> Pixels {
        px(v * self.ui_scale)
    }

    pub(crate) fn set_ui_scale(&mut self, next: f32, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = ((next * 10.0).round() / 10.0).clamp(0.8, 1.8);
        if (clamped - self.ui_scale).abs() < 0.001 {
            return;
        }
        self.ui_scale = clamped;
        window.set_rem_size(px(16.0 * clamped));
        let _ = self.db.set_setting("ui_scale", &format!("{clamped:.2}"));
        let pct = (clamped * 100.0).round() as i32;
        self.status_msg = Some(format!("界面缩放 {pct}%"));
        cx.notify();
    }
}

impl Render for MusicAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(16.0 * self.ui_scale));
        let scale_pct = (self.ui_scale * 100.0).round() as i32;
        let primary = self
            .current_track
            .as_ref()
            .map(|t| parse_hex_color(&t.palette[0], 0x2a2725))
            .unwrap_or(0x272523);
        let deep = self
            .current_track
            .as_ref()
            .map(|t| parse_hex_color(&t.palette[2], 0x09090b))
            .unwrap_or(0x09090b);

        let tab_btn = |id: &'static str, label: &'static str, tab: MainTab, active: bool| {
            Button::new(id)
                .small()
                .when(!active, |b| b.ghost())
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.immersive_mode = false;
                    this.nav = SidebarNav::All;
                    this.tab = tab;
                    this.selected_album = None;
                    this.selected_artist = None;
                    cx.notify();
                }))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(linear_gradient(
                145.0,
                linear_color_stop(with_alpha(primary, 0x36), 0.0),
                linear_color_stop(rgb(deep), 0.48),
            ))
            .text_color(rgb(0xf4f4f5))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.modifiers.control {
                    match ev.keystroke.key.as_str() {
                        "=" | "+" => this.set_ui_scale(this.ui_scale + 0.1, window, cx),
                        "-" | "_" => this.set_ui_scale(this.ui_scale - 0.1, window, cx),
                        "0" => this.set_ui_scale(1.0, window, cx),
                        _ => {}
                    }
                }
            }))
            // Topbar
            .child(
                div()
                    .h(self.spx(54.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .bg(rgba(0x09090ba8))
                    .border_b_1()
                    .border_color(rgba(0xffffff12))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(svg_icons::disc().size(self.spx(17.0)).text_color(rgba(0xffffffd8)))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("音乐"),
                            )
                            .when_some(self.status_msg.clone(), |d, msg| {
                                d.child(
                                    div()
                                        .pl_2()
                                        .text_xs()
                                        .text_color(rgba(0xffffff66))
                                        .child(msg),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .p_1()
                            .rounded_lg()
                            .bg(rgba(0xffffff0a))
                            .border_1()
                            .border_color(rgba(0xffffff10))
                            .child(tab_btn(
                                "tab-tracks",
                                "歌曲",
                                MainTab::Tracks,
                                !self.immersive_mode
                                    && self.tab == MainTab::Tracks
                                    && self.nav == SidebarNav::All,
                            ))
                            .child(tab_btn(
                                "tab-albums",
                                "专辑",
                                MainTab::Albums,
                                !self.immersive_mode
                                    && self.tab == MainTab::Albums
                                    && self.nav == SidebarNav::All,
                            ))
                            .child(tab_btn(
                                "tab-artists",
                                "歌手",
                                MainTab::Artists,
                                !self.immersive_mode
                                    && self.tab == MainTab::Artists
                                    && self.nav == SidebarNav::All,
                            ))
                            .child(tab_btn(
                                "tab-folders",
                                "目录",
                                MainTab::Folders,
                                !self.immersive_mode
                                    && self.tab == MainTab::Folders
                                    && self.nav == SidebarNav::All,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .px_1()
                                    .py_0p5()
                                    .rounded_lg()
                                    .bg(rgba(0xffffff0a))
                                    .border_1()
                                    .border_color(rgba(0xffffff12))
                                    .child(
                                        div()
                                            .id("scale-down")
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgba(0xffffff99))
                                            .hover(|s| {
                                                s.bg(rgba(0xffffff16)).text_color(rgb(0xffffff))
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_ui_scale(this.ui_scale - 0.1, window, cx);
                                            }))
                                            .child("−"),
                                    )
                                    .child(
                                        div()
                                            .id("scale-reset")
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgba(0xffffffc8))
                                            .hover(|s| {
                                                s.bg(rgba(0xffffff16)).text_color(rgb(0xffffff))
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_ui_scale(1.0, window, cx);
                                            }))
                                            .child(format!("{scale_pct}%")),
                                    )
                                    .child(
                                        div()
                                            .id("scale-up")
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgba(0xffffff99))
                                            .hover(|s| {
                                                s.bg(rgba(0xffffff16)).text_color(rgb(0xffffff))
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_ui_scale(this.ui_scale + 0.1, window, cx);
                                            }))
                                            .child("+"),
                                    ),
                            )
                            .child(
                                Button::new("btn-import")
                                    .small()
                                    .disabled(self.is_scanning)
                                    .icon(svg_icons::folder_plus())
                                    .label(if self.is_scanning { "扫描中…" } else { "导入" })
                                    .on_click(cx.listener(|this, _, _, cx| this.import_folder(cx))),
                            ),
                    ),
            )
            // Body: either Immersive Song Detail view OR 3-column workspace
            .child(if self.immersive_mode && self.current_track.is_some() {
                self.render_immersive_detail(window.viewport_size(), cx)
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .p_3()
                    .child(self.render_sidebar(cx))
                    .child(self.render_workspace(cx))
                    .when(self.show_inspector, |d| d.child(self.render_inspector(cx)))
                    .into_any_element()
            })
            // Bottom player dock
            .child(self.render_player_dock(cx))
    }
}
