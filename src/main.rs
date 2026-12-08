#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use lumina_gpui::core;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use crate::core::audio::AudioEngine;
use crate::core::db::Database;
use crate::ui::MusicAppView;

fn data_paths() -> (PathBuf, PathBuf, PathBuf) {
    // Share the existing local music library & CD cache directory if present
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dev.liquidglass.music");
    let db_path = base.join("lumina.db");
    let covers_dir = base.join("covers");
    let lyrics_dir = base.join("lyrics");
    let _ = std::fs::create_dir_all(&covers_dir);
    let _ = std::fs::create_dir_all(&lyrics_dir);
    (db_path, covers_dir, lyrics_dir)
}

fn main() {
    let (db_path, covers_dir, lyrics_dir) = data_paths();
    let db = Arc::new(Database::open(&db_path).expect("Failed to open SQLite database"));
    let audio = Arc::new(AudioEngine::new());

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);

        let bounds = Bounds::centered(None, size(px(1240.0), px(800.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(920.0), px(620.0))),
            titlebar: Some(TitlebarOptions {
                title: Some("Lumina Music".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        let db_clone = Arc::clone(&db);
        let audio_clone = Arc::clone(&audio);
        let covers_clone = covers_dir.clone();
        let lyrics_clone = lyrics_dir.clone();

        if let Err(err) = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                MusicAppView::new(
                    db_clone,
                    audio_clone,
                    covers_clone,
                    lyrics_clone,
                    window,
                    cx,
                )
            })
        }) {
            eprintln!("Failed to open window: {err:?}");
        }
    });
}
