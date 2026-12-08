use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::core::db::Database;
use crate::core::models::ScanSummary;

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "wav", "m4a", "aac", "ogg", "opus", "aiff", "aif", "alac",
];

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn format_badge(ext: &str, sample_rate: Option<u32>, bit_depth: Option<u32>) -> String {
    let upper = ext.to_ascii_uppercase();
    let is_lossless = matches!(upper.as_str(), "FLAC" | "WAV" | "ALAC" | "AIFF" | "AIF");
    let is_hires =
        is_lossless && (sample_rate.unwrap_or(0) >= 88_200 || bit_depth.unwrap_or(0) >= 24);
    if is_hires {
        "HiRes".to_string()
    } else if upper.len() <= 6 {
        upper
    } else {
        "AUDIO".to_string()
    }
}

fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Extract 3 rich colors from cover artwork for Liquid Glass radial-gradient backdrops.
fn extract_palette(img: &image::DynamicImage) -> [String; 3] {
    let small = img.resize_exact(24, 24, FilterType::Triangle).to_rgb8();
    let mut best_vibrant = (56u8, 189u8, 248u8);
    let mut best_score = 0.0f32;
    let mut second_vibrant = (99u8, 102u8, 241u8);
    let mut second_score = 0.0f32;

    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut count = 0u64;

    for pixel in small.pixels() {
        let [r, g, b] = pixel.0;
        r_sum += r as u64;
        g_sum += g as u64;
        b_sum += b as u64;
        count += 1;

        let max_c = r.max(g).max(b) as f32;
        let min_c = r.min(g).min(b) as f32;
        let sat = if max_c > 0.0 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
        // Prefer saturated, mid-bright colors that refract beautifully through Liquid Glass
        let luma_weight = 1.0 - (luma - 0.52).abs() * 1.6;
        let score = sat * luma_weight.max(0.05);

        if score > best_score {
            let diff = ((r as i32 - best_vibrant.0 as i32).abs()
                + (g as i32 - best_vibrant.1 as i32).abs()
                + (b as i32 - best_vibrant.2 as i32).abs()) as f32;
            if diff > 90.0 {
                second_vibrant = best_vibrant;
                second_score = best_score;
            }
            best_vibrant = (r, g, b);
            best_score = score;
        } else if score > second_score {
            let diff = ((r as i32 - best_vibrant.0 as i32).abs()
                + (g as i32 - best_vibrant.1 as i32).abs()
                + (b as i32 - best_vibrant.2 as i32).abs()) as f32;
            if diff > 90.0 {
                second_vibrant = (r, g, b);
                second_score = score;
            }
        }
    }

    let avg_r = (r_sum / count.max(1)) as u8;
    let avg_g = (g_sum / count.max(1)) as u8;
    let avg_b = (b_sum / count.max(1)) as u8;
    // Deep anchor shade for dark mode readability
    let deep = (
        (avg_r as f32 * 0.22) as u8,
        (avg_g as f32 * 0.22) as u8,
        (avg_b as f32 * 0.26) as u8,
    );

    [
        rgb_to_hex(best_vibrant.0, best_vibrant.1, best_vibrant.2),
        rgb_to_hex(second_vibrant.0, second_vibrant.1, second_vibrant.2),
        rgb_to_hex(deep.0, deep.1, deep.2),
    ]
}

pub fn save_cover_bytes_and_palette(
    cover_bytes: &[u8],
    covers_dir: &Path,
) -> Option<(String, [String; 3])> {
    let mut hasher = Sha256::new();
    hasher.update(cover_bytes);
    let hash = hex::encode(hasher.finalize());
    let file_name = format!("{}.jpg", &hash[..24]);
    let target = covers_dir.join(file_name);

    let img = image::load_from_memory(cover_bytes).ok()?;
    let palette = extract_palette(&img);

    if !target.exists() {
        let _ = std::fs::create_dir_all(covers_dir);
        let resized = if img.width() > 512 || img.height() > 512 {
            img.resize(512, 512, FilterType::Triangle)
        } else {
            img
        };
        if resized.to_rgb8().save(&target).is_err() {
            return None;
        }
    }

    Some((target.to_string_lossy().to_string(), palette))
}

fn find_folder_cover(audio_path: &Path) -> Option<Vec<u8>> {
    let parent = audio_path.parent()?;
    for candidate in ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg"] {
        let p = parent.join(candidate);
        if p.is_file() {
            if let Ok(bytes) = std::fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}

fn fallback_palette_for_text(seed: &str) -> [String; 3] {
    let presets: [[&str; 3]; 6] = [
        ["#38bdf8", "#818cf8", "#0f172a"],
        ["#f472b6", "#c084fc", "#1e1028"],
        ["#34d399", "#2dd4bf", "#09211d"],
        ["#fb923c", "#f43f5e", "#241114"],
        ["#60a5fa", "#22d3ee", "#0b1a2e"],
        ["#a78bfa", "#f472b6", "#19112b"],
    ];
    let hash: usize = seed.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize));
    let p = presets[hash % presets.len()];
    [p[0].to_string(), p[1].to_string(), p[2].to_string()]
}

pub fn scan_folder(
    db: &Database,
    folder: &Path,
    covers_dir: &Path,
) -> Result<ScanSummary, String> {
    if !folder.exists() {
        return Err(format!("Folder does not exist: {}", folder.display()));
    }
    let folder_str = folder.to_string_lossy().to_string();
    db.add_folder(&folder_str)?;

    let mut scanned_files = 0usize;
    let mut imported_tracks = 0usize;
    let mut skipped_files = 0usize;

    for entry in WalkDir::new(folder).follow_links(true).into_iter().flatten() {
        let path: PathBuf = entry.into_path();
        if !path.is_file() || !is_audio_file(&path) {
            continue;
        }
        scanned_files += 1;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("audio")
            .to_string();
        let file_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown Track")
            .to_string();

        let Ok(tagged_file) = lofty::read_from_path(&path) else {
            skipped_files += 1;
            continue;
        };

        let props = tagged_file.properties();
        let duration_secs = props.duration().as_secs_f64();
        let sample_rate = props.sample_rate();
        let bit_depth = props.bit_depth().map(|b| b as u32);
        let format = format_badge(&ext, sample_rate, bit_depth);

        let tag = tagged_file
            .primary_tag()
            .or_else(|| tagged_file.first_tag());

        let title = tag
            .and_then(|t| t.title().map(|s| s.into_owned()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(file_stem);
        let artist = tag
            .and_then(|t| t.artist().map(|s| s.into_owned()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "未知歌手".to_string());
        let album = tag
            .and_then(|t| t.album().map(|s| s.into_owned()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "未知专辑".to_string());
        let track_number = tag.and_then(|t| t.track());
        let year = tag.and_then(|t| t.year());

        let embedded_cover = tag
            .and_then(|t| t.pictures().first())
            .map(|p| p.data().to_vec());
        let cover_bytes = embedded_cover.or_else(|| find_folder_cover(&path));

        let (cover_path, palette) = match cover_bytes
            .as_deref()
            .and_then(|bytes| save_cover_bytes_and_palette(bytes, covers_dir))
        {
            Some((cp, pal)) => (Some(cp), pal),
            None => (None, fallback_palette_for_text(&format!("{artist}-{album}"))),
        };

        let path_str = path.to_string_lossy().to_string();
        if db
            .upsert_track(
                &path_str,
                &title,
                &artist,
                &album,
                duration_secs,
                track_number,
                year,
                &format,
                sample_rate,
                bit_depth,
                cover_path.as_deref(),
                &palette,
            )
            .is_ok()
        {
            imported_tracks += 1;
        } else {
            skipped_files += 1;
        }
    }

    Ok(ScanSummary {
        scanned_files,
        imported_tracks,
        skipped_files,
        folder: folder_str,
    })
}
