//! Synced LRC lyrics parsing, lrclib.net search selection, title cleanup, and URL encoding.

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at_ms: u64,
    pub text: String,
}

/// Parse a timestamp inside `[...]` such as `mm:ss`, `mm:ss.xx`, or `mm:ss.xxx`.
fn parse_timestamp(inner: &str) -> Option<u64> {
    let colon = inner.find(':')?;
    let min_str = &inner[..colon];
    let sec_part = &inner[colon + 1..];

    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;

    let (sec_str, frac_ms) = if let Some(dot) = sec_part.find('.') {
        let s = &sec_part[..dot];
        let f = &sec_part[dot + 1..];
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let ms = match f.len() {
            1 => f.parse::<u64>().ok()?.saturating_mul(100),
            2 => f.parse::<u64>().ok()?.saturating_mul(10),
            _ => f[..3].parse::<u64>().ok()?,
        };
        (s, ms)
    } else {
        (sec_part, 0)
    };

    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;

    Some(
        minutes
            .saturating_mul(60_000)
            .saturating_add(seconds.saturating_mul(1_000))
            .saturating_add(frac_ms),
    )
}

/// Parse synced LRC text into timestamped lines sorted by `at_ms`.
///
/// Supports multiple timestamps per line, `[mm:ss.xx]`, `[mm:ss.xxx]`, and `[mm:ss]`,
/// and skips metadata tags such as `[ar:...]`, `[ti:...]`, `[offset:...]`.
pub fn parse_lrc(s: &str) -> Vec<Line> {
    let mut lines = Vec::new();

    for raw in s.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();

        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close) = after_open.find(']') else {
                break;
            };
            let inside = &after_open[..close];
            if let Some(ms) = parse_timestamp(inside) {
                stamps.push(ms);
                rest = after_open[close + 1..].trim_start();
            } else {
                break;
            }
        }

        if stamps.is_empty() {
            continue;
        }

        let text = rest.trim().to_string();
        for at_ms in stamps {
            lines.push(Line {
                at_ms,
                text: text.clone(),
            });
        }
    }

    lines.sort_by_key(|l| l.at_ms);
    lines
}

#[derive(Deserialize)]
struct SearchEntry {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    duration: Option<f64>,
}

/// Pick the best synced lyrics from an lrclib.net search JSON array.
///
/// Chooses the entry with synced lyrics whose duration is closest to `duration_s`,
/// rejecting candidates more than 6 seconds away.
pub fn from_search_json(json: &str, duration_s: f64) -> Vec<Line> {
    if !duration_s.is_finite() {
        return Vec::new();
    }
    let Ok(entries) = serde_json::from_str::<Vec<SearchEntry>>(json) else {
        return Vec::new();
    };

    let mut best: Option<(f64, Vec<Line>)> = None;

    for entry in entries {
        let Some(dur) = entry.duration else {
            continue;
        };
        if !dur.is_finite() {
            continue;
        }
        let diff = (dur - duration_s).abs();
        if diff > 6.0 {
            continue;
        }
        let Some(raw) = entry.synced_lyrics.as_deref() else {
            continue;
        };
        if raw.trim().is_empty() {
            continue;
        }
        let parsed = parse_lrc(raw);
        if parsed.is_empty() {
            continue;
        }
        let better = match &best {
            None => true,
            Some((best_diff, _)) => diff < *best_diff,
        };
        if better {
            best = Some((diff, parsed));
        }
    }

    best.map(|(_, lines)| lines).unwrap_or_default()
}

/// Binary search for the active lyric line at `pos_ms`.
///
/// Returns the largest index `i` such that `lines[i].at_ms <= pos_ms`, or `None`
/// if `lines` is empty or `pos_ms` precedes the first line.
pub fn index_at(lines: &[Line], pos_ms: u64) -> Option<usize> {
    let idx = lines.partition_point(|l| l.at_ms <= pos_ms);
    idx.checked_sub(1)
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let end = pos + needle.len();
        let before_ok = haystack[..pos]
            .chars()
            .next_back()
            .map_or(true, |c| !c.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .map_or(true, |c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = pos + needle.len();
    }
    false
}

fn is_noise_tag(content: &str) -> bool {
    let lower = content.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }

    const PREFIXES: &[&str] = &["feat.", "feat ", "ft.", "ft ", "featuring ", "prod.", "prod "];
    if PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }

    const KEYWORDS: &[&str] = &[
        "official",
        "video",
        "audio",
        "lyric",
        "lyrics",
        "visualizer",
        "visualiser",
        "remaster",
        "remastered",
        "explicit",
        "radio edit",
        "bonus track",
        "deluxe",
        "music video",
        "m/v",
        "mv",
        "hd",
        "hq",
        "4k",
        "topic",
        "feat",
        "ft",
        "featuring",
    ];
    KEYWORDS.iter().any(|kw| contains_word(&lower, kw))
}

fn strip_trailing_bracket(s: &str) -> Option<&str> {
    let trimmed = s.trim_end();
    let (open, close) = if trimmed.ends_with(')') {
        ('(', ')')
    } else if trimmed.ends_with(']') {
        ('[', ']')
    } else {
        return None;
    };

    let mut depth = 0usize;
    let mut open_idx = None;
    for (idx, ch) in trimmed.char_indices().rev() {
        if ch == close {
            depth += 1;
        } else if ch == open {
            depth -= 1;
            if depth == 0 {
                open_idx = Some(idx);
                break;
            }
        }
    }
    let start = open_idx?;
    let inner = &trimmed[start + open.len_utf8()..trimmed.len() - close.len_utf8()];
    if is_noise_tag(inner) {
        Some(trimmed[..start].trim_end())
    } else {
        None
    }
}

fn strip_trailing_feat(s: &str) -> Option<&str> {
    let lower = s.to_ascii_lowercase();
    const MARKERS: &[&str] = &[" feat. ", " feat ", " ft. ", " ft ", " featuring "];
    let mut earliest: Option<usize> = None;
    for marker in MARKERS {
        if let Some(idx) = lower.find(marker) {
            earliest = Some(earliest.map_or(idx, |e| e.min(idx)));
        }
    }
    earliest.map(|idx| s[..idx].trim_end())
}

fn strip_trailing_dash_noise(s: &str) -> Option<&str> {
    let trimmed = s.trim_end();
    for sep in [" - ", " | "] {
        if let Some(idx) = trimmed.rfind(sep) {
            let tail = &trimmed[idx + sep.len()..];
            if is_noise_tag(tail) {
                return Some(trimmed[..idx].trim_end());
            }
        }
    }
    None
}

/// Strip common media suffixes such as `(Official Video)`, `[Lyrics]`, and `feat. ...`.
pub fn clean_title(s: &str) -> String {
    let mut current = s.trim();

    loop {
        if let Some(next) = strip_trailing_bracket(current) {
            current = next;
            continue;
        }
        if let Some(next) = strip_trailing_dash_noise(current) {
            current = next;
            continue;
        }
        if let Some(next) = strip_trailing_feat(current) {
            current = next;
            continue;
        }
        break;
    }

    current.trim().to_string()
}

/// Percent-encode a UTF-8 string per RFC 3986 (unreserved: `A-Z a-z 0-9 - _ . ~`).
pub fn urlencode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_formats_multi_stamp_and_metadata() {
        let lrc = "\
[ar:Some Artist]
[ti:Some Title]
[offset:500]
[01:02.345]Third line
[00:10.50][00:30]Repeated chorus
[00:05.5]First line
[00:20]
invalid line without stamp
";
        let lines = parse_lrc(lrc);
        assert_eq!(
            lines,
            vec![
                Line { at_ms: 5_500, text: "First line".into() },
                Line { at_ms: 10_500, text: "Repeated chorus".into() },
                Line { at_ms: 20_000, text: "".into() },
                Line { at_ms: 30_000, text: "Repeated chorus".into() },
                Line { at_ms: 62_345, text: "Third line".into() },
            ]
        );
    }

    #[test]
    fn from_search_json_picks_closest_within_6s() {
        let json = r#"[
            { "duration": 200.0, "syncedLyrics": null },
            { "duration": 201.0, "syncedLyrics": "[00:01.00]Farther" },
            { "duration": 199.5, "syncedLyrics": "[00:02.00]Closest" },
            { "duration": 200.0, "syncedLyrics": "   " }
        ]"#;
        let lines = from_search_json(json, 200.0);
        assert_eq!(
            lines,
            vec![Line {
                at_ms: 2_000,
                text: "Closest".into()
            }]
        );

        // Reject when more than 6s away
        let far = r#"[{ "duration": 206.1, "syncedLyrics": "[00:01.00]Too far" }]"#;
        assert!(from_search_json(far, 200.0).is_empty());

        // Accept at exactly 6s away
        let edge = r#"[{ "duration": 206.0, "syncedLyrics": "[00:01.00]Edge" }]"#;
        assert_eq!(from_search_json(edge, 200.0).len(), 1);

        // Bad JSON / NaN duration
        assert!(from_search_json("not json", 200.0).is_empty());
        assert!(from_search_json(json, f64::NAN).is_empty());
    }

    #[test]
    fn index_at_binary_search() {
        let lines = vec![
            Line { at_ms: 1_000, text: "a".into() },
            Line { at_ms: 3_000, text: "b".into() },
            Line { at_ms: 5_000, text: "c".into() },
        ];
        assert_eq!(index_at(&[], 1_000), None);
        assert_eq!(index_at(&lines, 0), None);
        assert_eq!(index_at(&lines, 999), None);
        assert_eq!(index_at(&lines, 1_000), Some(0));
        assert_eq!(index_at(&lines, 2_999), Some(0));
        assert_eq!(index_at(&lines, 3_000), Some(1));
        assert_eq!(index_at(&lines, 5_000), Some(2));
        assert_eq!(index_at(&lines, 99_999), Some(2));
    }

    #[test]
    fn clean_title_strips_suffixes() {
        assert_eq!(clean_title("Bohemian Rhapsody (Official Video)"), "Bohemian Rhapsody");
        assert_eq!(clean_title("Hello [Lyrics]"), "Hello");
        assert_eq!(clean_title("Song Name (feat. Someone) [Official Audio]"), "Song Name");
        assert_eq!(clean_title("Track feat. Artist A (HD)"), "Track");
        assert_eq!(clean_title("Track ft. Artist B"), "Track");
        assert_eq!(clean_title("Track - Official Music Video"), "Track");
        assert_eq!(clean_title("Şarkı (Official Lyric Video)"), "Şarkı");
        // Keep meaningful non-noise parentheticals
        assert_eq!(clean_title("Song (Part 2)"), "Song (Part 2)");
    }

    #[test]
    fn urlencode_ascii_and_utf8() {
        assert_eq!(urlencode("hello world"), "hello%20world");
        assert_eq!(urlencode("a-b_c.d~123"), "a-b_c.d~123");
        assert_eq!(urlencode("a&b=c?d"), "a%26b%3Dc%3Fd");
        assert_eq!(urlencode("ş"), "%C5%9F");
    }
}
