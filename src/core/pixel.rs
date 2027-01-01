//! Pixel art sprites and palettes ported from the QML desktop shell.

use crate::core::weather::Sky;

/// Rows of palette letters where `'.'` is transparent.
pub type Art = Vec<String>;

/// Palette lookup (`0xRRGGBB`) for owl, coffee, and book sprites.
pub fn owl_color(c: char) -> Option<u32> {
    match c {
        'K' => Some(0x7a5cc0),
        'D' => Some(0x4d3a80),
        'Y' => Some(0xffe08a),
        'B' => Some(0x1b1428),
        'O' => Some(0xff9f43),
        'W' => Some(0xcbb5f7),
        'S' => Some(0x9678d8),
        'L' => Some(0xe6dafd),
        'M' => Some(0xcdb8ff),
        'C' => Some(0x784e3a),
        'G' => Some(0xe8f4ff),
        'P' => Some(0xfff4d6),
        'T' => Some(0xb9a98a),
        'R' => Some(0xe0566b),
        'N' => Some(0xa83248),
        _ => None,
    }
}

/// Palette lookup (`0xRRGGBB`) for weather sky sprites.
pub fn sky_color(c: char) -> Option<u32> {
    match c {
        'Y' => Some(0xf9c784),
        'L' => Some(0xffe6a8),
        'M' => Some(0xe8e4d4),
        's' => Some(0xaab4e6),
        'G' => Some(0x8f96a3),
        'W' => Some(0xd5d9e0),
        'D' => Some(0x89b4fa),
        'K' => Some(0xffffff),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Left,
    Center,
    Right,
}

fn to_art(rows: &[&str]) -> Art {
    rows.iter().map(|r| (*r).to_string()).collect()
}

/// Front-facing owl sprite (14x14).
pub fn owl(look: Look, closed: bool) -> Art {
    let blank = "KKKKKKKKKKKKKK";
    let eyes = match look {
        Look::Center => "KYYBBYYYYBBYYK",
        Look::Right => "KYYYBBYYYYBBYK",
        Look::Left => "KYBBYYYYBBYYYK",
    };
    to_art(&[
        "K............K",
        "KK..........KK",
        blank,
        if closed { blank } else { "KKYYYYKKYYYYKK" },
        if closed { blank } else { eyes },
        if closed { "KLKKLKKKKLKKLK" } else { eyes },
        if closed { "KKLLKKOOKKLLKK" } else { "KKYYYYOOYYYYKK" },
        "KKKKKKOOKKKKKK",
        "DKWWWWWWWWWWKD",
        "DDWSWWSWWSWWDD",
        "DDWWWSWWSWWWDD",
        "DDKWWWWWWWWKDD",
        ".DKKWWWWWWKKD.",
        "...OO....OO...",
    ])
}

/// Left flapping wing sprite (4x4).
pub fn owl_wing_left() -> Art {
    to_art(&["D...", "DD..", "KDD.", ".DDD"])
}

/// Right flapping wing sprite (4x4).
pub fn owl_wing_right() -> Art {
    to_art(&["...D", "..DD", ".DDK", "DDD."])
}

/// Coffee mug sprite (6x5).
pub fn coffee() -> Art {
    to_art(&[".CCCC.", "MMMMM.", "MMMM.M", "MMMMM.", "MMMM.."])
}

/// Side-facing reading owl sprite (20x14).
pub fn owl_reading(step: u32, blink: bool) -> Art {
    let eyes: [&str; 3] = if blink {
        ["GKKKKGGGGK", "GKKKKGKKKK", "GLLLLGKKKK"]
    } else if step % 3 == 2 {
        ["GYYYYGGGGK", "GYBBYGKKKK", "GYBBYGKKKK"]
    } else {
        ["GYYYYGGGGK", "GBBYYGKKKK", "GBBYYGKKKK"]
    };

    vec![
        "........K.....K.....".to_string(),
        "........KK...KK.....".to_string(),
        "........KKKKKKKK....".to_string(),
        ".......KGGGGKKKKK...".to_string(),
        format!(".......{}...", eyes[0]),
        format!(".....OO{}...", eyes[1]),
        format!("......O{}...", eyes[2]),
        ".......KGGGGKKKKK...".to_string(),
        "........WWKKKKKKKK..".to_string(),
        ".......WWWKDDDKKKK..".to_string(),
        ".......WWDDDDDKKKK..".to_string(),
        "......DDDDDDDKKKKK..".to_string(),
        ".......WWWWWKKKKKKD.".to_string(),
        ".....OOWWWWKKKKK.DDD".to_string(),
    ]
}

/// Open book sprite (7x6).
pub fn book(page_turn: bool) -> Art {
    if page_turn {
        to_art(&[
            "RR.P...",
            "RRPP...",
            "NRRPP..",
            ".NRRPPP",
            "..NRRPP",
            "...NRR.",
        ])
    } else {
        to_art(&[
            "RR...P.",
            "RRP.PP.",
            "NRRPPT.",
            ".NRRPPP",
            "..NRRPP",
            "...NRR.",
        ])
    }
}

/// Fixed dock icon owl sprite (14x14).
pub fn owl_dock() -> Art {
    to_art(&[
        "K............K",
        "KK..........KK",
        "KKKKKKKKKKKKKK",
        "KKYYYYKKYYYYKK",
        "KYYBBYYYYBBYYK",
        "KYYBBYYYYBBYYK",
        "KKYYYYOOYYYYKK",
        "KKKKKKOOKKKKKK",
        "DKWWWWWWWWWWKD",
        "DDWSWWSWWSWWDD",
        "DDWWWSWWSWWWDD",
        "DDKWWWWWWWWKDD",
        ".DKKWWWWWWKKD.",
        "...OO....OO...",
    ])
}

/// Sleepy large owl sprite (14x14).
pub fn owl_big(step: u32) -> Art {
    let closed = step % 11 == 0;
    to_art(&[
        "K............K",
        "KK..........KK",
        "KKKKKKKKKKKKKK",
        "KKKKKKKKKKKKKK",
        if closed { "KKKKKKKKKKKKKK" } else { "KKYBBYKKYBBYKK" },
        if closed { "KLKKLKKKKLKKLK" } else { "KYYBBYYYYBBYYK" },
        if closed { "KKLLKKOOKKLLKK" } else { "KKYYYYOOYYYYKK" },
        "KKKKKKOOKKKKKK",
        "DKWWWWWWWWWWKD",
        "DDWSWWSWWSWWDD",
        "DDWWWSWWSWWWDD",
        "DDKWWWWWWWWKDD",
        ".DKKWWWWWWKKD.",
        "...OO....OO...",
    ])
}

/// Waving wing for the large owl.
///
/// Step parity selects the wing frame.
pub fn owl_big_wing(step: u32) -> Art {
    if step % 2 == 1 {
        to_art(&["..DD", ".DDK", ".DD.", "DD..", "D..."])
    } else {
        to_art(&[".....", "..DDD", ".DDK.", "DDD..", "D...."])
    }
}

const CLOUD: &[&str] = &[
    "....GGG......",
    "...GWWWGG....",
    "..GWWWWWWGG..",
    ".GWWWWWWWWWG.",
    ".GWWWWWWWWWG.",
    "..GGGGGGGGG..",
];

const SUN: [&[&str]; 2] = [
    &[
        "......Y......",
        ".Y.........Y.",
        "....YYYYY....",
        "...YYLLLYY...",
        "...YLLLLLY...",
        "Y..YLLLLLY..Y",
        "...YLLLLLY...",
        "...YYLLLYY...",
        "....YYYYY....",
        ".Y.........Y.",
        "......Y......",
    ],
    &[
        ".............",
        "..Y...Y...Y..",
        "....YYYYY....",
        "...YYLLLYY...",
        "...YLLLLLY...",
        ".Y.YLLLLLY.Y.",
        "...YLLLLLY...",
        "...YYLLLYY...",
        "....YYYYY....",
        "..Y...Y...Y..",
        ".............",
    ],
];

const MOON: [&[&str]; 2] = [
    &[
        "....MMMM.....",
        "..MMMM.....s.",
        "..MMM........",
        ".MMM.........",
        ".MMM.....s...",
        ".MMM.........",
        ".MMMM.....M..",
        "..MMMMMMMMM..",
        "...MMMMMMM...",
        ".....MMM.....",
    ],
    &[
        "....MMMM.....",
        "..MMMM.......",
        "..MMM....s...",
        ".MMM.........",
        ".MMM.........",
        ".MMM......s..",
        ".MMMM.....M..",
        "..MMMMMMMMM..",
        "...MMMMMMM...",
        ".....MMM.....",
    ],
];

fn precipitation_rows(letter: char, step: u32) -> Art {
    let s = step % 4;
    let mut rows = Vec::with_capacity(5);
    for y in 0..5u32 {
        let mut row = String::with_capacity(13);
        for x in 0..13u32 {
            let active = matches!(x, 3 | 6 | 9)
                && (y + 4 - s + if x == 6 { 2 } else { 0 }) % 4 == 0;
            row.push(if active { letter } else { '.' });
        }
        rows.push(row);
    }
    rows
}

/// Weather sky sprite for a given [`Sky`] state and animation `step`.
pub fn sky_art(sky: Sky, step: u32) -> Art {
    let s = step % 4;
    match sky {
        Sky::Sun => to_art(SUN[(s % 2) as usize]),
        Sky::Moon => to_art(MOON[(s >> 1) as usize]),
        Sky::Cloud => to_art(CLOUD),
        Sky::Rain => {
            let mut art = to_art(CLOUD);
            art.extend(precipitation_rows('D', s));
            art
        }
        Sky::Snow => {
            let mut art = to_art(CLOUD);
            art.extend(precipitation_rows('K', s));
            art
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_uniform_width(art: &Art, expected_width: usize, expected_height: usize) {
        assert_eq!(art.len(), expected_height);
        for row in art {
            assert_eq!(row.chars().count(), expected_width, "row: {row}");
        }
    }

    fn assert_valid_palette(art: &Art, palette: fn(char) -> Option<u32>) {
        for row in art {
            for ch in row.chars() {
                if ch != '.' {
                    assert!(palette(ch).is_some(), "unknown palette char: {ch}");
                }
            }
        }
    }

    #[test]
    fn palettes_cover_expected_keys() {
        assert_eq!(owl_color('K'), Some(0x7a5cc0));
        assert_eq!(owl_color('N'), Some(0xa83248));
        assert_eq!(owl_color('.'), None);
        assert_eq!(sky_color('Y'), Some(0xf9c784));
        assert_eq!(sky_color('s'), Some(0xaab4e6));
        assert_eq!(sky_color('.'), None);
    }

    #[test]
    fn owl_sprites_have_equal_row_widths_and_valid_colors() {
        for look in [Look::Left, Look::Center, Look::Right] {
            for closed in [false, true] {
                let art = owl(look, closed);
                assert_uniform_width(&art, 14, 14);
                assert_valid_palette(&art, owl_color);
            }
        }

        let wl = owl_wing_left();
        let wr = owl_wing_right();
        assert_uniform_width(&wl, 4, 4);
        assert_uniform_width(&wr, 4, 4);
        assert_valid_palette(&wl, owl_color);
        assert_valid_palette(&wr, owl_color);

        let mug = coffee();
        assert_uniform_width(&mug, 6, 5);
        assert_valid_palette(&mug, owl_color);

        for step in 0..6 {
            for blink in [false, true] {
                let art = owl_reading(step, blink);
                assert_uniform_width(&art, 20, 14);
                assert_valid_palette(&art, owl_color);
            }
        }

        for turn in [false, true] {
            let art = book(turn);
            assert_uniform_width(&art, 7, 6);
            assert_valid_palette(&art, owl_color);
        }

        let dock = owl_dock();
        assert_uniform_width(&dock, 14, 14);
        assert_valid_palette(&dock, owl_color);
        assert_eq!(dock, owl(Look::Center, false));

        for step in [0, 1, 10, 11, 12] {
            let big = owl_big(step);
            assert_uniform_width(&big, 14, 14);
            assert_valid_palette(&big, owl_color);

            let wing = owl_big_wing(step);
            let expected_w = if step % 2 == 1 { 4 } else { 5 };
            assert_uniform_width(&wing, expected_w, 5);
            assert_valid_palette(&wing, owl_color);
        }
        assert_ne!(owl_big(0), owl_big(1));
        assert_eq!(owl_big(0), owl_big(11));
    }

    #[test]
    fn sky_sprites_have_equal_row_widths_and_valid_colors() {
        for step in 0..8 {
            let sun = sky_art(Sky::Sun, step);
            assert_uniform_width(&sun, 13, 11);
            assert_valid_palette(&sun, sky_color);

            let moon = sky_art(Sky::Moon, step);
            assert_uniform_width(&moon, 13, 10);
            assert_valid_palette(&moon, sky_color);

            let cloud = sky_art(Sky::Cloud, step);
            assert_uniform_width(&cloud, 13, 6);
            assert_valid_palette(&cloud, sky_color);

            let rain = sky_art(Sky::Rain, step);
            assert_uniform_width(&rain, 13, 11);
            assert_valid_palette(&rain, sky_color);

            let snow = sky_art(Sky::Snow, step);
            assert_uniform_width(&snow, 13, 11);
            assert_valid_palette(&snow, sky_color);
        }
        assert_ne!(sky_art(Sky::Sun, 0), sky_art(Sky::Sun, 1));
        assert_eq!(sky_art(Sky::Moon, 0), sky_art(Sky::Moon, 1));
        assert_ne!(sky_art(Sky::Moon, 0), sky_art(Sky::Moon, 2));
        assert_ne!(sky_art(Sky::Rain, 0), sky_art(Sky::Rain, 1));
        assert_ne!(sky_art(Sky::Snow, 0), sky_art(Sky::Snow, 1));
    }
}
