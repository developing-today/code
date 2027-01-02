//! Explicit RFC 8943 date tags. Date-only values do not designate instants.
//!
//! As with cbor_time, tags are permitted only by this opt-in codec. The
//! canonical graph profile and its existing content identities stay unchanged.

use chrono::{Datelike, NaiveDate, TimeDelta};

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

/// CBOR tag for days relative to 1970-01-01.
pub const TAG_DAYS: u64 = 100;
/// CBOR tag for Gregorian RFC 3339 full-date text.
pub const TAG_FULL_DATE: u64 = 1004;

const DAYS_HEAD: [u8; 2] = [0xd8, 100];
const DATE_HEAD: [u8; 3] = [0xd9, 0x03, 0xec];

/// The two explicit date representations, retaining the received tag.
/// Days use the integer domain of the existing canonical profile (negative
/// i64 and nonnegative u64), not an implicit time or timezone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarDate {
    /// A Gregorian full date with a four-digit year.
    FullDate(NaiveDate),
    /// Whole days relative to the Gregorian epoch, possibly negative.
    Days(i128),
}

/// Why a calendar date cannot be decoded or encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateTagError {
    /// A malformed or noncanonical CBOR body.
    Cbor(CborError),
    /// Missing, unsupported or non-shortest outer tag.
    WrongTag,
    /// Wrong body type, malformed date or out-of-profile integer.
    InvalidDate,
}

impl std::fmt::Display for DateTagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "calendar date body: {error}"),
            Self::WrongTag => f.write_str("expected canonical calendar date tag 100 or 1004"),
            Self::InvalidDate => f.write_str("invalid calendar date body"),
        }
    }
}

impl std::error::Error for DateTagError {}

impl From<CborError> for DateTagError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl CalendarDate {
    /// Encode an explicit date using a shortest outer tag and canonical body.
    pub fn encode(self) -> Result<Vec<u8>, DateTagError> {
        let (head, body): (&[u8], Value) = match self {
            Self::FullDate(date) if (0..=9999).contains(&date.year()) => {
                (&DATE_HEAD, Value::Text(date.format("%Y-%m-%d").to_string()))
            }
            Self::FullDate(_) => return Err(DateTagError::InvalidDate),
            Self::Days(days) if days >= 0 => (
                &DAYS_HEAD,
                Value::UInt(u64::try_from(days).map_err(|_| DateTagError::InvalidDate)?),
            ),
            Self::Days(days) => (
                &DAYS_HEAD,
                Value::Int(i64::try_from(days).map_err(|_| DateTagError::InvalidDate)?),
            ),
        };
        let mut bytes = head.to_vec();
        bytes.extend(encode_canonical(&body)?);
        Ok(bytes)
    }

    /// Accept exactly one canonical outer date tag and no trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, DateTagError> {
        if let Some(body) = bytes.strip_prefix(&DATE_HEAD) {
            let Value::Text(text) = decode_canonical(body)? else {
                return Err(DateTagError::InvalidDate);
            };
            let raw = text.as_bytes();
            if raw.len() != 10
                || !raw.iter().enumerate().all(|(index, byte)| {
                    if index == 4 || index == 7 {
                        *byte == b'-'
                    } else {
                        byte.is_ascii_digit()
                    }
                })
            {
                return Err(DateTagError::InvalidDate);
            }
            let date = NaiveDate::parse_from_str(&text, "%Y-%m-%d")
                .map_err(|_| DateTagError::InvalidDate)?;
            Ok(Self::FullDate(date))
        } else if let Some(body) = bytes.strip_prefix(&DAYS_HEAD) {
            match decode_canonical(body)? {
                Value::UInt(days) => Ok(Self::Days(i128::from(days))),
                Value::Int(days) if days < 0 => Ok(Self::Days(i128::from(days))),
                _ => Err(DateTagError::InvalidDate),
            }
        } else {
            Err(DateTagError::WrongTag)
        }
    }

    /// Convert to a date only if Chrono can represent it. No timezone is assumed.
    #[must_use]
    pub fn to_date(self) -> Option<NaiveDate> {
        match self {
            Self::FullDate(date) => Some(date),
            Self::Days(days) => {
                let epoch = NaiveDate::from_ymd_opt(1970, 1, 1)?;
                epoch.checked_add_signed(TimeDelta::try_days(i64::try_from(days).ok()?)?)
            }
        }
    }

    /// Compute numeric days for a representable Gregorian date.
    #[must_use]
    pub fn from_date_as_days(date: NaiveDate) -> Option<Self> {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1)?;
        Some(Self::Days(i128::from(
            date.signed_duration_since(epoch).num_days(),
        )))
    }
}
