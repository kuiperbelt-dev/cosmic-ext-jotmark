//! Whether the person reads times of day on a 24-hour or a 12-hour clock.
//!
//! The COSMIC time applet's `military_time` decides; without it, the region of the locale does (CLDR).
//! A copy of `eds-calendar/src/clock.rs` from cosmic-ext-eds, so that this app builds alone.

use std::path::{Path, PathBuf};

/// Where cosmic-config keeps the time applet's choice, under the config folder.
const APPLET_KEY: &str = "cosmic/com.system76.CosmicAppletTime/v1/military_time";

/// Regions that write the time of day with AM and PM.
const TWELVE_HOUR: &[&str] = &[
    "AU", "BD", "CA", "CO", "EG", "IN", "MX", "MY", "NZ", "PH", "PK", "SA", "US",
];

/// True for a 24-hour clock. `config_home` is `$XDG_CONFIG_HOME`; `locale` is a name such as
/// `en_US.UTF-8`, used when the applet's file is missing or holds neither `true` nor `false`.
pub fn is_24h(config_home: &Path, locale: &str) -> bool {
    let chosen = std::fs::read_to_string(config_home.join(APPLET_KEY)).ok();
    match chosen.as_deref().map(str::trim) {
        Some("true") => true,
        Some("false") => false,
        _ => !region_of(locale).is_some_and(|r| TWELVE_HOUR.contains(&r.as_str())),
    }
}

/// Where cosmic-config keeps the time applet's first day of the week, 0 for Monday.
const WEEK_KEY: &str = "cosmic/com.system76.CosmicAppletTime/v1/first_day_of_week";

/// Regions whose week begins on Sunday.
const SUNDAY_FIRST: &[&str] = &[
    "BD", "BR", "CA", "CO", "IL", "IN", "JP", "KR", "MX", "PH", "PK", "SA", "US", "ZA",
];

/// The day a week begins with: the applet's choice, else the region of the locale.
pub fn week_start(config_home: &Path, locale: &str) -> jiff1::civil::Weekday {
    use jiff1::civil::Weekday;
    let chosen = std::fs::read_to_string(config_home.join(WEEK_KEY)).ok();
    let sunday = || region_of(locale).is_some_and(|r| SUNDAY_FIRST.contains(&r.as_str()));
    match chosen.and_then(|t| t.trim().parse::<i8>().ok()) {
        Some(n @ 0..=6) => Weekday::from_monday_zero_offset(n).unwrap_or(Weekday::Monday),
        _ if sunday() => Weekday::Sunday,
        _ => Weekday::Monday,
    }
}

/// [`week_start`] for this process. It reads a file, so keep the answer.
pub fn week_start_from_env() -> jiff1::civil::Weekday {
    week_start(&config_home(|k| std::env::var_os(k)), &locale_from_env())
}

/// [`is_24h`] for this process's config folder and locale. It reads a file, so keep the answer.
pub fn from_env() -> bool {
    is_24h(&config_home(|k| std::env::var_os(k)), &locale_from_env())
}

/// The folder that holds the time applet's choice. Inside Flatpak `$XDG_CONFIG_HOME` is the app's
/// private folder, so the desktop's own is `$HOST_XDG_CONFIG_HOME`, or `~/.config`.
fn config_home(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    let absolute = |k: &str| var(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let key = if var("FLATPAK_ID").is_some() {
        "HOST_XDG_CONFIG_HOME"
    } else {
        "XDG_CONFIG_HOME"
    };
    absolute(key)
        .or_else(|| absolute("HOME").map(|h| h.join(".config")))
        .unwrap_or_default()
}

/// The locale in force for times: the first non-empty of `LC_ALL`, `LC_TIME`, `LANG`.
pub fn locale_from_env() -> String {
    ["LC_ALL", "LC_TIME", "LANG"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// The region of a locale name, upper-cased; None for `C`, `POSIX` and names without one.
fn region_of(locale: &str) -> Option<String> {
    let name = locale.split(['.', '@']).next()?;
    let (_, region) = name.split_once('_')?;
    (region.len() == 2 && region.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| region.to_ascii_uppercase())
}
