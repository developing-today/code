//! RFC 9557 Internet Extended Date/Time Format (IXDTF) parsing
//! (code#25147).
//!
//! An IXDTF string is an RFC 3339 date-time plus a *suffix* of
//! bracketed annotations that carry what a bare numeric offset
//! cannot (§1):
//!
//! ```text
//! 2022-08-08T10:00:00+01:00[Europe/London]
//! 2022-08-08T10:00:00Z[!u-ca=buddhist]
//! ```
//!
//! * The **time-zone annotation** — `[Europe/London]`, optionally
//!   critical as `[!Europe/London]` — names the zone, so a civil
//!   schedule keeps its meaning across offset changes (a 09:00 in
//!   `Europe/Paris` stays 09:00 local when the offset moves). It
//!   must be the first suffix element when present (§2/§4 ABNF:
//!   `suffix = [time-zone] *suffix-part`), and there is at most
//!   one of it.
//! * Further **suffix parts** are `key=value` annotations
//!   (`[u-ca=buddhist]` selects a calendar); a leading `!` marks
//!   the part *critical* — a parser that does not understand a
//!   critical annotation must not silently accept the string.
//!   Keys may not repeat.
//!
//! The core stays RFC 3339: full-date / full-time validation
//! (month and day ranges with leap years, the `23:59:60` leap
//! second form, offset ranges), `T`/`t` separators, `Z`/`z`, and
//! fractional seconds of any precision. Date-only forms carrying a
//! suffix (`2024-02-29[u-ca=buddhist]`) are accepted, matching how
//! civil schedules name a day in a calendar.
//!
//! This module parses and validates; it deliberately does not
//! resolve named zones to offsets (that needs a tz database, and
//! inventing one here would be worse than none) — it surfaces the
//! name so the caller's schedule logic can.

/// One parsed IXDTF timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ixdtf {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    /// Present unless the string was a date-only form.
    pub time: Option<IxdtfTime>,
    /// The named time zone from the time-zone annotation, if any.
    pub time_zone: Option<String>,
    /// Whether the time-zone annotation was critical (`[!...]`).
    pub time_zone_critical: bool,
    /// The remaining suffix annotations, in order.
    pub annotations: Vec<Annotation>,
}

/// The time-of-day and offset of an IXDTF date-time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IxdtfTime {
    pub hour: u32,
    pub minute: u32,
    /// 0–60; 60 is the leap-second form (RFC 3339 §5.6 Note).
    pub second: u32,
    /// Fractional-second digits as written, if any (precision is
    /// the writer's; the digits are preserved verbatim).
    pub fraction: Option<String>,
    /// Offset from UTC in minutes; `0` for `Z`.
    pub offset_minutes: i32,
    /// Whether the offset was written as `Z`/`z`.
    pub zulu: bool,
}

/// One `key=value` suffix annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    pub key: String,
    pub value: String,
    /// A critical annotation (`[!key=value]`): consumers that do
    /// not understand the key must reject the string (§4).
    pub critical: bool,
}

/// Why an IXDTF string was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IxdtfError {
    /// The date core is malformed or out of range (bad month,
    /// February 30, a non-leap-year February 29, ...).
    InvalidDate(String),
    /// The time core is malformed or out of range (hour 24,
    /// minute 60, second 61, bad offset, ...).
    InvalidTime(String),
    /// The suffix is malformed: unclosed bracket, empty brackets,
    /// a time-zone annotation that is not first, a second
    /// time-zone annotation, a bare word that is neither a zone
    /// name nor `key=value`, or illegal characters.
    InvalidSuffix(String),
    /// The same annotation key appears twice (§4: duplicate keys
    /// are not permitted).
    DuplicateKey(String),
}

impl std::fmt::Display for IxdtfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IxdtfError::InvalidDate(m) => write!(f, "invalid date: {m}"),
            IxdtfError::InvalidTime(m) => write!(f, "invalid time: {m}"),
            IxdtfError::InvalidSuffix(m) => write!(f, "invalid suffix: {m}"),
            IxdtfError::DuplicateKey(k) => write!(f, "duplicate annotation key: {k}"),
        }
    }
}

impl std::error::Error for IxdtfError {}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Time-zone names as they appear in annotations: IANA names
/// (`Europe/London`, `UTC`, `+05:00`-style numeric forms are *not*
/// names) — ASCII letters, digits, and `- _ + / .`, never starting
/// with a digit or `/` and containing no empty path element.
fn valid_zone_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    if name.contains('=') {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'/' | b'.'))
        && !name.starts_with('/')
        && !name.contains("//")
}

/// Suffix keys (§4 ABNF `suffix-key`): begin with a letter,
/// continue with letters, digits, or `-`. Values
/// (`suffix-value`): alphanumeric and `-`, in dot-separated parts.
fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

/// Parse an IXDTF string. See the module docs for the accepted
/// grammar and the checks applied.
pub fn parse(input: &str) -> Result<Ixdtf, IxdtfError> {
    let err_date = |m: &str| IxdtfError::InvalidDate(m.to_string());
    let err_time = |m: &str| IxdtfError::InvalidTime(m.to_string());
    let bytes = input.as_bytes();
    let mut pos = 0usize;

    // ---- date: [+-]YYYY-MM-DD (extended years per RFC 3339 §5.6
    // are six digits with a mandatory sign) ----
    let (year, neg) = if bytes.first() == Some(&b'+') || bytes.first() == Some(&b'-') {
        let neg = bytes[0] == b'-';
        let digits = input
            .get(1..7)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(|| err_date("extended year must be six digits"))?;
        pos = 7;
        (digits.parse::<i64>().unwrap(), neg)
    } else {
        let digits = input
            .get(0..4)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(|| err_date("year must be four digits"))?;
        pos = 4;
        (digits.parse::<i64>().unwrap(), false)
    };
    let year = if neg { -year } else { year };
    let expect = |pos: usize, ch: u8, what: &str| -> Result<(), IxdtfError> {
        if bytes.get(pos) == Some(&ch) {
            Ok(())
        } else {
            Err(err_date(what))
        }
    };
    let two_digits = |pos: usize, what: &str| -> Result<u32, IxdtfError> {
        input
            .get(pos..pos + 2)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .map(|s| s.parse::<u32>().unwrap())
            .ok_or_else(|| err_date(what))
    };
    expect(pos, b'-', "expected '-' after year")?;
    let month = two_digits(pos + 1, "month must be two digits")?;
    expect(pos + 3, b'-', "expected '-' after month")?;
    let day = two_digits(pos + 4, "day must be two digits")?;
    pos += 6;
    if !(1..=12).contains(&month) {
        return Err(err_date("month out of range"));
    }
    if day < 1 || day > days_in_month(year, month) {
        return Err(err_date("day out of range for month"));
    }

    // ---- optional time ----
    let mut time = None;
    if matches!(bytes.get(pos), Some(b'T') | Some(b't') | Some(b' ')) {
        pos += 1;
        let tpos = pos;
        let th = |p: usize, what: &str| -> Result<u32, IxdtfError> {
            input
                .get(p..p + 2)
                .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
                .map(|s| s.parse::<u32>().unwrap())
                .ok_or_else(|| err_time(what))
        };
        let hour = th(tpos, "hour must be two digits")?;
        if bytes.get(tpos + 2) != Some(&b':') {
            return Err(err_time("expected ':' after hour"));
        }
        let minute = th(tpos + 3, "minute must be two digits")?;
        if bytes.get(tpos + 5) != Some(&b':') {
            return Err(err_time("expected ':' after minute"));
        }
        let second = th(tpos + 6, "second must be two digits")?;
        pos = tpos + 8;
        if hour > 23 {
            return Err(err_time("hour out of range"));
        }
        if minute > 59 {
            return Err(err_time("minute out of range"));
        }
        if second > 60 {
            return Err(err_time("second out of range (60 is the leap second)"));
        }
        // Fractional seconds: '.' + 1*DIGIT.
        let mut fraction = None;
        if bytes.get(pos) == Some(&b'.') {
            let start = pos + 1;
            let mut end = start;
            while bytes.get(end).is_some_and(|b| b.is_ascii_digit()) {
                end += 1;
            }
            if end == start {
                return Err(err_time("fraction needs at least one digit"));
            }
            fraction = Some(input[start..end].to_string());
            pos = end;
        }
        // Offset: Z/z or ±HH:MM.
        let (offset_minutes, zulu) = match bytes.get(pos) {
            Some(b'Z') | Some(b'z') => {
                pos += 1;
                (0, true)
            }
            Some(sign @ (b'+' | b'-')) => {
                let sign: i32 = if *sign == b'-' { -1 } else { 1 };
                let oh = th(pos + 1, "offset hour must be two digits")
                    .map_err(|_| err_time("offset hour must be two digits"))?;
                if bytes.get(pos + 3) != Some(&b':') {
                    return Err(err_time("expected ':' in offset"));
                }
                let om = th(pos + 4, "offset minute must be two digits")
                    .map_err(|_| err_time("offset minute must be two digits"))?;
                if oh > 23 || om > 59 {
                    return Err(err_time("offset out of range"));
                }
                pos += 6;
                (sign * (oh as i32 * 60 + om as i32), false)
            }
            _ => return Err(err_time("time must end with Z or a numeric offset")),
        };
        time = Some(IxdtfTime {
            hour,
            minute,
            second,
            fraction,
            offset_minutes,
            zulu,
        });
    }

    // ---- suffix: bracketed annotations ----
    let mut time_zone = None;
    let mut time_zone_critical = false;
    let mut annotations: Vec<Annotation> = Vec::new();
    let mut first = true;
    while pos < input.len() {
        if bytes.get(pos) != Some(&b'[') {
            return Err(IxdtfError::InvalidSuffix(format!(
                "unexpected character at byte {pos}"
            )));
        }
        let close = input[pos..]
            .find(']')
            .map(|i| pos + i)
            .ok_or_else(|| IxdtfError::InvalidSuffix("unclosed bracket".to_string()))?;
        let inner = &input[pos + 1..close];
        if inner.is_empty() {
            return Err(IxdtfError::InvalidSuffix("empty brackets".to_string()));
        }
        let (critical, body) = match inner.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, inner),
        };
        if let Some(eq) = body.find('=') {
            // key=value annotation.
            let (key, value) = (&body[..eq], &body[eq + 1..]);
            if !valid_key(key) {
                return Err(IxdtfError::InvalidSuffix(format!(
                    "bad annotation key {key:?}"
                )));
            }
            if !valid_value(value) {
                return Err(IxdtfError::InvalidSuffix(format!(
                    "bad annotation value {value:?}"
                )));
            }
            if annotations.iter().any(|a: &Annotation| a.key == key) {
                return Err(IxdtfError::DuplicateKey(key.to_string()));
            }
            annotations.push(Annotation {
                key: key.to_string(),
                value: value.to_string(),
                critical,
            });
        } else {
            // A bare word is the time-zone annotation — first
            // position only, at most once.
            if !first || time_zone.is_some() {
                return Err(IxdtfError::InvalidSuffix(
                    "time-zone annotation must be the first suffix element".to_string(),
                ));
            }
            if !valid_zone_name(body) {
                return Err(IxdtfError::InvalidSuffix(format!(
                    "bad time-zone name {body:?}"
                )));
            }
            time_zone = Some(body.to_string());
            time_zone_critical = critical;
        }
        first = false;
        pos = close + 1;
    }

    Ok(Ixdtf {
        year,
        month,
        day,
        time,
        time_zone,
        time_zone_critical,
        annotations,
    })
}

impl Ixdtf {
    /// The `u-ca` calendar annotation's value, if present — the
    /// annotation civil schedules most often carry.
    pub fn calendar(&self) -> Option<&str> {
        self.annotations
            .iter()
            .find(|a| a.key == "u-ca")
            .map(|a| a.value.as_str())
    }

    /// Whether any suffix element is marked critical. A consumer
    /// that does not understand a critical annotation must not
    /// silently accept the string (§4).
    pub fn has_critical_annotations(&self) -> bool {
        self.time_zone_critical || self.annotations.iter().any(|a| a.critical)
    }
}
