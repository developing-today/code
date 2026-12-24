//! RFC 9116 security.txt lint contract (issue #25202).
//! Oracles: RFC 9116 — §2.5.3: the `Expires` field MUST
//! appear exactly once, its value is an ISO 8601 date-time
//! after which the information MUST be considered stale,
//! and operators should renew well before it lapses;
//! §2.5.1: `Canonical` values are URIs of the locations
//! the file is intended to be found at — for a hosted
//! disclosure file those must be HTTPS, or a client can be
//! redirected to an unauthenticated copy; §2.5.2 / §3:
//! `Encryption` values are URI references (a key URL, a
//! `mailto:` or an `openpgp4fpr:` URI), never free text.
//!
//! The lint evaluates one security.txt body plus the
//! caller's clock: `now_epoch` and `alert_window_secs`
//! are parameters (not read from the system clock) so the
//! renewal-alert behaviour is deterministic in tests.
//! A file whose Expires is inside the alert window is a
//! finding (renew now), as is one already elapsed.
//! Malformed lines are findings, never panics. Lines
//! inside a PGP signature block and `#` comment lines are
//! not fields and are skipped.

/// One way a security.txt body fails the lint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    /// No `Expires` field at all (RFC 9116 §2.5.3: the
    /// field is REQUIRED).
    MissingExpires,
    /// `Expires` appears more than once; carries the
    /// 1-based line of the extra occurrence.
    DuplicateExpires(usize),
    /// The `Expires` value is not a parseable ISO 8601
    /// date-time; carries the value as written.
    MalformedExpires(String),
    /// `Expires` is in the past at `now_epoch`; carries
    /// the Expires epoch seconds.
    ExpiresElapsed(i64),
    /// `Expires` is within the renewal-alert window;
    /// carries the Expires epoch seconds.
    ExpiresWithinAlertWindow(i64),
    /// A `Canonical` value is not an HTTPS URI; carries
    /// the value as written.
    NonHttpsCanonical(String),
    /// An `Encryption` value carries no URI scheme;
    /// carries the value as written.
    EncryptionNotUri(String),
    /// A non-comment line is not a `Field: value` line;
    /// carries the line as written.
    MalformedLine(String),
}

/// One lint finding: where it happened, and what it is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// 1-based line number of the offending field (0 for
    /// a whole-file problem such as a missing field).
    pub line: usize,
    /// The problem found there.
    pub problem: Problem,
}

/// Days from civil date (Howard Hinnant's algorithm):
/// days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse an ISO 8601 date-time of the shape RFC 9116
/// uses (`YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM]`) to epoch
/// seconds. Returns `None` for anything else.
pub fn parse_iso8601_epoch(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() < 20 {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        std::str::from_utf8(&b[range]).ok()?.parse().ok()
    };
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let year = num(0..4)?;
    let month = num(5..7)? as u32;
    let day = num(8..10)? as u32;
    let hour = num(11..13)?;
    let min = num(14..16)?;
    let sec = num(17..19)?;
    if !(1..=12).contains(&month) || day < 1 || day > 31 || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let mut idx = 19;
    if b.get(idx) == Some(&b'.') {
        idx += 1;
        while b.get(idx).is_some_and(u8::is_ascii_digit) {
            idx += 1;
        }
    }
    let offset_secs: i64 = match b.get(idx) {
        Some(b'Z') | Some(b'z') => {
            idx += 1;
            0
        }
        Some(sign @ (b'+' | b'-')) => {
            let sign = if *sign == b'-' { -1 } else { 1 };
            let oh = num(idx + 1..idx + 3)?;
            let om = if b.get(idx + 3) == Some(&b':') {
                num(idx + 4..idx + 6)?
            } else {
                num(idx + 3..idx + 5)?
            };
            idx += 6;
            sign * (oh * 3600 + om * 60)
        }
        _ => return None,
    };
    if idx != b.len() {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs)
}

/// A URI reference for the `Encryption` field: a scheme
/// (`mailto:`, `https:`, `openpgp4fpr:`, …) per RFC 3986
/// §4.1 — ALPHA *( ALPHA / DIGIT / "+" / "-" / "." ) ":".
fn has_uri_scheme(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            return false;
        }
    }
    false
}

/// Evaluate the security.txt lint over one file body.
/// `now_epoch` is the caller's clock in epoch seconds;
/// an Expires at or before `now_epoch +
/// alert_window_secs` (and after `now_epoch`) is a
/// renewal-alert finding. Findings are in line order,
/// with the whole-file `MissingExpires` finding (line 0)
/// first when present.
pub fn evaluate(text: &str, now_epoch: i64, alert_window_secs: i64) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut expires_seen: Option<usize> = None;
    let mut in_signature = false;
    for (i, raw_line) in text.lines().enumerate() {
        let line_no = i + 1;
        let line = raw_line.trim();
        if line.starts_with("-----BEGIN PGP SIGNATURE-----") {
            in_signature = true;
            continue;
        }
        if in_signature {
            if line.starts_with("-----END PGP SIGNATURE-----") {
                in_signature = false;
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f.trim(), v.trim()),
            None => {
                findings.push(Finding {
                    line: line_no,
                    problem: Problem::MalformedLine(line.to_string()),
                });
                continue;
            }
        };
        match field.to_ascii_lowercase().as_str() {
            "expires" => {
                if expires_seen.is_some() {
                    findings.push(Finding {
                        line: line_no,
                        problem: Problem::DuplicateExpires(line_no),
                    });
                    continue;
                }
                expires_seen = Some(line_no);
                match parse_iso8601_epoch(value) {
                    None => findings.push(Finding {
                        line: line_no,
                        problem: Problem::MalformedExpires(value.to_string()),
                    }),
                    Some(epoch) if epoch <= now_epoch => findings.push(Finding {
                        line: line_no,
                        problem: Problem::ExpiresElapsed(epoch),
                    }),
                    Some(epoch) if epoch <= now_epoch + alert_window_secs => {
                        findings.push(Finding {
                            line: line_no,
                            problem: Problem::ExpiresWithinAlertWindow(epoch),
                        })
                    }
                    Some(_) => {}
                }
            }
            "canonical" => {
                if !value.to_ascii_lowercase().starts_with("https://") {
                    findings.push(Finding {
                        line: line_no,
                        problem: Problem::NonHttpsCanonical(value.to_string()),
                    });
                }
            }
            "encryption" => {
                if !has_uri_scheme(value) {
                    findings.push(Finding {
                        line: line_no,
                        problem: Problem::EncryptionNotUri(value.to_string()),
                    });
                }
            }
            _ => {}
        }
    }
    if expires_seen.is_none() {
        findings.insert(
            0,
            Finding {
                line: 0,
                problem: Problem::MissingExpires,
            },
        );
    }
    findings
}
