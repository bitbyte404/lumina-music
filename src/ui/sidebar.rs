use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::ui::{svg_icons, MusicAppView, SidebarNav};

impl MusicAppView {
    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fav_count = self.tracks.iter().filter(|t| t.is_favorite).count();
        let accent = self.accent_rgb();

        let nav_row = |id: &'static str, icon: Icon, label: String, count: Option<usize>, active: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .rounded_lg()
                .cursor_pointer()
                .text_sm()
                .when(active, |d| {
                    d.bg(rgba(0xffffff1a))
                        .text_color(rgb(0xffffff))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.text_color(rgba(0xffffff99))
                        .hover(|s| s.bg(rgba(0xffffff0c)).text_color(rgb(0xffffff)))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            icon.size(self.spx(15.0))
                                .text_color(if active { rgb(accent) } else { rgba(0xffffff78) }),
                        )
                        .child(label),
                )
                .when_some(count, |d, c| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(rgba(0xffffff55))
                            .child(c.to_string()),
                    )
                })
        };

        div()
            .w(self.spx(224.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_5()
            .p_3()
            .rounded_xl()
            .bg(rgba(0x111114d4))
            .border_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .px_2p5()
                            .pb_1()
                            .text_xs()
                            .text_color(rgba(0xffffff55))
                            .child("我的音乐"),
                    )
                    .child(
                        nav_row(
                            "nav-all",
                            svg_icons::music_note(),
                            "全部歌曲".into(),
                            Some(self.tracks.len()),
                            self.nav == SidebarNav::All,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.nav = SidebarNav::All;
                            this.selected_album = None;
                            this.selected_artist = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        nav_row(
                            "nav-recent",
                            svg_icons::clock(),
                            "最近播放".into(),
                            None,
                            self.nav == SidebarNav::Recent,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.nav = SidebarNav::Recent;
                            this.recent_tracks =
                                this.db.list_recent_tracks(50).unwrap_or_default();
                            this.selected_album = None;
                            this.selected_artist = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        nav_row(
                            "nav-fav",
                            svg_icons::heart(self.nav == SidebarNav::Favorites),
                            "我喜欢".into(),
                            Some(fav_count),
                            self.nav == SidebarNav::Favorites,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.nav = SidebarNav::Favorites;
                            this.selected_album = None;
                            this.selected_artist = None;
                            cx.notify();
                        })),
                    ),
            )
            // Dynamic Audio CD entry — shown only when Windows detects a real optical drive
            .when(!self.cd_drives.is_empty(), |d| {
                let drive = self.cd_drives[0].drive.clone();
                let label = self.cd_drives[0].label.clone();
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .px_2p5()
                                .pb_1()
                                .text_xs()
                                .text_color(rgba(0xffffff55))
                                .child("物理设备"),
                        )
                        .child(
                            nav_row(
                                "nav-cd",
                                svg_icons::disc(),
                                label,
                                None,
                                self.nav == SidebarNav::Cd,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.nav = SidebarNav::Cd;
                                this.selected_album = None;
                                this.selected_artist = None;
                                this.load_cd(drive.clone(), cx);
                            })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2p5()
                            .pb_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff55))
                                    .child("歌单"),
                            )
                            .child(
                                div()
                                    .id("sidebar-add-pl")
                                    .p_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_color(rgba(0xffffff66))
                                    .hover(|s| s.bg(rgba(0xffffff14)).text_color(rgb(0xffffff)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.create_quick_playlist(cx);
                                    }))
                                    .child(svg_icons::plus().size(self.spx(13.0))),
                            ),
                    )
                    .when(self.playlists.is_empty(), |d| {
                        d.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .text_xs()
                                .text_color(rgba(0xffffff38))
                                .child("暂无歌单"),
                        )
                    })
                    .children(self.playlists.iter().map(|pl| {
                        let pl_id = pl.id;
                        let active = self.nav == SidebarNav::Playlist(pl_id);
                        div()
                            .id(SharedString::from(format!("pl-{pl_id}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .cursor_pointer()
                            .text_sm()
                            .when(active, |d| d.bg(rgba(0xffffff1a)).text_color(rgb(0xffffff)))
                            .when(!active, |d| {
                                d.text_color(rgba(0xffffff99))
                                    .hover(|s| s.bg(rgba(0xffffff0c)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.nav = SidebarNav::Playlist(pl_id);
                                this.playlist_tracks =
                                    this.db.get_playlist_tracks(pl_id).unwrap_or_default();
                                this.selected_album = None;
                                this.selected_artist = None;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .min_w_0()
                                    .child(svg_icons::list_music().size(self.spx(14.0)).text_color(rgba(0xffffff66)))
                                    .child(div().truncate().child(pl.name.clone())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgba(0xffffff55))
                                            .child(pl.track_count.to_string()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("del-pl-{pl_id}")))
                                            .p_0p5()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_color(rgba(0xffffff40))
                                            .hover(|s| s.text_color(rgb(0xf43f5e)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.delete_playlist(pl_id, cx);
                                            }))
                                            .child(svg_icons::trash().size(self.spx(12.0))),
                                    ),
                            )
                    })),
            )
    }
}
