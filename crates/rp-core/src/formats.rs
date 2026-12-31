//! How the app writes files' sizes and times: the choices of Settings › General (Date format, Size format,
//! after rustyfiles') and what follows from them. The words and the system's own format are the app's part.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DateFormat {
    /// Recent times by their age ("5 min ago"), older ones as the system writes them.
    #[default]
    Application,
    System,
    /// "2026-11-05 13:45"
    Universal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SizeFormat {
    /// 1 KB = 1024 bytes, as Windows writes them.
    Binary,
    /// 1 KiB = 1024 bytes.
    #[default]
    Iec,
    /// 1 KB = 1000 bytes.
    Decimal,
}

/// How long ago a recent time was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    JustNow,
    Minutes(i64),
    Hours(i64),
}

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;

impl Age {
    /// Both times in ms since 1970. `None` from a day on, and for a time still to come (the clock was set back).
    pub fn of(at: i64, now: i64) -> Option<Self> {
        match now - at {
            ..0 => None,
            0..MINUTE => Some(Age::JustNow),
            age @ MINUTE..HOUR => Some(Age::Minutes(age / MINUTE)),
            age if age < 24 * HOUR => Some(Age::Hours(age / HOUR)),
            _ => None,
        }
    }

    /// When the age of `at` is written differently next, as long as it has one.
    pub fn changes(at: i64, now: i64) -> Option<i64> {
        let step = if matches!(Self::of(at, now)?, Age::Hours(_)) { HOUR } else { MINUTE };
        Some(at + ((now - at) / step + 1) * step)
    }
}

/// A size in three digits, as rustyfiles writes it: "28.1 KiB", "1.06 KiB", "257 KiB".
pub fn size_text(bytes: u64, format: SizeFormat) -> String {
    let (step, units) = match format {
        SizeFormat::Binary => (1024., ["KB", "MB", "GB", "TB"]),
        SizeFormat::Iec => (1024., ["KiB", "MiB", "GiB", "TiB"]),
        SizeFormat::Decimal => (1000., ["KB", "MB", "GB", "TB"]),
    };
    let mut value = bytes as f64;
    if value < step {
        return format!("{bytes} B");
    }
    value /= step;
    let mut unit = 0;
    // (what would be rounded up to a whole next unit is one of that unit)
    while value >= step - 0.5 && unit + 1 < units.len() {
        value /= step;
        unit += 1;
    }
    let digits = if value < 9.995 {
        2
    } else if value < 99.95 {
        1
    } else {
        0
    };
    format!("{value:.digits$} {}", units[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_have_three_digits() {
        for (bytes, binary, iec, decimal) in [
            (0, "0 B", "0 B", "0 B"),
            (999, "999 B", "999 B", "999 B"),
            (1000, "1000 B", "1000 B", "1.00 KB"),
            (1023, "1023 B", "1023 B", "1.02 KB"),
            (1024, "1.00 KB", "1.00 KiB", "1.02 KB"),
            (28_774, "28.1 KB", "28.1 KiB", "28.8 KB"),
            (263_168, "257 KB", "257 KiB", "263 KB"),
            (999_600, "976 KB", "976 KiB", "1.00 MB"),
            (1024 * 1024 - 1, "1.00 MB", "1.00 MiB", "1.05 MB"),
            (1_224_065_679, "1.14 GB", "1.14 GiB", "1.22 GB"),
        ] {
            let texts = [SizeFormat::Binary, SizeFormat::Iec, SizeFormat::Decimal].map(|f| size_text(bytes, f));
            assert_eq!(texts, [binary, iec, decimal], "{bytes}");
        }
    }

    #[test]
    fn recent_times_have_an_age_for_a_day() {
        let now = 1_800_000_000_000;
        for (age, is, changes_in) in [
            (0, Some(Age::JustNow), Some(MINUTE)),
            (MINUTE - 1, Some(Age::JustNow), Some(1)),
            (MINUTE, Some(Age::Minutes(1)), Some(MINUTE)),
            (5 * MINUTE + 20_000, Some(Age::Minutes(5)), Some(40_000)),
            (HOUR - 1, Some(Age::Minutes(59)), Some(1)),
            (HOUR, Some(Age::Hours(1)), Some(HOUR)),
            (24 * HOUR - 1, Some(Age::Hours(23)), Some(1)),
            (24 * HOUR, None, None),
            (-1, None, None),
        ] {
            assert_eq!(Age::of(now - age, now), is, "{age}");
            assert_eq!(Age::changes(now - age, now).map(|at| at - now), changes_in, "{age}");
        }
    }
}
