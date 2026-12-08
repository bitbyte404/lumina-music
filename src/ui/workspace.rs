use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::core::models::Track;
use crate::ui::{format_time, svg_icons, MainTab, MusicAppView, SidebarNav};

impl MusicAppView {
    pub(crate) fn render_workspace(&self, cx: &mut Context<Self>) -> AnyElement {
        let accent = self.accent_rgb();

        if self.nav == SidebarNav::Cd {
            return self.render_cd_view(accent, cx);
        }

        if self.nav == SidebarNav::All
            && self.tab == MainTab::Albums
            && self.selected_album.is_none()
        {
            return self.render_albums_grid(cx);
        }

        if self.nav == SidebarNav::All
            && self.tab == MainTab::Artists
            && self.selected_artist.is_none()
        {
            return self.render_artists_list(cx);
        }

        if self.nav == SidebarNav::All && self.tab == MainTab::Folders {
            return self.render_folders_list(cx);
        }

        let tracks = self.visible_tracks();
        let tracks_for_play_all = tracks.clone();
        let heading = if let Some(ref al) = self.selected_album {
            format!("专辑 · {al}")
        } else if let Some(ref ar) = self.selected_artist {
            format!("歌手 · {ar}")
        } else {
            match self.nav {
                SidebarNav::All => "全部歌曲".to_string(),
                SidebarNav::Recent => "最近播放".to_string(),
                SidebarNav::Favorites => "我喜欢".to_string(),
                SidebarNav::Playlist(id) => self
                    .playlists
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "歌单".to_string()),
                SidebarNav::Cd => "Audio CD".to_string(),
            }
        };

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .when(
                                self.selected_album.is_some() || self.selected_artist.is_some(),
                                |d| {
                                    d.child(
                                        Button::new("back-btn")
                                            .small()
                                            .ghost()
                                            .icon(svg_icons::arrow_left())
                                            .label("返回")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.selected_album = None;
                                                this.selected_artist = None;
                                                cx.notify();
                                            })),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .child(heading),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff60))
                                    .child(format!("{} 首", tracks.len())),
                            ),
                    )
                    .when(!tracks.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("batch-match-tracks")
                                        .small()
                                        .ghost()
                                        .disabled(self.is_matching_online)
                                        .icon(svg_icons::search())
                                        .label(if self.is_matching_online {
                                            "匹配中…"
                                        } else {
                                            "批量匹配"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.batch_enrich_visible_tracks(cx);
                                        })),
                                )
                                .child(
                                    Button::new("play-all")
                                        .small()
                                        .label("播放全部")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.play_from_list(
                                                tracks_for_play_all.clone(),
                                                0,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                    }),
            )
            .child(self.render_track_list(tracks, accent, cx))
            .into_any_element()
    }

    fn render_cd_view(&self, accent: u32, cx: &mut Context<Self>) -> AnyElement {
        let drive = self
            .cd_drives
            .first()
            .map(|d| d.drive.clone())
            .unwrap_or_else(|| "F:".to_string());
        let tracks = self.visible_tracks();
        let tracks_for_all = tracks.clone();
        let drive_reload = drive.clone();
        let drive_eject = drive.clone();
        let cover = self.cd_disc.as_ref().and_then(|d| d.cover_path.clone());

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_w_0()
                            .child(
                                div()
                                    .size(self.spx(56.0))
                                    .flex_shrink_0()
                                    .rounded_lg()
                                    .overflow_hidden()
                                    .bg(rgb(0x1b1b20))
                                    .border_1()
                                    .border_color(rgba(0xffffff18))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .map(|d| match cover {
                                        Some(cp) => d.child(
                                            img(PathBuf::from(cp))
                                                .size_full()
                                                .object_fit(ObjectFit::Cover),
                                        ),
                                        None => d.child(
                                            svg_icons::disc()
                                                .size(self.spx(26.0))
                                                .text_color(rgba(0xffffff55)),
                                        ),
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                            .truncate()
                                            .child(
                                                self.cd_disc
                                                    .as_ref()
                                                    .map(|d| d.album.clone())
                                                    .unwrap_or_else(|| {
                                                        format!("Audio CD ({drive})")
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgba(0xffffff75))
                                            .truncate()
                                            .child(
                                                self.cd_disc
                                                    .as_ref()
                                                    .map(|d| {
                                                        format!(
                                                            "{} · 共 {} 首音轨 · CDDA 16/44.1",
                                                            d.artist,
                                                            d.tracks.len()
                                                        )
                                                    })
                                                    .or_else(|| self.cd_error.clone())
                                                    .unwrap_or_else(|| "未检测到光盘".to_string()),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .when(!tracks.is_empty(), |d| {
                                d.child(
                                    Button::new("cd-batch-match")
                                        .small()
                                        .ghost()
                                        .disabled(self.is_matching_online)
                                        .icon(svg_icons::search())
                                        .label(if self.is_matching_online {
                                            "匹配中…"
                                        } else {
                                            "批量匹配"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.batch_enrich_visible_tracks(cx);
                                        })),
                                )
                                .child(
                                    Button::new("cd-play-all")
                                        .small()
                                        .icon(svg_icons::play())
                                        .label("播放整盘")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.play_from_list(tracks_for_all.clone(), 0, cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("cd-reload")
                                    .small()
                                    .label("重新读取")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.load_cd(drive_reload.clone(), cx);
                                    })),
                            )
                            .child(
                                Button::new("cd-eject")
                                    .small()
                                    .label("弹出")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.eject_cd(&drive_eject, cx);
                                    })),
                            ),
                    ),
            )
            .child(self.render_track_list(tracks, accent, cx))
            .into_any_element()
    }

    fn render_albums_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut albums: BTreeMap<String, (String, usize, Option<String>)> = BTreeMap::new();
        for t in &self.tracks {
            let entry = albums
                .entry(t.album.clone())
                .or_insert_with(|| (t.artist.clone(), 0, t.cover_path.clone()));
            entry.1 += 1;
            if entry.2.is_none() {
                entry.2 = t.cover_path.clone();
            }
        }
        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .child(format!("专辑 ({})", albums.len())),
            )
            .child(
                div()
                    .id("album-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_wrap()
                            .items_start()
                            .gap_4()
                            .children(albums.into_iter().map(|(album, (artist, count, cover))| {
                                let album_click = album.clone();
                                div()
                                    .id(SharedString::from(format!("alb-{album}")))
                                    .w(self.spx(176.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .p_2p5()
                                    .rounded_xl()
                                    .bg(rgba(0xffffff08))
                                    .border_1()
                                    .border_color(rgba(0xffffff12))
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(rgba(0xffffff14)).border_color(rgba(0xffffff26))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_album = Some(album_click.clone());
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .size(self.spx(154.0))
                                            .rounded_lg()
                                            .overflow_hidden()
                                            .bg(rgb(0x1b1b20))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .map(|d| match cover {
                                                Some(cp) => d.child(
                                                    img(PathBuf::from(cp))
                                                        .size_full()
                                                        .object_fit(ObjectFit::Cover),
                                                ),
                                                None => d.child(
                                                    svg_icons::disc()
                                                        .size(self.spx(36.0))
                                                        .text_color(rgba(0xffffff38)),
                                                ),
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .truncate()
                                                    .child(album),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgba(0xffffff66))
                                                    .truncate()
                                                    .child(format!("{artist} · {count} 首")),
                                            ),
                                    )
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_artists_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut artists: BTreeMap<String, usize> = BTreeMap::new();
        for t in &self.tracks {
            *artists.entry(t.artist.clone()).or_insert(0) += 1;
        }
        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .child(format!("歌手 ({})", artists.len())),
            )
            .child(
                div()
                    .id("artist-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(artists.into_iter().map(|(artist, count)| {
                        let ar = artist.clone();
                        div()
                            .id(SharedString::from(format!("art-{artist}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff10)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_artist = Some(ar.clone());
                                cx.notify();
                            }))
                            .child(div().text_sm().text_color(rgb(0xffffff)).child(artist))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff66))
                                    .child(format!("{count} 首")),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_folders_list(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xffffff))
                            .child(format!("已导入目录 ({})", self.folders.len())),
                    )
                    .when(!self.tracks.is_empty(), |d| {
                        d.child(
                            Button::new("btn-clear-lib")
                                .small()
                                .ghost()
                                .icon(svg_icons::trash())
                                .label("清空索引")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_all_library(cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.folders.iter().map(|f| {
                        let fid = f.id;
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(rgba(0xffffff08))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(0xffffffd8))
                                    .child(f.path.clone()),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rm-f-{fid}")))
                                    .small()
                                    .ghost()
                                    .label("移除")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let _ = this.db.remove_folder(fid);
                                        this.reload_library();
                                        cx.notify();
                                    })),
                            )
                    })),
            )
            .into_any_element()
    }

    pub(crate) fn render_track_list(
        &self,
        tracks: Vec<Track>,
        accent: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if tracks.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgba(0xffffff55))
                .child("曲库为空，点击右上角「导入文件夹」添加本地音乐")
                .into_any_element();
        }

        let current_id = self.current_track.as_ref().map(|t| t.id);
        let list_for_click = Arc::new(tracks.clone());

        div()
            .id("track-list-scroll")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .children(tracks.into_iter().enumerate().map(|(idx, track)| {
                let active = current_id == Some(track.id);
                let tid = track.id;
                let list_ref = Arc::clone(&list_for_click);
                div()
                    .id(SharedString::from(format!("tr-{tid}-{idx}")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .when(active, |d| d.bg(rgba(0xffffff1a)))
                    .when(!active, |d| d.hover(|s| s.bg(rgba(0xffffff0c))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_from_list((*list_ref).clone(), idx, cx);
                    }))
                    .child(
                        div()
                            .size(self.spx(38.0))
                            .flex_shrink_0()
                            .rounded_md()
                            .overflow_hidden()
                            .bg(rgb(0x1d1d22))
                            .when_some(track.cover_path.clone(), |d, cp| {
                                d.child(
                                    img(PathBuf::from(cp))
                                        .size_full()
                                        .object_fit(ObjectFit::Cover),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .truncate()
                                    .when(active, |d| {
                                        d.font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(accent))
                                    })
                                    .when(!active, |d| d.text_color(rgb(0xffffff)))
                                    .child(track.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .text_color(rgba(0xffffff66))
                                    .child(format!("{} · {}", track.artist, track.album)),
                            ),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .border_1()
                            .border_color(rgba(0xffffff1a))
                            .text_xs()
                            .text_color(rgba(0xffffff75))
                            .child(track.format.clone()),
                    )
                    .when(tid > 0, |d| {
                        let is_fav = track.is_favorite;
                        let in_playlist = matches!(self.nav, SidebarNav::Playlist(_));
                        let has_playlists = !self.playlists.is_empty();
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("fav-{tid}")))
                                        .px_1p5()
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_color(if is_fav {
                                            rgb(0xf43f5e)
                                        } else {
                                            rgba(0xffffff44)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_favorite(tid, cx);
                                        }))
                                        .child(svg_icons::heart(is_fav).size(self.spx(14.0))),
                                )
                                .when(in_playlist, |el| {
                                    el.child(
                                        div()
                                            .id(SharedString::from(format!("rm-pl-tr-{tid}")))
                                            .px_1()
                                            .cursor_pointer()
                                            .text_color(rgba(0xffffff44))
                                            .hover(|s| s.text_color(rgb(0xf43f5e)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.remove_from_current_playlist(tid, cx);
                                            }))
                                            .child(svg_icons::trash().size(self.spx(13.0))),
                                    )
                                })
                                .when(!in_playlist && has_playlists, |el| {
                                    el.child(
                                        div()
                                            .id(SharedString::from(format!("add-pl-tr-{tid}")))
                                            .px_1()
                                            .cursor_pointer()
                                            .text_color(rgba(0xffffff44))
                                            .hover(|s| s.text_color(rgb(0xffffff)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.add_to_first_playlist(tid, cx);
                                            }))
                                            .child(svg_icons::plus().size(self.spx(13.0))),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .w(self.spx(44.0))
                            .text_right()
                            .text_xs()
                            .text_color(rgba(0xffffff66))
                            .child(format_time(track.duration_secs)),
                    )
            }))
            .into_any_element()
    }
}
