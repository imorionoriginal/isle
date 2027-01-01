//! Weather parsing (wttr.in JSON) and sky classification.

use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub name: String,
    pub code: u32,
    pub max: i32,
    pub min: i32,
    pub rain: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weather {
    pub city: String,
    pub temp: i32,
    pub feels: i32,
    pub humidity: u32,
    pub wind_kmph: u32,
    pub precip_mm: f32,
    pub code: u32,
    pub sunrise: String,
    pub sunset: String,
    pub days: Vec<Day>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
}

const SNOW_CODES: &[u32] = &[
    179, 182, 227, 230, 317, 320, 323, 326, 329, 332, 335, 338, 350, 362, 365, 368, 371, 374, 377,
    392, 395,
];

const CLOUD_CODES: &[u32] = &[119, 122, 143, 248, 260];
const FOG_CODES: &[u32] = &[143, 248, 260];
const THUNDER_CODES: &[u32] = &[200, 386, 389];

/// Classify a WWO weather code into a pixel-art sky state.
pub fn sky(code: u32, night: bool) -> Sky {
    if code == 113 || code == 116 {
        if night {
            Sky::Moon
        } else {
            Sky::Sun
        }
    } else if CLOUD_CODES.contains(&code) {
        Sky::Cloud
    } else if SNOW_CODES.contains(&code) {
        Sky::Snow
    } else {
        Sky::Rain
    }
}

/// Short English description for a WWO weather code.
pub fn describe(code: u32) -> &'static str {
    if code == 113 {
        "Clear"
    } else if code == 116 {
        "Partly cloudy"
    } else if CLOUD_CODES.contains(&code) {
        if FOG_CODES.contains(&code) {
            "Foggy"
        } else {
            "Cloudy"
        }
    } else if SNOW_CODES.contains(&code) {
        "Snowy"
    } else if THUNDER_CODES.contains(&code) {
        "Thunderstorm"
    } else {
        "Rainy"
    }
}

fn parse_i32_field(v: &Value, key: &str) -> Option<i32> {
    let field = v.get(key)?;
    if let Some(s) = field.as_str() {
        let s = s.trim();
        if let Ok(n) = s.parse::<i32>() {
            return Some(n);
        }
        let f = s.parse::<f64>().ok()?;
        if f.is_finite() {
            return Some(f.round() as i32);
        }
        None
    } else if let Some(n) = field.as_i64() {
        i32::try_from(n).ok()
    } else if let Some(f) = field.as_f64() {
        if f.is_finite() {
            Some(f.round() as i32)
        } else {
            None
        }
    } else {
        None
    }
}

fn parse_u32_field(v: &Value, key: &str) -> Option<u32> {
    let field = v.get(key)?;
    if let Some(s) = field.as_str() {
        let s = s.trim();
        if let Ok(n) = s.parse::<u32>() {
            return Some(n);
        }
        let f = s.parse::<f64>().ok()?;
        if f.is_finite() && f >= 0.0 {
            return Some(f.round() as u32);
        }
        None
    } else if let Some(n) = field.as_u64() {
        u32::try_from(n).ok()
    } else if let Some(f) = field.as_f64() {
        if f.is_finite() && f >= 0.0 {
            Some(f.round() as u32)
        } else {
            None
        }
    } else {
        None
    }
}

fn parse_f32_field(v: &Value, key: &str) -> Option<f32> {
    let field = v.get(key)?;
    if let Some(s) = field.as_str() {
        let f = s.trim().parse::<f32>().ok()?;
        f.is_finite().then_some(f)
    } else if let Some(f) = field.as_f64() {
        let f = f as f32;
        f.is_finite().then_some(f)
    } else {
        None
    }
}

/// Convert a 12-hour or 24-hour clock string (e.g. `"06:42 AM"`, `"07:15 PM"`, `"19:15"`)
/// into 24-hour `"HH:MM"`.
fn to_24h(s: &str) -> String {
    let s = s.trim();
    let Some(colon) = s.find(':') else {
        return String::new();
    };
    let hour_str = s[..colon].trim();
    let rest = s[colon + 1..].trim();

    let min_end = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if min_end == 0 {
        return String::new();
    }
    let min_str = &rest[..min_end];
    let suffix = rest[min_end..].trim().to_ascii_uppercase();

    let Ok(hour) = hour_str.parse::<u32>() else {
        return String::new();
    };
    let Ok(min) = min_str.parse::<u32>() else {
        return String::new();
    };
    if min >= 60 {
        return String::new();
    }

    let hour24 = match suffix.as_str() {
        "AM" => {
            if hour == 0 || hour > 12 {
                return String::new();
            }
            hour % 12
        }
        "PM" => {
            if hour == 0 || hour > 12 {
                return String::new();
            }
            (hour % 12) + 12
        }
        "" => {
            if hour >= 24 {
                return String::new();
            }
            hour
        }
        _ => return String::new(),
    };

    format!("{hour24:02}:{min:02}")
}

/// Compute English weekday name from `"YYYY-MM-DD"` using Sakamoto's algorithm.
fn weekday_from_date(date: &str) -> Option<&'static str> {
    let mut parts = date.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year.checked_sub(1)? } else { year };
    let dow = (y
        .wrapping_add(y.div_euclid(4))
        .wrapping_sub(y.div_euclid(100))
        .wrapping_add(y.div_euclid(400))
        .wrapping_add(OFFSETS[(month - 1) as usize])
        .wrapping_add(day as i32))
    .rem_euclid(7);

    Some(match dow {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    })
}

/// Parse a `https://wttr.in/<city>?format=j1` JSON payload into [`Weather`].
pub fn parse(json: &str) -> Option<Weather> {
    let root: Value = serde_json::from_str(json).ok()?;
    let current = root.get("current_condition")?.as_array()?.first()?;

    let temp = parse_i32_field(current, "temp_C")?;
    let feels = parse_i32_field(current, "FeelsLikeC").unwrap_or(temp);
    let humidity = parse_u32_field(current, "humidity").unwrap_or(0);
    let wind_kmph = parse_u32_field(current, "windspeedKmph").unwrap_or(0);
    let precip_mm = parse_f32_field(current, "precipMM").unwrap_or(0.0);
    let code = parse_u32_field(current, "weatherCode").unwrap_or(113);

    let city = root
        .get("nearest_area")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|a| a.get("areaName"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|v| v.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let weather_arr = root
        .get("weather")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let astro = weather_arr
        .first()
        .and_then(|d| d.get("astronomy"))
        .and_then(Value::as_array)
        .and_then(|a| a.first());

    let sunrise = astro
        .and_then(|a| a.get("sunrise"))
        .and_then(Value::as_str)
        .map(to_24h)
        .unwrap_or_default();

    let sunset = astro
        .and_then(|a| a.get("sunset"))
        .and_then(Value::as_str)
        .map(to_24h)
        .unwrap_or_default();

    let mut days = Vec::with_capacity(3);
    for (idx, day_val) in weather_arr.iter().take(3).enumerate() {
        let name = match idx {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            _ => day_val
                .get("date")
                .and_then(Value::as_str)
                .and_then(weekday_from_date)
                .unwrap_or("")
                .to_string(),
        };

        let hourly = day_val
            .get("hourly")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let day_code = hourly
            .get(4)
            .or_else(|| hourly.last())
            .and_then(|h| parse_u32_field(h, "weatherCode"))
            .unwrap_or(113);

        let rain = hourly
            .iter()
            .filter_map(|h| parse_u32_field(h, "chanceofrain"))
            .max()
            .unwrap_or(0);

        let max = parse_i32_field(day_val, "maxtempC").unwrap_or(0);
        let min = parse_i32_field(day_val, "mintempC").unwrap_or(0);

        days.push(Day {
            name,
            code: day_code,
            max,
            min,
            rain,
        });
    }

    Some(Weather {
        city,
        temp,
        feels,
        humidity,
        wind_kmph,
        precip_mm,
        code,
        sunrise,
        sunset,
        days,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JSON: &str = r#"{
        "current_condition": [{
            "FeelsLikeC": "17",
            "humidity": "62",
            "precipMM": "0.4",
            "temp_C": "19",
            "weatherCode": "116",
            "windspeedKmph": "14"
        }],
        "nearest_area": [{
            "areaName": [{ "value": "Istanbul" }]
        }],
        "weather": [
            {
                "date": "2026-12-30",
                "maxtempC": "21",
                "mintempC": "12",
                "astronomy": [{ "sunrise": "08:28 AM", "sunset": "05:44 PM" }],
                "hourly": [
                    { "weatherCode": "113", "chanceofrain": "5" },
                    { "weatherCode": "113", "chanceofrain": "10" },
                    { "weatherCode": "116", "chanceofrain": "15" },
                    { "weatherCode": "116", "chanceofrain": "20" },
                    { "weatherCode": "119", "chanceofrain": "35" },
                    { "weatherCode": "116", "chanceofrain": "10" }
                ]
            },
            {
                "date": "2026-12-31",
                "maxtempC": "18",
                "mintempC": "9",
                "astronomy": [{ "sunrise": "08:28 AM", "sunset": "05:45 PM" }],
                "hourly": [
                    { "weatherCode": "176", "chanceofrain": "40" },
                    { "weatherCode": "176", "chanceofrain": "50" },
                    { "weatherCode": "296", "chanceofrain": "80" },
                    { "weatherCode": "296", "chanceofrain": "70" },
                    { "weatherCode": "296", "chanceofrain": "65" }
                ]
            },
            {
                "date": "2027-01-01",
                "maxtempC": "15",
                "mintempC": "7",
                "astronomy": [{ "sunrise": "08:28 AM", "sunset": "05:46 PM" }],
                "hourly": [
                    { "weatherCode": "113", "chanceofrain": "0" },
                    { "weatherCode": "113", "chanceofrain": "0" },
                    { "weatherCode": "113", "chanceofrain": "0" },
                    { "weatherCode": "113", "chanceofrain": "0" },
                    { "weatherCode": "332", "chanceofrain": "25" }
                ]
            },
            {
                "date": "2027-01-02",
                "maxtempC": "14",
                "mintempC": "6",
                "hourly": []
            }
        ]
    }"#;

    #[test]
    fn parse_valid_wttr_json() {
        let w = parse(SAMPLE_JSON).expect("valid weather");
        assert_eq!(w.city, "Istanbul");
        assert_eq!(w.temp, 19);
        assert_eq!(w.feels, 17);
        assert_eq!(w.humidity, 62);
        assert_eq!(w.wind_kmph, 14);
        assert!((w.precip_mm - 0.4).abs() < 1e-6);
        assert_eq!(w.code, 116);
        assert_eq!(w.sunrise, "08:28");
        assert_eq!(w.sunset, "17:44");
        assert_eq!(w.days.len(), 3);
        assert_eq!(
            w.days[0],
            Day {
                name: "Today".into(),
                code: 119,
                max: 21,
                min: 12,
                rain: 35,
            }
        );
        assert_eq!(
            w.days[1],
            Day {
                name: "Tomorrow".into(),
                code: 296,
                max: 18,
                min: 9,
                rain: 80,
            }
        );
        // 2027-01-01 is Friday
        assert_eq!(
            w.days[2],
            Day {
                name: "Friday".into(),
                code: 332,
                max: 15,
                min: 7,
                rain: 25,
            }
        );
    }

    #[test]
    fn parse_bad_inputs_never_panic() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("not json"), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(r#"{"current_condition":[]}"#), None);
        assert_eq!(parse(r#"{"current_condition":[{}]}"#), None);
    }

    #[test]
    fn time_24h_conversion() {
        assert_eq!(to_24h("12:00 AM"), "00:00");
        assert_eq!(to_24h("12:30 PM"), "12:30");
        assert_eq!(to_24h("06:05 AM"), "06:05");
        assert_eq!(to_24h("07:15 PM"), "19:15");
        assert_eq!(to_24h("21:40"), "21:40");
        assert_eq!(to_24h("invalid"), "");
    }

    #[test]
    fn weekday_calculations() {
        assert_eq!(weekday_from_date("2024-01-01"), Some("Monday"));
        assert_eq!(weekday_from_date("2024-02-29"), Some("Thursday"));
        assert_eq!(weekday_from_date("2026-12-30"), Some("Wednesday"));
        assert_eq!(weekday_from_date("2027-01-01"), Some("Friday"));
        assert_eq!(weekday_from_date("bad-date"), None);
    }

    #[test]
    fn sky_and_describe_rules() {
        assert_eq!(sky(113, false), Sky::Sun);
        assert_eq!(sky(113, true), Sky::Moon);
        assert_eq!(sky(116, false), Sky::Sun);
        assert_eq!(sky(116, true), Sky::Moon);
        assert_eq!(sky(119, false), Sky::Cloud);
        assert_eq!(sky(248, true), Sky::Cloud);
        assert_eq!(sky(332, false), Sky::Snow);
        assert_eq!(sky(395, true), Sky::Snow);
        assert_eq!(sky(296, false), Sky::Rain);
        assert_eq!(sky(200, true), Sky::Rain);

        assert_eq!(describe(113), "Clear");
        assert_eq!(describe(116), "Partly cloudy");
        assert_eq!(describe(119), "Cloudy");
        assert_eq!(describe(122), "Cloudy");
        assert_eq!(describe(143), "Foggy");
        assert_eq!(describe(248), "Foggy");
        assert_eq!(describe(260), "Foggy");
        assert_eq!(describe(332), "Snowy");
        assert_eq!(describe(200), "Thunderstorm");
        assert_eq!(describe(386), "Thunderstorm");
        assert_eq!(describe(389), "Thunderstorm");
        assert_eq!(describe(296), "Rainy");
    }
}
