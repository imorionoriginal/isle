//! Where the sun (or the moon) stands between two horizons.

/// Minutes since midnight of "HH:MM".
pub fn minutes(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// How far the one in the sky has come, 0 to 1, and whether it is the sun.
pub fn place(now: u32, rise: u32, set: u32) -> (f32, bool) {
    const DAY: u32 = 1440;
    let (now, rise, set) = (now % DAY, rise % DAY, set % DAY);
    let day = (set + DAY - rise) % DAY;
    if day == 0 {
        return (now as f32 / DAY as f32, true);
    }
    let since = (now + DAY - rise) % DAY;
    if since < day {
        (since as f32 / day as f32, true)
    } else {
        ((since - day) as f32 / (DAY - day) as f32, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_time() {
        assert_eq!(minutes("07:30"), Some(450));
        assert_eq!(minutes(" 0:05 "), Some(5));
        for bad in ["", "7", "24:00", "12:60", "No sunrise", "-1:00"] {
            assert_eq!(minutes(bad), None, "{bad}");
        }
    }
    #[test]
    fn sun_by_day_and_moon_by_night() {
        let (rise, set) = (480, 1080);
        assert_eq!(place(480, rise, set), (0.0, true));
        assert_eq!(place(780, rise, set), (0.5, true));
        assert_eq!(place(1080, rise, set), (0.0, false));
        // The night runs over midnight.
        assert_eq!(place(60, rise, set), (0.5, false));
        assert!(place(479, rise, set).0 > 0.99);
    }
    #[test]
    fn never_leaves_the_sky() {
        for now in (0..3000).step_by(7) {
            for (rise, set) in [(480, 1080), (1080, 480), (0, 0), (300, 301)] {
                assert!((0.0..=1.0).contains(&place(now, rise, set).0));
            }
        }
    }
}
