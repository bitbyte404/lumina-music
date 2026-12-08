use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::base::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::ui::{format_time, parse_hex_color, svg_icons, with_alpha, MusicAppView, RepeatMode};

impl MusicAppView {
    pub(crate) fn active_lyric_index(&self) -> Option<usize> {
        let l = self.lyrics.as_ref()?;
        if !l.synced || l.lines.is_empty() {
            return None;
        }
        let mut idx = None;
        for (i, line) in l.lines.iter().enumerate() {
            if line.time_secs <= self.position_secs + 0.15 {
                idx = Some(i);
            } else {
                break;
            }
        }
        idx
    }

    fn scroll_handle_to_center(handle: &ScrollHandle, ix: usize) -> Option<Pixels> {
        let viewport = handle.bounds();
        if let Some(item_bounds) = handle.bounds_for_item(ix) {
            // In GPUI, `bounds_for_item` returns unscrolled layout bounds (before scroll offset).
            let item_top_in_content = item_bounds.origin.y - viewport.origin.y;
            let max_y = handle.max_offset().y.max(px(0.0));
            let desired_y = (-(item_top_in_content - viewport.size.height * 0.38))
                .clamp(-max_y, px(0.0));
            handle.set_offset(point(px(0.0), desired_y));
            Some(desired_y)
        } else {
            handle.scroll_to_item(ix);
            None
        }
    }

    /// Auto-scroll to the active lyric line; if the user manually scrolled,
    /// pause for 3 seconds after scrolling stops and then snap back to the playing line.
    pub(crate) fn sync_lyric_scroll(&mut self) -> bool {
        let Some(active_idx) = self.active_lyric_index() else {
            return false;
        };

        if self.last_lyric_scroll_immersive != self.immersive_mode {
            self.last_lyric_scroll_immersive = self.immersive_mode;
            self.last_scrolled_lyric_idx = None;
            self.last_observed_lyric_offset = None;
            self.last_lyric_scroll_at = None;
        }

        let handle = if self.immersive_mode {
            &self.immersive_lyrics_scroll
        } else if self.show_inspector {
            &self.lyrics_scroll
        } else {
            return false;
        };

        // Detect manual scroll via actual ScrollHandle offset drift (works even when wheel events
        // are consumed by overflow_y_scroll or triggered via touchpad/scrollbar).
        let current_y = handle.offset().y;
        if let Some(prev_y) = self.last_observed_lyric_offset {
            if (current_y - prev_y).abs() > px(2.0) {
                self.last_observed_lyric_offset = Some(current_y);
                self.last_lyric_scroll_at = Some(Instant::now());
                return false;
            }
        } else {
            self.last_observed_lyric_offset = Some(current_y);
        }

        let mut resumed_from_manual = false;
        if let Some(scrolled_at) = self.last_lyric_scroll_at {
            if scrolled_at.elapsed() < Duration::from_secs(3) {
                return false;
            }
            self.last_lyric_scroll_at = None;
            resumed_from_manual = true;
        }

        if resumed_from_manual || self.last_scrolled_lyric_idx != Some(active_idx) {
            self.last_scrolled_lyric_idx = Some(active_idx);
            let target_y = Self::scroll_handle_to_center(handle, active_idx);
            self.last_observed_lyric_offset = target_y.or_else(|| Some(handle.offset().y));
            return true;
        }
        false
    }

    pub(crate) fn render_immersive_detail(
        &self,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(ref track) = self.current_track else {
            return div().flex_1();
        };
        let active_idx = self.active_lyric_index();
        let primary = parse_hex_color(&track.palette[0], 0x38bdf8);
        let secondary = parse_hex_color(&track.palette[1], 0x6366f1);
        let tid = track.id;
        let is_fav = track.is_favorite;

        // Responsive sizing for large/wide displays (e.g. 2K / 4K monitors)
        let vw = f32::from(viewport.width);
        let vh = f32::from(viewport.height);
        let vp_boost = (vw / 1360.0).clamp(1.0, 1.55);
        let cover_dim = px((vh * 0.48)
            .min(vw * 0.30)
            .clamp(300.0 * self.ui_scale, 560.0 * self.ui_scale));
        let split_gap = px((vw * 0.065).clamp(48.0 * self.ui_scale, 120.0 * self.ui_scale));
        let lyrics_max_w = px((vw * 0.46).clamp(520.0 * self.ui_scale, 1020.0 * self.ui_scale));
        let active_font = self.spx(28.0 * vp_boost);
        let inactive_font = self.spx(20.0 * vp_boost);
        let lyric_gap = self.spx(18.0 * vp_boost);
        let lyric_pad_y = px((vh * 0.24).clamp(64.0, 260.0));
        let title_font = self.spx(22.0 * vp_boost);
        let sub_font = self.spx(14.5 * vp_boost);

        let spec = match (track.sample_rate, track.bit_depth) {
            (Some(sr), Some(bd)) => {
                format!("{:.1} kHz · {bd}-bit · {}", sr as f64 / 1000.0, track.format)
            }
            (Some(sr), None) => format!("{:.1} kHz · {}", sr as f64 / 1000.0, track.format),
            _ => track.format.clone(),
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_8()
            .py_5()
            .bg(linear_gradient(
                135.0,
                linear_color_stop(with_alpha(primary, 0x42), 0.0),
                linear_color_stop(with_alpha(secondary, 0x22), 1.0),
            ))
            // Header row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_4()
                    .child(
                        Button::new("detail-back")
                            .small()
                            .ghost()
                            .icon(svg_icons::arrow_left())
                            .label("返回曲库")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.immersive_mode = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("detail-online-match")
                                    .small()
                                    .ghost()
                                    .disabled(self.is_matching_online)
                                    .icon(svg_icons::search())
                                    .label(if self.is_matching_online {
                                        "匹配中…"
                                    } else {
                                        "在线匹配"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_online_for_current(cx);
                                    })),
                            )
                            .child(
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgba(0xffffff10))
                                    .border_1()
                                    .border_color(rgba(0xffffff1a))
                                    .text_xs()
                                    .text_color(rgba(0xffffffb8))
                                    .child(spec),
                            ),
                    ),
            )
            // Split body: large cover on left + generous synced lyrics on right
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(split_gap)
                    .px_10()
                    // Left: Cover + title + artist + favorite
                    .child(
                        div()
                            .w(cover_dim)
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_5()
                            .child(
                                div()
                                    .size(cover_dim)
                                    .rounded_2xl()
                                    .overflow_hidden()
                                    .bg(rgba(0x141418cc))
                                    .border_1()
                                    .border_color(rgba(0xffffff22))
                                    .shadow_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .map(|d| match track.cover_path.clone() {
                                        Some(cp) => d.child(
                                            img(PathBuf::from(cp))
                                                .size_full()
                                                .object_fit(ObjectFit::Cover),
                                        ),
                                        None => d.child(
                                            svg_icons::disc()
                                                .size(self.spx(72.0 * vp_boost))
                                                .text_color(rgba(0xffffff38)),
                                        ),
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_size(title_font)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .truncate()
                                                    .child(track.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(sub_font)
                                                    .text_color(rgba(0xffffff99))
                                                    .truncate()
                                                    .child(format!(
                                                        "{} · {}",
                                                        track.artist, track.album
                                                    )),
                                            ),
                                    )
                                    .when(tid > 0, |d| {
                                        d.child(
                                            Button::new("detail-fav")
                                                .small()
                                                .ghost()
                                                .icon(
                                                    svg_icons::heart(is_fav).text_color(
                                                        if is_fav {
                                                            rgb(0xf43f5e)
                                                        } else {
                                                            rgba(0xffffff80)
                                                        },
                                                    ),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_favorite(tid, cx);
                                                })),
                                        )
                                    }),
                            ),
                    )
                    // Right: Immersive lyrics
                    .child(
                        div()
                            .id("immersive-lyrics-scroll")
                            .track_scroll(&self.immersive_lyrics_scroll)
                            .on_scroll(cx.listener(|this, _, _, _| {
                                this.last_lyric_scroll_at = Some(Instant::now());
                            }))
                            .flex_1()
                            .max_w(lyrics_max_w)
                            .h_full()
                            .overflow_y_scroll()
                            .py(lyric_pad_y)
                            .flex()
                            .flex_col()
                            .gap(lyric_gap)
                            .map(|d| match &self.lyrics {
                                Some(l) if !l.lines.is_empty() => {
                                    let synced = l.synced;
                                    d.children(l.lines.iter().enumerate().map(|(i, line)| {
                                        let is_active = active_idx == Some(i);
                                        let ts = line.time_secs;
                                        div()
                                            .id(SharedString::from(format!("im-lyr-{i}")))
                                            .when(synced, |el| {
                                                el.cursor_pointer().on_click(cx.listener(
                                                    move |this, _, _, cx| {
                                                        let _ = this.audio.seek(ts);
                                                        this.position_secs = ts;
                                                        this.last_lyric_scroll_at = None;
                                                        this.last_scrolled_lyric_idx = None;
                                                        cx.notify();
                                                    },
                                                ))
                                            })
                                            .when(is_active, |el| {
                                                el.text_size(active_font)
                                                    .line_height(relative(1.32))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                            })
                                            .when(!is_active, |el| {
                                                el.text_size(inactive_font)
                                                    .line_height(relative(1.42))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgba(0xffffff52))
                                                    .hover(|s| s.text_color(rgba(0xffffffb8)))
                                            })
                                            .child(line.text.clone())
                                    }))
                                }
                                _ => d.child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(inactive_font)
                                        .text_color(rgba(0xffffff55))
                                        .child("纯音乐或暂无本地 .lrc / 内嵌歌词"),
                                ),
                            }),
                    ),
            )
    }

    pub(crate) fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(ref track) = self.current_track else {
            return div()
                .w(self.spx(284.0))
                .h_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .rounded_xl()
                .bg(rgba(0x111114d4))
                .border_1()
                .border_color(rgba(0xffffff14))
                .text_xs()
                .text_color(rgba(0xffffff48))
                .child(svg_icons::disc().size(self.spx(32.0)).text_color(rgba(0xffffff2e)))
                .child("未选择曲目");
        };

        let active_lyric_idx = self.active_lyric_index();
        let spec = match (track.sample_rate, track.bit_depth) {
            (Some(sr), Some(bd)) => {
                format!("{:.1} kHz · {bd}-bit · {}", sr as f64 / 1000.0, track.format)
            }
            (Some(sr), None) => format!("{:.1} kHz · {}", sr as f64 / 1000.0, track.format),
            _ => track.format.clone(),
        };

        div()
            .w(self.spx(284.0))
            .h_full()
            .flex_shrink_0()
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
                    .id("inspector-cover")
                    .size(self.spx(250.0))
                    .flex_shrink_0()
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgb(0x1b1b20))
                    .border_1()
                    .border_color(rgba(0xffffff1c))
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgba(0xffffff44)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.immersive_mode = true;
                        cx.notify();
                    }))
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
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .truncate()
                                    .child(track.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff75))
                                    .truncate()
                                    .child(format!("{} · {}", track.artist, track.album)),
                            )
                            .child(div().text_xs().text_color(rgba(0xffffff4d)).child(spec)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("btn-online-match")
                                    .small()
                                    .ghost()
                                    .disabled(self.is_matching_online)
                                    .icon(svg_icons::search())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_online_for_current(cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-open-detail")
                                    .small()
                                    .ghost()
                                    .icon(svg_icons::maximize())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.immersive_mode = true;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Optional online match candidates picker
            .when(!self.online_candidates.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded_lg()
                        .bg(rgba(0xffffff0a))
                        .border_1()
                        .border_color(rgba(0xffffff18))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pb_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgba(0xffffffb0))
                                        .child("选择在线匹配结果"),
                                )
                                .child(
                                    div()
                                        .id("close-cands")
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(rgba(0xffffff66))
                                        .hover(|s| s.text_color(rgb(0xffffff)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.online_candidates.clear();
                                            cx.notify();
                                        }))
                                        .child("收起"),
                                ),
                        )
                        .children(self.online_candidates.iter().take(5).enumerate().map(
                            |(idx, cand)| {
                                div()
                                    .id(SharedString::from(format!("cand-{idx}")))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_2()
                                    .py_1p5()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xffffff14)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.apply_online_candidate(idx, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0xffffff))
                                                    .truncate()
                                                    .child(cand.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgba(0xffffff60))
                                                    .truncate()
                                                    .child(cand.artist.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgba(0xffffff10))
                                            .text_xs()
                                            .text_color(rgba(0xffffff80))
                                            .child(cand.source.clone()),
                                    )
                            },
                        )),
                )
            })
            .child(
                div()
                    .id("lyrics-scroll")
                    .track_scroll(&self.lyrics_scroll)
                    .on_scroll(cx.listener(|this, _, _, _| {
                        this.last_lyric_scroll_at = Some(Instant::now());
                    }))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .border_t_1()
                    .border_color(rgba(0xffffff14))
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .map(|d| match &self.lyrics {
                        Some(l) if !l.lines.is_empty() => {
                            let synced = l.synced;
                            d.children(l.lines.iter().enumerate().map(|(i, line)| {
                                let is_active = active_lyric_idx == Some(i);
                                let ts = line.time_secs;
                                div()
                                    .id(SharedString::from(format!("lyr-{i}")))
                                    .text_sm()
                                    .when(synced, |el| {
                                        el.cursor_pointer().on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                let _ = this.audio.seek(ts);
                                                this.position_secs = ts;
                                                this.last_lyric_scroll_at = None;
                                                this.last_scrolled_lyric_idx = None;
                                                cx.notify();
                                            },
                                        ))
                                    })
                                    .when(is_active, |el| {
                                        el.font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xffffff))
                                    })
                                    .when(!is_active, |el| el.text_color(rgba(0xffffff60)))
                                    .child(line.text.clone())
                            }))
                        }
                        _ => d.child(
                            div()
                                .text_xs()
                                .text_color(rgba(0xffffff45))
                                .child("暂无本地 .lrc 或内嵌歌词"),
                        ),
                    }),
            )
    }

    pub(crate) fn render_player_dock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent_rgb();
        let progress_ratio = if self.duration_secs > 0.0 {
            (self.position_secs / self.duration_secs).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let vol_ratio = if self.muted {
            0.0
        } else {
            self.volume.clamp(0.0, 1.0)
        };
        let cur_id = self.current_track.as_ref().map(|t| t.id).unwrap_or(0);
        let cur_fav = self
            .current_track
            .as_ref()
            .map(|t| t.is_favorite)
            .unwrap_or(false);

        div()
            .h(self.spx(86.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_5()
            .bg(rgba(0x0b0b0ee6))
            .border_t_1()
            .border_color(rgba(0xffffff16))
            // Left: clickable cover (opens Song Detail view) + track summary + favorite
            .child(
                div()
                    .w(self.spx(270.0))
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .id("dock-cover-btn")
                            .size(self.spx(50.0))
                            .flex_shrink_0()
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(rgb(0x1b1b20))
                            .border_1()
                            .border_color(rgba(0xffffff1a))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(self.current_track.is_some(), |d| {
                                d.cursor_pointer()
                                    .hover(|s| s.border_color(rgba(0xffffff48)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.immersive_mode = !this.immersive_mode;
                                        cx.notify();
                                    }))
                            })
                            .map(|d| {
                                match self.current_track.as_ref().and_then(|t| t.cover_path.clone()) {
                                    Some(cp) => d.child(
                                        img(PathBuf::from(cp))
                                            .size_full()
                                            .object_fit(ObjectFit::Cover),
                                    ),
                                    None => d.child(
                                        svg_icons::music_note()
                                            .size(self.spx(20.0))
                                            .text_color(rgba(0xffffff40)),
                                    ),
                                }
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
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xffffff))
                                    .truncate()
                                    .child(
                                        self.current_track
                                            .as_ref()
                                            .map(|t| t.title.clone())
                                            .unwrap_or_else(|| "未在播放".to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgba(0xffffff66))
                                    .truncate()
                                    .child(
                                        self.current_track
                                            .as_ref()
                                            .map(|t| t.artist.clone())
                                            .unwrap_or_else(|| "未选择曲目".to_string()),
                                    ),
                            ),
                    )
                    .when(cur_id > 0, |d| {
                        d.child(
                            Button::new("dock-fav")
                                .small()
                                .ghost()
                                .icon(svg_icons::heart(cur_fav).text_color(if cur_fav {
                                    rgb(0xf43f5e)
                                } else {
                                    rgba(0xffffff70)
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_favorite(cur_id, cx);
                                })),
                        )
                    }),
            )
            // Center: transport controls + progress bar
            .child(
                div()
                    .flex_1()
                    .max_w(self.spx(560.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("btn-shuffle")
                                    .small()
                                    .when(!self.shuffle, |b| b.ghost())
                                    .icon(svg_icons::shuffle())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.shuffle = !this.shuffle;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-prev")
                                    .small()
                                    .ghost()
                                    .icon(svg_icons::prev())
                                    .on_click(cx.listener(|this, _, _, cx| this.play_prev(cx))),
                            )
                            .child(
                                Button::new("btn-play")
                                    .small()
                                    .primary()
                                    .icon(if self.is_playing {
                                        svg_icons::pause()
                                    } else {
                                        svg_icons::play()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_play_pause(cx)
                                    })),
                            )
                            .child(
                                Button::new("btn-next")
                                    .small()
                                    .ghost()
                                    .icon(svg_icons::next())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.play_next(false, cx)
                                    })),
                            )
                            .child(
                                Button::new("btn-repeat")
                                    .small()
                                    .when(self.repeat_mode == RepeatMode::Off, |b| b.ghost())
                                    .icon(svg_icons::repeat())
                                    .when(self.repeat_mode == RepeatMode::One, |b| b.label("1"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.repeat_mode = match this.repeat_mode {
                                            RepeatMode::All => RepeatMode::One,
                                            RepeatMode::One => RepeatMode::Off,
                                            RepeatMode::Off => RepeatMode::All,
                                        };
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .w(self.spx(38.0))
                                    .text_right()
                                    .text_xs()
                                    .text_color(rgba(0xffffff66))
                                    .child(format_time(self.position_secs)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(self.spx(6.0))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(rgba(0xffffff1f))
                                    .flex()
                                    .children((0..50).map(|step| {
                                        let frac = (step as f64 + 1.0) / 50.0;
                                        let filled = (step as f64 / 50.0) <= progress_ratio;
                                        div()
                                            .id(SharedString::from(format!("seek-{step}")))
                                            .flex_1()
                                            .h_full()
                                            .cursor_pointer()
                                            .when(filled, |d| d.bg(rgb(accent)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.duration_secs > 0.0 {
                                                    let target = this.duration_secs * frac;
                                                    let _ = this.audio.seek(target);
                                                    this.position_secs = target;
                                                    cx.notify();
                                                }
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .w(self.spx(38.0))
                                    .text_xs()
                                    .text_color(rgba(0xffffff66))
                                    .child(format_time(self.duration_secs)),
                            ),
                    ),
            )
            // Right: Detail view toggle + inspector toggle + mute + volume bar
            .child(
                div()
                    .w(self.spx(270.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .when(self.current_track.is_some(), |d| {
                        d.child(
                            Button::new("dock-detail-toggle")
                                .small()
                                .when(!self.immersive_mode, |b| b.ghost())
                                .icon(svg_icons::maximize())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.immersive_mode = !this.immersive_mode;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("dock-inspector-toggle")
                            .small()
                            .when(!self.show_inspector, |b| b.ghost())
                            .icon(svg_icons::panel_right())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_inspector = !this.show_inspector;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-mute")
                            .small()
                            .ghost()
                            .icon(if self.muted || self.volume == 0.0 {
                                svg_icons::volume_mute()
                            } else {
                                svg_icons::volume()
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.muted = !this.muted;
                                let _ = this
                                    .audio
                                    .set_volume(if this.muted { 0.0 } else { this.volume });
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .w(self.spx(96.0))
                            .h(self.spx(6.0))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(rgba(0xffffff1f))
                            .flex()
                            .children((0..20).map(|step| {
                                let target_vol = (step as f32 + 1.0) / 20.0;
                                let filled = (step as f32 / 20.0) < vol_ratio;
                                div()
                                    .id(SharedString::from(format!("vol-{step}")))
                                    .flex_1()
                                    .h_full()
                                    .cursor_pointer()
                                    .when(filled, |d| d.bg(rgb(accent)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.muted = false;
                                        this.volume = target_vol;
                                        let _ = this.audio.set_volume(target_vol);
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
    }
}
