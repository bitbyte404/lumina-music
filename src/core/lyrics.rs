use std::path::Path;

use lofty::prelude::TaggedFileExt;
use lofty::tag::ItemKey;

use crate::core::models::{LyricLine, LyricsResult};

fn parse_timestamp(tag: &str) -> Option<f64> {
    let mut parts = tag.split(':');
    let mins: f64 = parts.next()?.trim().parse().ok()?;
    let secs: f64 = parts.next()?.trim().parse().ok()?;
    Some(mins * 60.0 + secs)
}

pub fn parse_lrc(raw: &str) -> LyricsResult {
    let mut lines: Vec<LyricLine> = Vec::new();

    for raw_line in raw.lines() {
        let mut rest = raw_line.trim();
        let mut timestamps: Vec<f64> = Vec::new();

        while rest.starts_with('[') {
            if let Some(end) = rest.find(']') {
                let inner = &rest[1..end];
                if let Some(ts) = parse_timestamp(inner) {
                    timestamps.push(ts);
                }
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }

        let text = rest.trim();
        if !timestamps.is_empty() && !text.is_empty() {
            for ts in timestamps {
                lines.push(LyricLine {
                    time_secs: ts,
                    text: text.to_string(),
                });
            }
        }
    }

    if !lines.is_empty() {
        lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
        LyricsResult {
            synced: true,
            lines,
            raw_text: Some(raw.to_string()),
        }
    } else {
        let plain: Vec<LyricLine> = raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .enumerate()
            .map(|(idx, text)| LyricLine {
                time_secs: idx as f64,
                text: text.to_string(),
            })
            .collect();
        LyricsResult {
            synced: false,
            lines: plain,
            raw_text: Some(raw.to_string()),
        }
    }
}

pub fn load_lyrics_for_track(audio_path: &str) -> LyricsResult {
    let path = Path::new(audio_path);

    // 1. Check sibling .lrc file
    let lrc_path = path.with_extension("lrc");
    if lrc_path.is_file() {
        if let Ok(content) = std::fs::read_to_string(&lrc_path) {
            if !content.trim().is_empty() {
                return parse_lrc(&content);
            }
        }
    }

    // 2. Fallback to embedded lyrics tag
    if let Ok(tagged) = lofty::read_from_path(path) {
        let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
        if let Some(embedded) = tag.and_then(|t| t.get_string(&ItemKey::Lyrics)) {
            if !embedded.trim().is_empty() {
                return parse_lrc(embedded);
            }
        }
    }

    LyricsResult {
        synced: false,
        lines: Vec::new(),
        raw_text: None,
    }
}
