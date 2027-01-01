//! Shared locale helpers for host adapters.

// Only the Unix timezone lookup walks paths.
#[cfg(unix)]
use std::path::Path;

/// BCP 47 locale identifier used by the Phase 2 host adapter layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleId {
    pub bcp47: String,
}

/// Date formatting width requested by the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateStyle {
    Short,
    Medium,
    Long,
    Full,
}

/// Number formatting style requested by the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberStyle {
    Decimal,
    Percent,
    Currency,
}

/// Locale behavior shared by early local Phase 2 host adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLocale {
    locale: LocaleId,
    timezone: String,
}

impl HostLocale {
    pub fn from_env() -> Self {
        Self::from_env_with_overrides(None, None)
    }

    pub fn from_env_with_overrides(
        locale_override: Option<&str>,
        timezone_override: Option<&str>,
    ) -> Self {
        Self::from_env_pairs_with_overrides(std::env::vars(), locale_override, timezone_override)
    }

    /// This computer's locale: what the person set in the environment, else
    /// what `system` says -- the operating system's own answer, which each
    /// adapter knows how to ask for (K-1589).
    ///
    /// An app opened by a double-click has no `LANG` on a Mac or on Windows,
    /// so the environment alone told every such app the person reads
    /// American English. `LANG` overrides the system where that is the
    /// convention; on Windows it is not, and a Git Bash that exports one
    /// does not speak for the person.
    pub fn from_host(
        locale_override: Option<&str>,
        timezone_override: Option<&str>,
        system: impl FnOnce() -> Option<String>,
    ) -> Self {
        Self::from_pairs_and_system(
            std::env::vars(),
            locale_override,
            timezone_override,
            system,
            cfg!(windows),
        )
    }

    pub fn from_env_pairs(
        pairs: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
    ) -> Self {
        Self::from_env_pairs_with_overrides(pairs, None, None)
    }

    pub fn from_env_pairs_with_overrides(
        pairs: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
        locale_override: Option<&str>,
        timezone_override: Option<&str>,
    ) -> Self {
        Self::from_pairs_and_system(pairs, locale_override, timezone_override, || None, false)
    }

    fn from_pairs_and_system(
        pairs: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
        locale_override: Option<&str>,
        timezone_override: Option<&str>,
        system: impl FnOnce() -> Option<String>,
        system_first: bool,
    ) -> Self {
        let mut lc_all = None;
        let mut lang = None;
        let mut lc_time = None;
        let mut lc_numeric = None;
        let mut lc_monetary = None;
        let mut lc_ctype = None;
        let mut lc_collate = None;
        let mut lc_messages = None;
        let mut language = None;
        let mut apple_locale = None;
        let mut timezone = None;

        for (key, value) in pairs {
            match key.as_ref() {
                "LC_ALL" => lc_all = Some(value.as_ref().to_string()),
                "LANG" => lang = Some(value.as_ref().to_string()),
                "LC_TIME" => lc_time = Some(value.as_ref().to_string()),
                "LC_NUMERIC" => lc_numeric = Some(value.as_ref().to_string()),
                "LC_MONETARY" => lc_monetary = Some(value.as_ref().to_string()),
                "LC_CTYPE" => lc_ctype = Some(value.as_ref().to_string()),
                "LC_COLLATE" => lc_collate = Some(value.as_ref().to_string()),
                "LC_MESSAGES" => lc_messages = Some(value.as_ref().to_string()),
                "LANGUAGE" => language = Some(value.as_ref().to_string()),
                "AppleLocale" => apple_locale = Some(value.as_ref().to_string()),
                "TZ" => timezone = Some(value.as_ref().to_string()),
                _ => {}
            }
        }

        let language_first = language
            .as_deref()
            .and_then(|value| value.split(':').find(|part| !part.trim().is_empty()));
        // A variable that names no language is not an answer: a Mac's
        // Terminal sets LC_CTYPE=UTF-8 alone for a person whose language and
        // region have no POSIX name, and apps were told the language "utf-8".
        // `C` is an answer only from the two that set everything.
        let from_env = || {
            [(&lc_all, true), (&lang, true)]
                .into_iter()
                .chain(
                    [
                        &lc_time,
                        &lc_numeric,
                        &lc_monetary,
                        &lc_ctype,
                        &lc_collate,
                        &lc_messages,
                    ]
                    .map(|value| (value, false)),
                )
                .filter_map(|(value, sets_all)| value.as_deref().map(|v| (v, sets_all)))
                .chain(language_first.map(|value| (value, false)))
                .chain(apple_locale.as_deref().map(|value| (value, false)))
                .find(|(value, sets_all)| {
                    names_a_language(value) || (*sets_all && is_posix_locale(value))
                })
                .map(|(value, _)| value.to_string())
        };
        let from_system = || system().filter(|value| names_a_language(value));
        let locale_raw = match locale_override {
            Some(value) => Some(value.to_string()),
            None if system_first => from_system().or_else(from_env),
            None => from_env().or_else(from_system),
        };
        let timezone_raw = timezone_override
            .map(str::to_string)
            .or(timezone)
            .or_else(system_timezone_fallback);

        Self {
            locale: LocaleId {
                bcp47: normalize_locale_tag(locale_raw.as_deref()),
            },
            timezone: normalize_timezone(timezone_raw.as_deref()),
        }
    }

    pub fn current(&self) -> LocaleId {
        self.locale.clone()
    }

    pub fn timezone(&self) -> String {
        self.timezone.clone()
    }

    /// Minutes east of UTC in this host's timezone at `millis` (IC-991).
    pub fn utc_offset_minutes(&self, millis: u64) -> i32 {
        utc_offset_minutes(millis, &self.timezone)
    }

    pub fn format_date(millis: u64, timezone: &str, style: DateStyle, locale: &LocaleId) -> String {
        let timezone = normalize_timezone(Some(timezone));
        // The same offset `utc-offset` answers, so a date an app formats and
        // the local day it computes never disagree. Before IC-991 only fixed
        // `UTC+hh:mm` zones shifted, and "Europe/Zurich" formatted as UTC.
        let shifted_millis =
            i128::from(millis) + i128::from(utc_offset_minutes(millis, &timezone)) * 60 * 1_000;
        let parts = utc_parts_from_unix_millis(shifted_millis);
        let locale = normalize_locale_tag(Some(&locale.bcp47));

        match style {
            DateStyle::Short => format!("{:04}-{:02}-{:02}", parts.year, parts.month, parts.day),
            DateStyle::Medium => format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                parts.year, parts.month, parts.day, parts.hour, parts.minute
            ),
            DateStyle::Long => format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
                parts.year,
                parts.month,
                parts.day,
                parts.hour,
                parts.minute,
                parts.second,
                timezone
            ),
            DateStyle::Full => format!(
                "{}, {:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {} ({})",
                parts.weekday_name(),
                parts.year,
                parts.month,
                parts.day,
                parts.hour,
                parts.minute,
                parts.second,
                parts.millis,
                timezone,
                locale
            ),
        }
    }

    pub fn format_number(value: f64, style: NumberStyle, locale: &LocaleId) -> String {
        match style {
            NumberStyle::Decimal => decimal_text(value),
            NumberStyle::Percent => format!("{}%", decimal_text(value * 100.0)),
            NumberStyle::Currency => {
                format!("{}{}", currency_symbol(&locale.bcp47), decimal_text(value))
            }
        }
    }
}

fn system_timezone_fallback() -> Option<String> {
    #[cfg(unix)]
    {
        infer_unix_timezone_from_localtime().or_else(system_zone_from_tzdb)
    }

    // Windows has no TZ and no /etc/localtime: before IC-991 every Windows
    // person was in "UTC". The system zone, mapped to its IANA name.
    #[cfg(not(unix))]
    {
        system_zone_from_tzdb()
    }
}

#[cfg(feature = "tzdb")]
fn system_zone_from_tzdb() -> Option<String> {
    let zone = jiff::tz::TimeZone::try_system().ok()?;
    let name = zone.iana_name()?;
    // jiff names a zone it could not identify "Etc/Unknown"; that is not
    // the person's zone, so fall through to UTC as before.
    if name.is_empty() || name == "Etc/Unknown" {
        return None;
    }
    let normalized = normalize_timezone(Some(name));
    (normalized != "UTC" || name.eq_ignore_ascii_case("UTC")).then_some(normalized)
}

#[cfg(not(feature = "tzdb"))]
fn system_zone_from_tzdb() -> Option<String> {
    None
}

/// Minutes east of UTC in `timezone` at the instant `millis` (Unix epoch
/// milliseconds), daylight saving included (IC-991): 60 for Europe/Zurich in
/// January and 120 in July, -300 / -240 for America/New_York, 330 for
/// Asia/Kolkata. A fixed `UTC+hh:mm` zone is its own offset. A name no
/// database knows answers 0 -- the same UTC the rest of the host falls back to.
pub fn utc_offset_minutes(millis: u64, timezone: &str) -> i32 {
    let timezone = normalize_timezone(Some(timezone));
    if let Some(fixed) = timezone_offset_minutes(&timezone) {
        return fixed;
    }
    named_zone_offset_minutes(millis, &timezone).unwrap_or(0)
}

#[cfg(feature = "tzdb")]
fn named_zone_offset_minutes(millis: u64, zone: &str) -> Option<i32> {
    let at = jiff::Timestamp::from_millisecond(i64::try_from(millis).ok()?).ok()?;
    // The system's zoneinfo first (kept current by the OS), the bundled
    // database when the system has none or lacks this zone.
    let tz = jiff::tz::db()
        .get(zone)
        .or_else(|_| jiff::tz::TimeZoneDatabase::bundled().get(zone))
        .ok()?;
    Some(tz.to_offset(at).seconds().div_euclid(60))
}

#[cfg(not(feature = "tzdb"))]
fn named_zone_offset_minutes(_millis: u64, _zone: &str) -> Option<i32> {
    None
}

#[cfg(unix)]
fn infer_unix_timezone_from_localtime() -> Option<String> {
    if let Ok(target) = std::fs::read_link("/etc/localtime") {
        if let Some(timezone) = timezone_from_localtime_link_target(&target) {
            return Some(timezone);
        }
    }

    timezone_from_candidate_files(&[
        "/etc/timezone",
        "/etc/TIMEZONE",
        "/var/db/timezone/timezone",
    ])
}

#[cfg(unix)]
fn timezone_from_candidate_files(paths: &[&str]) -> Option<String> {
    timezone_from_candidate_files_with_reader(paths, |path| std::fs::read_to_string(path).ok())
}

#[cfg(unix)]
fn timezone_from_candidate_files_with_reader(
    paths: &[&str],
    mut read: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    for path in paths {
        let Some(contents) = read(path) else {
            continue;
        };
        if let Some(timezone) = timezone_from_etc_timezone_contents(&contents) {
            return Some(timezone);
        }
    }

    None
}

#[cfg(unix)]
fn timezone_from_localtime_link_target(target: &Path) -> Option<String> {
    let portable = target.to_string_lossy().replace('\\', "/");
    let marker = "/zoneinfo/";
    let (_, suffix) = portable.split_once(marker)?;
    normalize_timezone_candidate(suffix.trim_matches('/'))
}

#[cfg(unix)]
fn timezone_from_etc_timezone_contents(contents: &str) -> Option<String> {
    for raw_line in contents.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(timezone) = normalize_timezone_candidate(line) {
            return Some(timezone);
        }
    }

    None
}

#[cfg(unix)]
fn normalize_timezone_candidate(candidate: &str) -> Option<String> {
    let candidate = candidate.trim_matches('/').trim();
    if candidate.is_empty() {
        return None;
    }

    let normalized = normalize_timezone(Some(candidate));
    if normalized == "UTC" && !candidate.eq_ignore_ascii_case("UTC") {
        return None;
    }

    Some(normalized)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UtcParts {
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    millis: u16,
    weekday_index: u8,
}

impl UtcParts {
    fn weekday_name(self) -> &'static str {
        const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        WEEKDAYS[self.weekday_index as usize]
    }
}

fn utc_parts_from_unix_millis(unix_millis: i128) -> UtcParts {
    const SECS_PER_DAY: i128 = 86_400;
    const SECS_PER_HOUR: i128 = 3_600;
    const SECS_PER_MINUTE: i128 = 60;

    let total_seconds = unix_millis.div_euclid(1_000);
    let millis = unix_millis.rem_euclid(1_000) as u16;
    let days = total_seconds.div_euclid(SECS_PER_DAY) as i64;
    let day_seconds = total_seconds.rem_euclid(SECS_PER_DAY);

    let hour = (day_seconds.div_euclid(SECS_PER_HOUR)) as u8;
    let minute = (day_seconds
        .rem_euclid(SECS_PER_HOUR)
        .div_euclid(SECS_PER_MINUTE)) as u8;
    let second = (day_seconds.rem_euclid(SECS_PER_MINUTE)) as u8;

    let (year, month, day) = civil_from_days(days);
    let weekday_index = (days + 4).rem_euclid(7) as u8;

    UtcParts {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis,
        weekday_index,
    }
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u8, u8) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    (year as i32, m as u8, d as u8)
}

fn decimal_text(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }

    let mut text = value.to_string();
    if text.contains('.') && !text.contains('e') && !text.contains('E') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn currency_symbol(locale: &str) -> &'static str {
    let locale = normalize_locale_tag(Some(locale));
    let lower = locale.to_ascii_lowercase();

    if lower == "en-gb" {
        "£"
    } else if lower.starts_with("en-") {
        "$"
    } else if lower.starts_with("ja-") {
        "¥"
    } else if lower.starts_with("de-")
        || lower.starts_with("fr-")
        || lower.starts_with("es-")
        || lower.starts_with("it-")
        || lower.starts_with("pt-")
        || lower.starts_with("nl-")
    {
        "€"
    } else {
        "¤"
    }
}

pub fn normalize_locale_tag(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return "en-US".to_string();
    };

    if !names_a_language(raw) {
        return "en-US".to_string();
    }
    canonicalize_locale_tag(bare_locale_tag(raw)).unwrap_or_else(|| "en-US".to_string())
}

/// `de_CH` out of `de_CH.UTF-8@euro`.
fn bare_locale_tag(raw: &str) -> &str {
    let end = raw.find(['.', '@']).unwrap_or(raw.len());
    raw[..end].trim()
}

/// `C` and `POSIX`: the plain locale, asked for by name.
fn is_posix_locale(raw: &str) -> bool {
    matches!(bare_locale_tag(raw), "C" | "POSIX")
}

/// Whether a locale value says a language, rather than only how text is
/// encoded (`UTF-8`), the plain locale, or nothing that reads as either.
fn names_a_language(raw: &str) -> bool {
    let tag = bare_locale_tag(raw);
    !is_posix_locale(tag)
        && !tag.eq_ignore_ascii_case("utf-8")
        && canonicalize_locale_tag(tag).is_some()
}

/// The language a `locale.conf` (or Debian's `/etc/default/locale`) sets:
/// shell-style `LANG=de_CH.UTF-8` lines, read the way the environment is.
pub fn language_in_locale_conf(text: &str) -> Option<String> {
    let pairs = text.lines().filter_map(|line| {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, value) = line.split_once('=')?;
        (!key.starts_with('#')).then(|| (key.trim(), value.trim().trim_matches(['"', '\''])))
    });
    let mut found = None;
    let locale = HostLocale::from_pairs_and_system(
        pairs,
        None,
        Some("UTC"),
        || {
            found = Some(());
            None
        },
        false,
    );
    // The system was asked only if no line gave an answer.
    found.is_none().then(|| locale.current().bcp47)
}

pub fn normalize_timezone(raw: Option<&str>) -> String {
    const MAX_TIMEZONE_BYTES: usize = 128;
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return "UTC".to_string();
    };

    if value.len() > MAX_TIMEZONE_BYTES {
        return "UTC".to_string();
    }

    if let Some(offset) = normalize_utc_offset_timezone(value) {
        return offset;
    }
    if looks_like_utc_offset_timezone(value) {
        return "UTC".to_string();
    }

    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '+' | '-'))
    {
        return value.to_string();
    }

    "UTC".to_string()
}

fn looks_like_utc_offset_timezone(raw: &str) -> bool {
    raw.starts_with('+')
        || raw.starts_with('-')
        || raw.starts_with("UTC+")
        || raw.starts_with("UTC-")
        || raw.starts_with("utc+")
        || raw.starts_with("utc-")
        || raw.starts_with("GMT+")
        || raw.starts_with("GMT-")
        || raw.starts_with("gmt+")
        || raw.starts_with("gmt-")
}

fn normalize_utc_offset_timezone(raw: &str) -> Option<String> {
    if raw.eq_ignore_ascii_case("z") || raw.eq_ignore_ascii_case("utc") {
        return Some("UTC".to_string());
    }

    if let Some(suffix) = raw
        .strip_prefix("UTC")
        .or_else(|| raw.strip_prefix("utc"))
        .or_else(|| raw.strip_prefix("GMT"))
        .or_else(|| raw.strip_prefix("gmt"))
    {
        return parse_utc_offset_suffix(suffix);
    }

    parse_utc_offset_suffix(raw)
}

fn parse_utc_offset_suffix(suffix: &str) -> Option<String> {
    let sign = if let Some(rest) = suffix.strip_prefix('+') {
        (1i8, rest)
    } else if let Some(rest) = suffix.strip_prefix('-') {
        (-1i8, rest)
    } else {
        return None;
    };

    let (hours_text, minutes_text) = if let Some((hours, minutes)) = sign.1.split_once(':') {
        if minutes.contains(':') {
            return None;
        }
        (hours, minutes)
    } else if sign.1.len() > 2 {
        let split_at = sign.1.len().checked_sub(2)?;
        sign.1.split_at(split_at)
    } else {
        (sign.1, "00")
    };

    if hours_text.is_empty() || hours_text.len() > 2 || minutes_text.len() != 2 {
        return None;
    }

    if !hours_text.chars().all(|ch| ch.is_ascii_digit())
        || !minutes_text.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }

    let hours: u8 = hours_text.parse().ok()?;
    let minutes: u8 = minutes_text.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }

    let sign_text = if sign.0 < 0 { "-" } else { "+" };
    Some(format!("UTC{sign_text}{hours:02}:{minutes:02}"))
}

fn timezone_offset_minutes(timezone: &str) -> Option<i32> {
    if timezone == "UTC" {
        return Some(0);
    }
    let suffix = timezone.strip_prefix("UTC")?;
    let (sign, rest) = if let Some(rest) = suffix.strip_prefix('+') {
        (1i32, rest)
    } else if let Some(rest) = suffix.strip_prefix('-') {
        (-1i32, rest)
    } else {
        return None;
    };

    let (hours, minutes) = rest.split_once(':')?;
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    let hours: i32 = hours.parse().ok()?;
    let minutes: i32 = minutes.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }

    Some(sign * (hours * 60 + minutes))
}

fn canonicalize_locale_tag(tag: &str) -> Option<String> {
    let portable = tag.replace('_', "-");
    let mut pieces = portable.split('-');
    let language = pieces.next()?;

    if !is_valid_language_subtag(language) {
        return None;
    }

    let mut normalized = Vec::new();
    normalized.push(language.to_ascii_lowercase());

    for piece in pieces {
        if !is_valid_locale_subtag(piece) {
            return None;
        }

        let value = if piece.len() == 4 && piece.chars().all(|ch| ch.is_ascii_alphabetic()) {
            title_case_ascii(piece)
        } else if piece.len() == 2 && piece.chars().all(|ch| ch.is_ascii_alphabetic()) {
            piece.to_ascii_uppercase()
        } else if piece.len() == 3 && piece.chars().all(|ch| ch.is_ascii_digit()) {
            piece.to_string()
        } else {
            piece.to_ascii_lowercase()
        };

        normalized.push(value);
    }

    Some(normalized.join("-"))
}

fn is_ascii_alnum(value: &str) -> bool {
    value.chars().all(|ch| ch.is_ascii_alphanumeric())
}

fn is_valid_language_subtag(value: &str) -> bool {
    (2..=8).contains(&value.len()) && value.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn is_valid_locale_subtag(value: &str) -> bool {
    (1..=8).contains(&value.len()) && is_ascii_alnum(value)
}

fn title_case_ascii(value: &str) -> String {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };

    let mut out = String::new();
    out.push(first.to_ascii_uppercase());
    for ch in chars {
        out.push(ch.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_prefers_lc_all_over_lang() {
        let locale = HostLocale::from_env_pairs([
            ("LANG", "en_GB.UTF-8"),
            ("LC_ALL", "fr_CA.UTF-8"),
            ("TZ", "America/Toronto"),
        ]);

        assert_eq!(locale.current().bcp47, "fr-CA");
        assert_eq!(locale.timezone(), "America/Toronto");
    }

    #[test]
    fn locale_normalizes_lang_and_strips_modifier() {
        let locale = HostLocale::from_env_pairs([("LANG", "de_DE.UTF-8@euro"), ("TZ", "")]);

        assert_eq!(locale.current().bcp47, "de-DE");
        assert_eq!(locale.timezone(), "UTC");
    }

    #[test]
    fn empty_lc_all_falls_back_to_lang() {
        let locale = HostLocale::from_env_pairs([("LC_ALL", ""), ("LANG", "en_GB.UTF-8")]);

        assert_eq!(locale.current().bcp47, "en-GB");
    }

    #[test]
    fn locale_uses_default_for_posix_locale_and_empty_timezone() {
        let locale = HostLocale::from_env_pairs([("LC_ALL", "POSIX"), ("TZ", "")]);

        assert_eq!(locale.current().bcp47, "en-US");
        assert_eq!(locale.timezone(), "UTC");
    }

    #[test]
    fn deterministic_formatter_is_stable_without_host_bindings() {
        let locale = LocaleId {
            bcp47: "en-US".to_string(),
        };

        assert_eq!(
            HostLocale::format_date(1_777, "UTC", DateStyle::Medium, &locale),
            "1970-01-01 00:00"
        );
        assert_eq!(
            HostLocale::format_number(42.5, NumberStyle::Decimal, &locale),
            "42.5"
        );
        assert_eq!(
            HostLocale::format_number(0.125, NumberStyle::Percent, &locale),
            "12.5%"
        );
        assert_eq!(
            HostLocale::format_number(42.5, NumberStyle::Currency, &locale),
            "$42.5"
        );
    }

    #[test]
    fn deterministic_formatter_applies_timezone_offsets() {
        let locale = LocaleId {
            bcp47: "en-US".to_string(),
        };

        assert_eq!(
            HostLocale::format_date(0, "UTC+05:30", DateStyle::Medium, &locale),
            "1970-01-01 05:30"
        );
        assert_eq!(
            HostLocale::format_date(0, "UTC-01:00", DateStyle::Short, &locale),
            "1969-12-31"
        );
    }

    /// Unix millis for a UTC wall-clock time, so each instant below reads as
    /// the date it is rather than a magic number.
    fn utc(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> u64 {
        let y = i64::from(year) - i64::from(month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (i64::from(month) + 9) % 12;
        let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        let secs = days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60;
        u64::try_from(secs * 1_000).expect("after 1970")
    }

    #[test]
    fn the_utc_helper_names_real_instants() {
        assert_eq!(utc(1970, 1, 1, 0, 0), 0);
        assert_eq!(utc(2026, 3, 29, 1, 0), 1_774_746_000_000);
    }

    /// IC-991: the offset follows daylight saving to the minute it changes.
    /// Zurich springs forward at 01:00 UTC on the last Sunday of March and
    /// falls back at 01:00 UTC on the last Sunday of October.
    #[cfg(feature = "tzdb")]
    #[test]
    fn zurich_offset_changes_at_the_dst_instant() {
        let z = "Europe/Zurich";
        let spring = utc(2026, 3, 29, 1, 0);
        assert_eq!(utc_offset_minutes(spring - 60_000, z), 60);
        assert_eq!(utc_offset_minutes(spring, z), 120);
        let autumn = utc(2026, 10, 25, 1, 0);
        assert_eq!(utc_offset_minutes(autumn - 60_000, z), 120);
        assert_eq!(utc_offset_minutes(autumn, z), 60);
        assert_eq!(utc_offset_minutes(utc(2026, 1, 15, 12, 0), z), 60);
        assert_eq!(utc_offset_minutes(utc(2026, 7, 15, 12, 0), z), 120);
    }

    /// New York changes at 02:00 local: 07:00 UTC in March (second Sunday),
    /// 06:00 UTC in November (first Sunday).
    #[cfg(feature = "tzdb")]
    #[test]
    fn new_york_offset_changes_at_the_dst_instant() {
        let ny = "America/New_York";
        let spring = utc(2026, 3, 8, 7, 0);
        assert_eq!(utc_offset_minutes(spring - 1, ny), -300);
        assert_eq!(utc_offset_minutes(spring, ny), -240);
        let autumn = utc(2026, 11, 1, 6, 0);
        assert_eq!(utc_offset_minutes(autumn - 1, ny), -240);
        assert_eq!(utc_offset_minutes(autumn, ny), -300);
    }

    /// K-960: the date an app is handed is the person's local day. A todo
    /// made at 07:00 on 3 October in Singapore (23:00 UTC on the 2nd) was
    /// filed as 02/10 when named zones formatted as UTC.
    #[cfg(feature = "tzdb")]
    #[test]
    fn a_named_zone_formats_the_local_day() {
        let at = utc(2026, 10, 2, 23, 0);
        let locale = LocaleId {
            bcp47: "en-SG".to_string(),
        };
        assert_eq!(
            HostLocale::format_date(at, "Asia/Singapore", DateStyle::Short, &locale),
            "2026-10-03"
        );
        assert_eq!(
            HostLocale::format_date(at, "UTC", DateStyle::Short, &locale),
            "2026-10-02"
        );
        assert_eq!(
            HostLocale::format_date(at, "America/New_York", DateStyle::Medium, &locale),
            "2026-10-02 19:00"
        );
    }

    /// Half-hour zones: India all year, Adelaide with daylight saving
    /// (+10:30 in January, its summer; +09:30 in July).
    #[cfg(feature = "tzdb")]
    #[test]
    fn half_hour_zones_keep_their_half_hour() {
        assert_eq!(
            utc_offset_minutes(utc(2026, 1, 15, 12, 0), "Asia/Kolkata"),
            330
        );
        assert_eq!(
            utc_offset_minutes(utc(2026, 7, 15, 12, 0), "Asia/Kolkata"),
            330
        );
        assert_eq!(
            utc_offset_minutes(utc(2026, 1, 15, 12, 0), "Australia/Adelaide"),
            630
        );
        assert_eq!(
            utc_offset_minutes(utc(2026, 7, 15, 12, 0), "Australia/Adelaide"),
            570
        );
        assert_eq!(
            utc_offset_minutes(utc(2026, 7, 15, 12, 0), "Asia/Kathmandu"),
            345
        );
    }

    /// A machine with no zoneinfo (Windows, a bare container) answers from
    /// the bundled database: the same offsets with the system's files gone.
    #[cfg(feature = "tzdb")]
    #[test]
    fn the_bundled_database_alone_knows_the_zones() {
        let bundled = jiff::tz::TimeZoneDatabase::bundled();
        let at = |ms: u64| jiff::Timestamp::from_millisecond(ms as i64).unwrap();
        let zurich = bundled.get("Europe/Zurich").expect("bundled Zurich");
        let spring = utc(2026, 3, 29, 1, 0);
        assert_eq!(zurich.to_offset(at(spring - 1)).seconds(), 3_600);
        assert_eq!(zurich.to_offset(at(spring)).seconds(), 7_200);
        let kolkata = bundled.get("Asia/Kolkata").expect("bundled Kolkata");
        assert_eq!(kolkata.to_offset(at(spring)).seconds(), 19_800);
    }

    /// Fixed forms are their own offset; a name nobody knows, garbage, and
    /// an instant past any database answer UTC rather than failing.
    #[test]
    fn fixed_and_unknown_zones_have_a_plain_answer() {
        assert_eq!(utc_offset_minutes(0, "UTC"), 0);
        assert_eq!(utc_offset_minutes(0, "UTC+05:30"), 330);
        assert_eq!(utc_offset_minutes(0, "-0330"), -210);
        assert_eq!(utc_offset_minutes(0, "Mars/Olympus_Mons"), 0);
        assert_eq!(utc_offset_minutes(0, "../etc/passwd"), 0);
        assert_eq!(utc_offset_minutes(u64::MAX, "Europe/Zurich"), 0);
    }

    /// `format-date` uses the same offset, so a formatted date and the local
    /// day an app computes agree. 23:30 UTC on 14 January is already the
    /// 15th in Zurich.
    #[cfg(feature = "tzdb")]
    #[test]
    fn format_date_shifts_a_named_zone() {
        let locale = LocaleId {
            bcp47: "en-US".to_string(),
        };
        let late = utc(2026, 1, 14, 23, 30);
        assert_eq!(
            HostLocale::format_date(late, "Europe/Zurich", DateStyle::Medium, &locale),
            "2026-01-15 00:30"
        );
        assert_eq!(
            HostLocale::format_date(late, "America/New_York", DateStyle::Short, &locale),
            "2026-01-14"
        );
        let host = HostLocale::from_env_pairs([("TZ", "Asia/Kolkata")]);
        assert_eq!(host.utc_offset_minutes(late), 330);
    }

    #[test]
    fn locale_and_timezone_overrides_win_over_environment() {
        let locale = HostLocale::from_env_pairs_with_overrides(
            [("LC_ALL", "fr_CA.UTF-8"), ("TZ", "America/Toronto")],
            Some("en_GB.UTF-8"),
            Some("UTC"),
        );

        assert_eq!(locale.current().bcp47, "en-GB");
        assert_eq!(locale.timezone(), "UTC");
    }

    #[test]
    fn full_date_style_includes_weekday_timezone_and_locale() {
        let locale = LocaleId {
            bcp47: "de-DE".to_string(),
        };

        assert_eq!(
            HostLocale::format_date(1_234_567_890, "UTC", DateStyle::Full, &locale),
            "Thu, 1970-01-15 06:56:07.890 UTC (de-DE)"
        );
    }

    #[test]
    fn locale_canonicalization_normalizes_case_and_structure() {
        assert_eq!(normalize_locale_tag(Some("EN_us")), "en-US");
        assert_eq!(normalize_locale_tag(Some("zh_hant_tw")), "zh-Hant-TW");
        assert_eq!(
            normalize_locale_tag(Some("sr_latn_rs_revised")),
            "sr-Latn-RS-revised"
        );
    }

    #[test]
    fn malformed_locale_falls_back_to_default() {
        assert_eq!(normalize_locale_tag(Some("en--US")), "en-US");
        assert_eq!(normalize_locale_tag(Some("_")), "en-US");
        assert_eq!(normalize_locale_tag(Some("en_US@bad*mod")), "en-US");
        assert_eq!(normalize_locale_tag(Some("123")), "en-US");
        assert_eq!(normalize_locale_tag(Some("englishlong")), "en-US");
        assert_eq!(normalize_locale_tag(Some("en-superlongsubtag")), "en-US");
    }

    #[test]
    fn timezone_rejects_control_characters() {
        assert_eq!(normalize_timezone(Some("UTC\nInjected")), "UTC");
        assert_eq!(normalize_timezone(Some("Asia/Singapore")), "Asia/Singapore");
    }

    #[test]
    fn timezone_rejects_unsafe_characters_and_long_values() {
        assert_eq!(normalize_timezone(Some("America/New York")), "UTC");
        assert_eq!(normalize_timezone(Some("../UTC")), "UTC");
        assert_eq!(normalize_timezone(Some("UTC*")), "UTC");
        assert_eq!(normalize_timezone(Some(&"A".repeat(129))), "UTC");
        assert_eq!(normalize_timezone(Some("Etc/GMT+1")), "Etc/GMT+1");
    }

    #[test]
    fn timezone_accepts_and_normalizes_utc_offset_forms() {
        assert_eq!(normalize_timezone(Some("Z")), "UTC");
        assert_eq!(normalize_timezone(Some("+5")), "UTC+05:00");
        assert_eq!(normalize_timezone(Some("-07")), "UTC-07:00");
        assert_eq!(normalize_timezone(Some("+0530")), "UTC+05:30");
        assert_eq!(normalize_timezone(Some("-1245")), "UTC-12:45");
        assert_eq!(normalize_timezone(Some("UTC+5:30")), "UTC+05:30");
        assert_eq!(normalize_timezone(Some("gmt-02:00")), "UTC-02:00");
    }

    #[test]
    fn timezone_rejects_invalid_utc_offset_forms() {
        assert_eq!(normalize_timezone(Some("+")), "UTC");
        assert_eq!(normalize_timezone(Some("+24")), "UTC");
        assert_eq!(normalize_timezone(Some("-00:60")), "UTC");
        assert_eq!(normalize_timezone(Some("UTC+05:3")), "UTC");
        assert_eq!(normalize_timezone(Some("GMT+05:30:00")), "UTC");
    }

    #[test]
    fn locale_falls_back_to_lc_messages_and_language() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_MESSAGES", "es_ES.UTF-8"),
            ("LANGUAGE", "fr_FR:de_DE"),
        ]);
        assert_eq!(locale.current().bcp47, "es-ES");

        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_MESSAGES", ""),
            ("LANGUAGE", "fr_FR:de_DE"),
        ]);
        assert_eq!(locale.current().bcp47, "fr-FR");
    }

    #[test]
    fn locale_falls_back_to_lc_time_before_lc_messages() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_TIME", "it_IT.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
            ("LANGUAGE", "fr_FR:de_DE"),
        ]);
        assert_eq!(locale.current().bcp47, "it-IT");
    }

    #[test]
    fn locale_falls_back_to_lc_numeric_before_lc_messages() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_TIME", ""),
            ("LC_NUMERIC", "pt_BR.UTF-8"),
            ("LC_MONETARY", "ja_JP.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
            ("LANGUAGE", "fr_FR:de_DE"),
        ]);
        assert_eq!(locale.current().bcp47, "pt-BR");
    }

    #[test]
    fn locale_falls_back_to_lc_monetary_when_lc_numeric_is_empty() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_TIME", ""),
            ("LC_NUMERIC", ""),
            ("LC_MONETARY", "ja_JP.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
            ("LANGUAGE", "fr_FR:de_DE"),
        ]);
        assert_eq!(locale.current().bcp47, "ja-JP");
    }

    #[test]
    fn locale_falls_back_to_lc_ctype_after_lc_monetary() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_TIME", ""),
            ("LC_NUMERIC", ""),
            ("LC_MONETARY", ""),
            ("LC_CTYPE", "ko_KR.UTF-8"),
            ("LC_COLLATE", "nl_NL.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
        ]);
        assert_eq!(locale.current().bcp47, "ko-KR");
    }

    #[test]
    fn locale_falls_back_to_lc_collate_when_lc_ctype_is_empty() {
        let locale = HostLocale::from_env_pairs([
            ("LC_ALL", ""),
            ("LANG", ""),
            ("LC_TIME", ""),
            ("LC_NUMERIC", ""),
            ("LC_MONETARY", ""),
            ("LC_CTYPE", ""),
            ("LC_COLLATE", "nl_NL.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
        ]);
        assert_eq!(locale.current().bcp47, "nl-NL");
    }

    /// K-1589: with nothing in the environment -- an app opened by a
    /// double-click -- the person's language is the system's. `LANG` still
    /// wins where that is the convention, and not on Windows.
    #[test]
    fn the_systems_language_answers_when_the_environment_does_not() {
        let ask = |pairs: &[(&str, &str)], system: Option<&str>, system_first: bool| {
            HostLocale::from_pairs_and_system(
                pairs.iter().copied(),
                None,
                Some("UTC"),
                || system.map(str::to_string),
                system_first,
            )
            .current()
            .bcp47
        };
        assert_eq!(ask(&[], Some("de-CH"), false), "de-CH");
        assert_eq!(ask(&[], Some("zh-Hans-CN"), false), "zh-Hans-CN");
        assert_eq!(ask(&[], None, false), "en-US");
        assert_eq!(ask(&[], Some(""), false), "en-US");
        // An encoding is not a language.
        assert_eq!(ask(&[("LC_CTYPE", "UTF-8")], Some("en-NL"), false), "en-NL");
        assert_eq!(ask(&[("LC_CTYPE", "UTF-8")], None, false), "en-US");
        assert_eq!(
            ask(&[("LC_CTYPE", "C.UTF-8")], Some("de-CH"), false),
            "de-CH"
        );
        // What the person set wins, the plain locale included.
        let french = [("LANG", "fr_FR.UTF-8")];
        assert_eq!(ask(&french, Some("de-CH"), false), "fr-FR");
        assert_eq!(ask(&[("LC_ALL", "C")], Some("de-CH"), false), "en-US");
        // On Windows a Git Bash exports LANG; the system speaks first.
        assert_eq!(ask(&french, Some("de-CH"), true), "de-CH");
        assert_eq!(ask(&french, None, true), "fr-FR");

        let overridden = HostLocale::from_host(Some("ja-JP"), Some("UTC"), || {
            panic!("--test-locale answers; the system is not asked")
        });
        assert_eq!(overridden.current().bcp47, "ja-JP");
    }

    #[test]
    fn a_locale_conf_says_the_computers_language() {
        let said = |text: &str| language_in_locale_conf(text);
        assert_eq!(
            said("# made by setup\nLANG=de_CH.UTF-8\n").as_deref(),
            Some("de-CH")
        );
        assert_eq!(said("LANG=\"pt_BR.UTF-8\"\n").as_deref(), Some("pt-BR"));
        assert_eq!(said("export LANG='sv_SE'\n").as_deref(), Some("sv-SE"));
        assert_eq!(said("#LANG=de_CH.UTF-8\n"), None);
        assert_eq!(said("KEYMAP=de\n"), None);
        assert_eq!(said(""), None);
    }

    // These two exercise timezone_from_localtime_link_target, which is
    // #[cfg(unix)] -- as is the `Path` import it needs. Ungated, they broke
    // the Windows test build with 17 unresolved-name errors while every
    // other platform stayed green.
    #[cfg(unix)]
    #[test]
    fn timezone_can_be_inferred_from_zoneinfo_symlink_target() {
        let tz =
            timezone_from_localtime_link_target(Path::new("/usr/share/zoneinfo/Asia/Singapore"))
                .expect("timezone should be inferred");
        assert_eq!(tz, "Asia/Singapore");

        let tz = timezone_from_localtime_link_target(Path::new(
            "/var/db/timezone/zoneinfo/America/Toronto",
        ))
        .expect("timezone should be inferred");
        assert_eq!(tz, "America/Toronto");
    }

    #[cfg(unix)]
    #[test]
    fn timezone_inference_rejects_non_zoneinfo_targets() {
        assert!(timezone_from_localtime_link_target(Path::new("/etc/localtime")).is_none());
        assert!(timezone_from_localtime_link_target(Path::new("/zoneinfo/")).is_none());
        assert!(timezone_from_localtime_link_target(Path::new(
            "/usr/share/zoneinfo/America/New York",
        ))
        .is_none());
    }

    #[cfg(unix)]
    #[test]
    fn timezone_can_be_inferred_from_etc_timezone_contents() {
        let tz = timezone_from_etc_timezone_contents("Asia/Singapore\n")
            .expect("timezone should be inferred");
        assert_eq!(tz, "Asia/Singapore");

        let tz = timezone_from_etc_timezone_contents("  # comment\nAmerica/Toronto # tz name\n")
            .expect("timezone should be inferred");
        assert_eq!(tz, "America/Toronto");
    }

    #[cfg(unix)]
    #[test]
    fn timezone_etc_timezone_parser_rejects_invalid_shapes() {
        assert!(timezone_from_etc_timezone_contents("America/New York\n").is_none());
        assert!(timezone_from_etc_timezone_contents("../UTC\n").is_none());
        assert!(timezone_from_etc_timezone_contents("\n# only comment\n").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn timezone_candidate_file_fallback_uses_first_valid_source() {
        let tz = timezone_from_candidate_files_with_reader(
            &[
                "/etc/timezone",
                "/etc/TIMEZONE",
                "/var/db/timezone/timezone",
            ],
            |path| match path {
                "/etc/timezone" => Some("invalid timezone value\n".to_string()),
                "/etc/TIMEZONE" => None,
                "/var/db/timezone/timezone" => Some("Asia/Singapore\n".to_string()),
                _ => None,
            },
        )
        .expect("timezone should be inferred");
        assert_eq!(tz, "Asia/Singapore");
    }

    #[cfg(unix)]
    #[test]
    fn timezone_candidate_file_fallback_returns_none_when_all_invalid() {
        let tz =
            timezone_from_candidate_files_with_reader(&["/etc/timezone", "/etc/TIMEZONE"], |_| {
                Some("bad zone\n".to_string())
            });
        assert!(tz.is_none());
    }
}
