//! Files' sizes and times as Settings › General has them written (`rp_core::formats`): the one place to ask for
//! either, wherever the app shows them.

use rp_core::formats::{Age, DateFormat};
use rp_core::settings::Settings;

use crate::t;

pub fn size(bytes: u64, s: &Settings) -> String {
    rp_core::formats::size_text(bytes, s.size_format)
}

/// A time (ms since 1970) in the user's time zone. With Date format "Application" a recent one is written by
/// its age, so what shows it must be drawn again when that changes (`changes`).
pub fn time(at: i64, now: i64, s: &Settings) -> Option<String> {
    use chrono::{Datelike as _, Timelike as _};
    if s.date_format == DateFormat::Application
        && let Some(age) = Age::of(at, now)
    {
        return Some(match age {
            Age::JustNow => t!("Just now").to_string(),
            Age::Minutes(n) => crate::i18n::tf("{n} min ago", &[("n", &n.to_string())]),
            Age::Hours(n) => crate::i18n::tf("{n} h ago", &[("n", &n.to_string())]),
        });
    }
    let at = chrono::DateTime::from_timestamp_millis(at)?.with_timezone(&chrono::Local);
    let own = (s.date_format != DateFormat::Universal)
        .then(|| {
            let date = (at.year() as u16, at.month() as u16, at.day() as u16);
            rp_win::system::short_date_time(date, (at.hour() as u16, at.minute() as u16))
        })
        .flatten();
    Some(own.unwrap_or_else(|| at.format("%Y-%m-%d %H:%M").to_string()))
}

/// When the text of `time` is another one (ms since 1970), if it changes by itself.
pub fn changes(at: i64, now: i64, s: &Settings) -> Option<i64> {
    (s.date_format == DateFormat::Application).then(|| Age::changes(at, now)).flatten()
}
