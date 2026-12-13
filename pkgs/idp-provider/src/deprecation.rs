//! RFC 9745 / RFC 8594 deprecation + sunset response headers.
//!
//! RFC 9745 defines the `Deprecation` response header field: its
//! value is an HTTP Structured Fields Date (RFC 8941 §3.3.7), i.e.
//! `@` followed by integer seconds since the epoch, identifying when
//! the resource was (or will be) deprecated. RFC 9745 §3 also directs
//! servers to advertise documentation with a `Link` header field
//! carrying `rel="deprecation"`.
//!
//! RFC 8594 defines the `Sunset` response header field: its value is
//! an HTTP-date (IMF-fixdate) identifying when the resource is
//! expected to become unavailable, and a `Link` with `rel="sunset"`
//! for the sunset policy/document.
//!
//! This module renders the pair for one resource's lifecycle so
//! middleware can attach them verbatim; ordering is stable
//! (Deprecation, Sunset, then Link fields) for contract testing.

/// One resource's deprecation/sunset lifecycle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeprecationInfo {
    /// Unix seconds at which the resource is deprecated (RFC 9745).
    pub deprecated_at: i64,
    /// Unix seconds at which the resource becomes unavailable
    /// (RFC 8594), when a sunset is scheduled.
    pub sunset_at: Option<i64>,
    /// URI of deprecation documentation (`Link rel="deprecation"`).
    pub deprecation_link: Option<String>,
    /// URI of sunset documentation (`Link rel="sunset"`).
    pub sunset_link: Option<String>,
}

/// Format unix seconds as an RFC 9745 `Deprecation` value:
/// `@<seconds>` (Structured Fields Date, RFC 8941 §3.3.7).
pub fn deprecation_value(unix_seconds: i64) -> String {
    format!("@{unix_seconds}")
}

/// Format unix seconds as an IMF-fixdate HTTP-date (RFC 9110
/// §5.6.7), the only date format a sender generates, and the value
/// form RFC 8594 requires for `Sunset`.
pub fn imf_fixdate(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    // 1970-01-01 was a Thursday; weekday index with Sunday = 0.
    let weekday = (days + 4).rem_euclid(7);
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        WEEKDAYS[weekday as usize],
        day,
        MONTHS[(month - 1) as usize],
        year,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60,
    )
}

/// Days-from-civil inverse (Howard Hinnant's algorithm): convert a
/// count of days since 1970-01-01 into (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl DeprecationInfo {
    /// The header fields for this lifecycle, in stable order:
    /// `Deprecation` (always), `Sunset` (when scheduled), then the
    /// `Link` fields for the documentation URIs that are present.
    pub fn headers(&self) -> Vec<(String, String)> {
        let mut out = vec![(
            "Deprecation".to_string(),
            deprecation_value(self.deprecated_at),
        )];
        if let Some(sunset) = self.sunset_at {
            out.push(("Sunset".to_string(), imf_fixdate(sunset)));
        }
        if let Some(uri) = &self.deprecation_link {
            out.push(("Link".to_string(), format!("<{uri}>; rel=\"deprecation\"")));
        }
        if let Some(uri) = &self.sunset_link {
            out.push(("Link".to_string(), format!("<{uri}>; rel=\"sunset\"")));
        }
        out
    }

    /// True when the lifecycle is internally consistent: a sunset,
    /// when scheduled, is not earlier than the deprecation instant
    /// (RFC 8594 §3: the sunset time follows the deprecation period).
    pub fn is_consistent(&self) -> bool {
        match self.sunset_at {
            Some(sunset) => sunset >= self.deprecated_at,
            None => true,
        }
    }
}
