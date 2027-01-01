//! Xterm VT sequence encoding for keyboard/mouse input and URL hit-testing.

/// Modifier key state for keyboard and mouse input.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    /// Xterm modifier parameter: `1 + shift(1) + alt(2) + ctrl(4)`.
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + if self.alt { 2 } else { 0 } + if self.ctrl { 4 } else { 0 }
    }
}

/// Encode a Windows virtual key code that does not produce a character as an xterm VT sequence.
///
/// Handles arrows, Home, End, PageUp, PageDown, Insert, Delete, F1–F12, and Shift+Tab.
/// Returns `None` for all other keys (including plain Tab).
pub fn key(vk: u16, m: Mods, app_cursor: bool) -> Option<Vec<u8>> {
    let param = m.param();

    // Arrows, Home, End: ESC O x (app_cursor, no mods), ESC [ x (no mods), ESC [ 1 ; m x (with mods).
    let cursor_letter = match vk {
        0x26 => Some(b'A'), // Up
        0x28 => Some(b'B'), // Down
        0x27 => Some(b'C'), // Right
        0x25 => Some(b'D'), // Left
        0x24 => Some(b'H'), // Home
        0x23 => Some(b'F'), // End
        _ => None,
    };
    if let Some(letter) = cursor_letter {
        return Some(if param == 1 {
            let prefix = if app_cursor { b'O' } else { b'[' };
            vec![0x1b, prefix, letter]
        } else {
            vec![0x1b, b'[', b'1', b';', b'0' + param, letter]
        });
    }

    // F1–F4: ESC O P..S without modifiers, ESC [ 1 ; m P..S with modifiers.
    let f1_f4 = match vk {
        0x70 => Some(b'P'),
        0x71 => Some(b'Q'),
        0x72 => Some(b'R'),
        0x73 => Some(b'S'),
        _ => None,
    };
    if let Some(letter) = f1_f4 {
        return Some(if param == 1 {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', b'1', b';', b'0' + param, letter]
        });
    }

    // Tilde keys: ESC [ n ~ without modifiers, ESC [ n ; m ~ with modifiers.
    let tilde_code: Option<u8> = match vk {
        0x2D => Some(2),  // Insert
        0x2E => Some(3),  // Delete
        0x21 => Some(5),  // PageUp
        0x22 => Some(6),  // PageDown
        0x74 => Some(15), // F5
        0x75 => Some(17), // F6
        0x76 => Some(18), // F7
        0x77 => Some(19), // F8
        0x78 => Some(20), // F9
        0x79 => Some(21), // F10
        0x7A => Some(23), // F11
        0x7B => Some(24), // F12
        _ => None,
    };
    if let Some(code) = tilde_code {
        return Some(if param == 1 {
            format!("\x1b[{code}~").into_bytes()
        } else {
            format!("\x1b[{code};{param}~").into_bytes()
        });
    }

    // Shift+Tab produces CSI Z; plain Tab is handled via WM_CHAR.
    if vk == 0x09 && m.shift {
        return Some(vec![0x1b, b'[', b'Z']);
    }

    None
}

/// Encode a `WM_CHAR` character and modifier state into terminal input bytes.
pub fn ch(c: char, m: Mods) -> Vec<u8> {
    match c {
        // Backspace -> DEL (0x7f), prefixed with ESC when Alt is held.
        '\u{8}' => {
            if m.alt {
                vec![0x1b, 0x7f]
            } else {
                vec![0x7f]
            }
        }
        // Ctrl+Backspace -> BS (0x08).
        '\u{7f}' => vec![0x08],
        // Enter; Shift+Enter prefixes ESC.
        '\r' => {
            if m.shift {
                vec![0x1b, b'\r']
            } else {
                vec![b'\r']
            }
        }
        // Ctrl+Enter -> LF.
        '\n' => vec![b'\n'],
        // All other characters as UTF-8, prefixed with ESC when Alt is held.
        _ => {
            let mut buf = [0u8; 4];
            let bytes = c.encode_utf8(&mut buf).as_bytes();
            let mut out = Vec::with_capacity(usize::from(m.alt) + bytes.len());
            if m.alt {
                out.push(0x1b);
            }
            out.extend_from_slice(bytes);
            out
        }
    }
}

/// Encode clipboard text for pasting into the terminal.
///
/// Normalizes `\r\n` and `\n` to `\r`. When `bracketed` is true, strips all ESC bytes
/// from the text and wraps it in `ESC[200~` ... `ESC[201~`.
pub fn paste(s: &str, bracketed: bool) -> Vec<u8> {
    let extra = if bracketed { 12 } else { 0 };
    let mut out = Vec::with_capacity(s.len().saturating_add(extra));
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
    }

    let bytes = s.as_bytes();
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\r' => {
                out.push(b'\r');
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
            }
            b'\n' => out.push(b'\r'),
            0x1b if bracketed => {}
            _ => out.push(b),
        }
        i += 1;
    }

    if bracketed {
        out.extend_from_slice(b"\x1b[201~");
    }
    out
}

/// Kind of mouse event for VT mouse reporting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    Move,
}

/// Encode a mouse event as an xterm SGR (1006) or normal (X10) VT mouse sequence.
///
/// `button`: `0` left, `1` middle, `2` right, `64` wheel up, `65` wheel down, `3` none.
/// `col` and `row` are 0-based. Returns `None` if coordinates cannot be represented
/// (e.g. exceeding 222 in non-SGR mode).
pub fn mouse(
    button: u8,
    kind: MouseKind,
    col: usize,
    row: usize,
    m: Mods,
    sgr: bool,
) -> Option<Vec<u8>> {
    let mods = if m.shift { 4u16 } else { 0 }
        + if m.alt { 8 } else { 0 }
        + if m.ctrl { 16 } else { 0 }
        + if kind == MouseKind::Move { 32 } else { 0 };

    if sgr {
        let cb = u16::from(button) + mods;
        let x = col.checked_add(1)?;
        let y = row.checked_add(1)?;
        let suffix = if kind == MouseKind::Release { 'm' } else { 'M' };
        Some(format!("\x1b[<{cb};{x};{y}{suffix}").into_bytes())
    } else {
        if col > 222 || row > 222 {
            return None;
        }
        let base = if kind == MouseKind::Release { 3u8 } else { button };
        let cb = u8::try_from(u16::from(base) + mods + 32).ok()?;
        Some(vec![
            0x1b,
            b'[',
            b'M',
            cb,
            (col + 33) as u8,
            (row + 33) as u8,
        ])
    }
}

/// Return whether `c` can appear inside a URL token.
pub fn is_url_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(
            c,
            '-' | '.'
                | '_'
                | '~'
                | ':'
                | '/'
                | '?'
                | '#'
                | '['
                | ']'
                | '@'
                | '!'
                | '$'
                | '&'
                | '\''
                | '('
                | ')'
                | '*'
                | '+'
                | ','
                | ';'
                | '='
                | '%'
        )
}

/// Match an `http://` or `https://` scheme prefix starting at `line[i]`.
fn match_scheme(line: &[char], i: usize) -> Option<usize> {
    if i > 0 && line.get(i - 1).is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    const HTTPS: [char; 8] = ['h', 't', 't', 'p', 's', ':', '/', '/'];
    const HTTP: [char; 7] = ['h', 't', 't', 'p', ':', '/', '/'];
    let rest = line.get(i..)?;
    if rest
        .get(..HTTPS.len())
        .is_some_and(|s| s.iter().zip(HTTPS.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b)))
    {
        return Some(HTTPS.len());
    }
    if rest
        .get(..HTTP.len())
        .is_some_and(|s| s.iter().zip(HTTP.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b)))
    {
        return Some(HTTP.len());
    }
    None
}

/// Find an `http://` or `https://` URL on `line` covering column `col`.
///
/// Returns `Some((start, end))` as a half-open range `[start, end)`.
/// Strips trailing punctuation `.,;:!?)]}'"`, except a `)` that closes a `(` inside the URL.
pub fn url_at(line: &[char], col: usize) -> Option<(usize, usize)> {
    if !line.get(col).is_some_and(|&c| is_url_char(c)) {
        return None;
    }

    let mut i = 0usize;
    while i <= col {
        let Some(scheme_len) = match_scheme(line, i) else {
            i += 1;
            continue;
        };

        let body_start = i + scheme_len;
        let mut raw_end = body_start;
        let mut last_keep = body_start;
        let mut depth = 0usize;

        // Track the last non-strippable character in a single pass.
        while let Some(&ch) = line.get(raw_end) {
            if !is_url_char(ch) {
                break;
            }
            raw_end += 1;
            match ch {
                '(' => {
                    depth = depth.saturating_add(1);
                    last_keep = raw_end;
                }
                ')' => {
                    if depth > 0 {
                        depth -= 1;
                        last_keep = raw_end;
                    }
                }
                '.' | ',' | ';' | ':' | '!' | '?' | ']' | '}' | '\'' | '"' => {}
                _ => {
                    last_keep = raw_end;
                }
            }
        }

        if last_keep > body_start && i <= col && col < last_keep {
            return Some((i, last_keep));
        }
        i = raw_end;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: false,
    };
    const SHIFT: Mods = Mods {
        shift: true,
        alt: false,
        ctrl: false,
    };
    const ALT: Mods = Mods {
        shift: false,
        alt: true,
        ctrl: false,
    };
    const CTRL: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: true,
    };
    const ALL: Mods = Mods {
        shift: true,
        alt: true,
        ctrl: true,
    };

    #[test]
    fn key_arrows_home_end() {
        assert_eq!(key(0x26, NONE, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(key(0x28, NONE, false), Some(b"\x1b[B".to_vec()));
        assert_eq!(key(0x27, NONE, false), Some(b"\x1b[C".to_vec()));
        assert_eq!(key(0x25, NONE, false), Some(b"\x1b[D".to_vec()));
        assert_eq!(key(0x24, NONE, false), Some(b"\x1b[H".to_vec()));
        assert_eq!(key(0x23, NONE, false), Some(b"\x1b[F".to_vec()));

        assert_eq!(key(0x26, NONE, true), Some(b"\x1bOA".to_vec()));
        assert_eq!(key(0x28, NONE, true), Some(b"\x1bOB".to_vec()));
        assert_eq!(key(0x27, NONE, true), Some(b"\x1bOC".to_vec()));
        assert_eq!(key(0x25, NONE, true), Some(b"\x1bOD".to_vec()));
        assert_eq!(key(0x24, NONE, true), Some(b"\x1bOH".to_vec()));
        assert_eq!(key(0x23, NONE, true), Some(b"\x1bOF".to_vec()));

        // Modifiers always use CSI 1 ; m x even when app_cursor is true.
        assert_eq!(key(0x26, SHIFT, false), Some(b"\x1b[1;2A".to_vec()));
        assert_eq!(key(0x26, ALT, true), Some(b"\x1b[1;3A".to_vec()));
        assert_eq!(
            key(
                0x27,
                Mods {
                    shift: true,
                    alt: true,
                    ctrl: false,
                },
                false,
            ),
            Some(b"\x1b[1;4C".to_vec())
        );
        assert_eq!(key(0x25, CTRL, true), Some(b"\x1b[1;5D".to_vec()));
        assert_eq!(
            key(
                0x24,
                Mods {
                    shift: true,
                    alt: false,
                    ctrl: true,
                },
                true,
            ),
            Some(b"\x1b[1;6H".to_vec())
        );
        assert_eq!(
            key(
                0x23,
                Mods {
                    shift: false,
                    alt: true,
                    ctrl: true,
                },
                false,
            ),
            Some(b"\x1b[1;7F".to_vec())
        );
        assert_eq!(key(0x28, ALL, true), Some(b"\x1b[1;8B".to_vec()));
    }

    #[test]
    fn key_function_tilde_and_tab() {
        // F1–F4
        assert_eq!(key(0x70, NONE, false), Some(b"\x1bOP".to_vec()));
        assert_eq!(key(0x71, NONE, true), Some(b"\x1bOQ".to_vec()));
        assert_eq!(key(0x72, NONE, false), Some(b"\x1bOR".to_vec()));
        assert_eq!(key(0x73, NONE, false), Some(b"\x1bOS".to_vec()));
        assert_eq!(key(0x70, SHIFT, false), Some(b"\x1b[1;2P".to_vec()));
        assert_eq!(key(0x73, CTRL, true), Some(b"\x1b[1;5S".to_vec()));

        // Insert, Delete, PageUp, PageDown, F5–F12
        let tilde_cases: &[(u16, &str)] = &[
            (0x2D, "2"),
            (0x2E, "3"),
            (0x21, "5"),
            (0x22, "6"),
            (0x74, "15"),
            (0x75, "17"),
            (0x76, "18"),
            (0x77, "19"),
            (0x78, "20"),
            (0x79, "21"),
            (0x7A, "23"),
            (0x7B, "24"),
        ];
        for &(vk, code) in tilde_cases {
            assert_eq!(key(vk, NONE, false), Some(format!("\x1b[{code}~").into_bytes()));
            assert_eq!(key(vk, CTRL, true), Some(format!("\x1b[{code};5~").into_bytes()));
        }

        // Shift+Tab vs plain Tab and unmapped VKs
        assert_eq!(key(0x09, SHIFT, false), Some(b"\x1b[Z".to_vec()));
        assert_eq!(key(0x09, NONE, false), None);
        assert_eq!(key(0x09, CTRL, false), None);
        assert_eq!(key(0x41, NONE, false), None);
        assert_eq!(key(0x0D, NONE, false), None);
        assert_eq!(key(0xFFFF, ALL, true), None);
    }

    #[test]
    fn ch_encoding() {
        assert_eq!(ch('\u{8}', NONE), vec![0x7f]);
        assert_eq!(ch('\u{8}', ALT), vec![0x1b, 0x7f]);
        assert_eq!(ch('\u{8}', SHIFT), vec![0x7f]);

        assert_eq!(ch('\u{7f}', NONE), vec![0x08]);
        assert_eq!(ch('\u{7f}', ALT), vec![0x08]);

        assert_eq!(ch('\r', NONE), vec![b'\r']);
        assert_eq!(ch('\r', SHIFT), vec![0x1b, b'\r']);
        assert_eq!(ch('\r', ALT), vec![b'\r']);
        assert_eq!(
            ch(
                '\r',
                Mods {
                    shift: true,
                    alt: true,
                    ctrl: false,
                },
            ),
            vec![0x1b, b'\r']
        );

        assert_eq!(ch('\n', NONE), vec![b'\n']);
        assert_eq!(ch('\n', ALT), vec![b'\n']);

        assert_eq!(ch('a', NONE), b"a".to_vec());
        assert_eq!(ch('a', ALT), b"\x1ba".to_vec());
        assert_eq!(ch('\t', NONE), b"\t".to_vec());
        assert_eq!(ch('ş', NONE), "ş".as_bytes().to_vec());
        let mut alt_utf8 = vec![0x1b];
        alt_utf8.extend_from_slice("🦀".as_bytes());
        assert_eq!(ch('🦀', ALT), alt_utf8);
    }

    #[test]
    fn paste_normalization_and_bracketing() {
        assert_eq!(paste("a\r\nb\nc\rd", false), b"a\rb\rc\rd".to_vec());
        assert_eq!(paste("a\x1bb", false), b"a\x1bb".to_vec());
        assert_eq!(paste("", false), Vec::<u8>::new());

        assert_eq!(paste("", true), b"\x1b[200~\x1b[201~".to_vec());
        assert_eq!(
            paste("line1\r\nline2\n\x1b[201~injected", true),
            b"\x1b[200~line1\rline2\r[201~injected\x1b[201~".to_vec()
        );
        assert_eq!(paste("\n\r\r\n", false), b"\r\r\r".to_vec());
    }

    #[test]
    fn mouse_sgr_and_normal() {
        // SGR mode
        assert_eq!(
            mouse(0, MouseKind::Press, 0, 0, NONE, true),
            Some(b"\x1b[<0;1;1M".to_vec())
        );
        assert_eq!(
            mouse(0, MouseKind::Release, 0, 0, NONE, true),
            Some(b"\x1b[<0;1;1m".to_vec())
        );
        assert_eq!(
            mouse(2, MouseKind::Release, 9, 19, CTRL, true),
            Some(b"\x1b[<18;10;20m".to_vec())
        );
        assert_eq!(
            mouse(3, MouseKind::Move, 300, 400, SHIFT, true),
            Some(b"\x1b[<39;301;401M".to_vec())
        );
        assert_eq!(
            mouse(64, MouseKind::Press, 5, 6, ALT, true),
            Some(b"\x1b[<72;6;7M".to_vec())
        );
        assert_eq!(mouse(0, MouseKind::Press, usize::MAX, 0, NONE, true), None);

        // Non-SGR mode
        assert_eq!(
            mouse(0, MouseKind::Press, 0, 0, NONE, false),
            Some(vec![0x1b, b'[', b'M', 32, 33, 33])
        );
        assert_eq!(
            mouse(2, MouseKind::Release, 10, 20, CTRL, false),
            Some(vec![0x1b, b'[', b'M', 3 + 16 + 32, 43, 53])
        );
        assert_eq!(
            mouse(0, MouseKind::Move, 222, 222, ALL, false),
            Some(vec![0x1b, b'[', b'M', 4 + 8 + 16 + 32 + 32, 255, 255])
        );
        assert_eq!(mouse(0, MouseKind::Press, 223, 0, NONE, false), None);
        assert_eq!(mouse(0, MouseKind::Press, 0, 223, NONE, false), None);
        assert_eq!(mouse(255, MouseKind::Press, 0, 0, ALL, false), None);
    }

    #[test]
    fn url_detection_and_trimming() {
        assert!(is_url_char('a'));
        assert!(is_url_char('/'));
        assert!(is_url_char('?'));
        assert!(is_url_char('('));
        assert!(is_url_char(')'));
        assert!(!is_url_char(' '));
        assert!(!is_url_char('\t'));
        assert!(!is_url_char('<'));
        assert!(!is_url_char('>'));
        assert!(!is_url_char('"'));
        assert!(!is_url_char('`'));
        assert!(!is_url_char('│'));

        let slice_url = |s: &str, col: usize| -> Option<String> {
            let chars: Vec<char> = s.chars().collect();
            let (a, b) = url_at(&chars, col)?;
            Some(chars[a..b].iter().collect())
        };

        assert_eq!(
            slice_url("see https://example.com/a.", 6),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(slice_url("see https://example.com/a.", 25), None);
        assert_eq!(slice_url("see https://example.com/a.", 0), None);
        assert_eq!(slice_url("see https://example.com/a.", 999), None);
        assert_eq!(slice_url("", 0), None);

        // Balanced parentheses vs outer enclosing parentheses
        let wiki = "(see https://en.wikipedia.org/wiki/Rust_(programming_language)).";
        assert_eq!(
            slice_url(wiki, 10),
            Some("https://en.wikipedia.org/wiki/Rust_(programming_language)".to_string())
        );
        // Column on the outer ')' is not part of the URL
        assert_eq!(slice_url(wiki, 62), None);
        // Column on the inner ')' IS part of the URL
        assert_eq!(
            slice_url(wiki, 61),
            Some("https://en.wikipedia.org/wiki/Rust_(programming_language)".to_string())
        );

        // Various wrappers and trailing punctuation
        assert_eq!(
            slice_url("[link](http://example.com/x)!", 10),
            Some("http://example.com/x".to_string())
        );
        assert_eq!(
            slice_url(r#"{"url":"https://example.com/a","k":1}"#, 12),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            slice_url("'https://example.com/a';", 5),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            slice_url("<https://example.com/a>", 5),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            slice_url("http://[::1]:8080/path?q=1&b=2#top,", 15),
            Some("http://[::1]:8080/path?q=1&b=2#top".to_string())
        );

        // Multiple URLs on a single line
        let multi = "http://a.test and https://b.test!";
        assert_eq!(slice_url(multi, 0), Some("http://a.test".to_string()));
        assert_eq!(slice_url(multi, 14), None);
        assert_eq!(slice_url(multi, 20), Some("https://b.test".to_string()));

        // Reject bare schemes and non-http schemes
        assert_eq!(slice_url("http:// https://.", 2), None);
        assert_eq!(slice_url("http:// https://.", 10), None);
        assert_eq!(slice_url("ftp://example.com", 5), None);
        assert_eq!(slice_url("shttp://example.com", 5), None);
    }
}
