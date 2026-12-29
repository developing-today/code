//! RFC 9581 CBOR time tags over the canonical profile (#26564):
//! extended time (tag 1001), duration (tag 1002) and period
//! (tag 1003).
//!
//! The canonical profile ([`crate::canonical_cbor`]) has no tags
//! and no floats, so this module adds exactly one outer tag head
//! (always the two-byte form `0xd9 0x03 0xe9..0xeb`) in front of a
//! canonical-profile body. Everything inside the body keeps the
//! profile's rules: shortest integers, definite lengths, sorted and
//! unique map keys, no trailing bytes.
//!
//! What is supported, from RFC 9581 section 3:
//!
//! - base time key `1` as an integer number of seconds;
//! - one fractional key `-3`, `-6`, `-9`, `-12`, `-15` or `-18`
//!   (milli- to attoseconds), whose value must be below `10^k` so
//!   one instant has one encoding; the fraction always adds to the
//!   seconds, so `-1.5 s` is `{1: -2, -3: 500}`;
//! - timescale keys `-1` (legacy), `-13` and the critical `13`, at
//!   most one of them, with value `0` (UTC) or `1` (TAI);
//! - clock quality keys `-2`, `-4`, `-5` with their byte-size
//!   limits, and uncertainty `-7` / guarantee `-8` as whole seconds
//!   or a nested duration map;
//! - time-zone hints `-10` (elective) and `10` (critical), never
//!   both, and suffix maps `-11` / `11` with text keys and no key
//!   shared between them;
//! - any other negative-integer or text key, kept verbatim in
//!   [`ExtendedTime::extensions`] (elective, so a reader may ignore
//!   it, and a round trip never drops it).
//!
//! What fails closed, with a typed [`TimeTagError`]:
//!
//! - unknown unsigned keys (critical by RFC 9581), including the
//!   base-time alternatives `4` (decimal fraction) and `5`
//!   (bigfloat), which need tags inside the body;
//! - a floating-point base time or uncertainty: the profile has no
//!   floats, so the decoder refuses it before this module looks;
//! - text (experimental) or unregistered timescales, since a
//!   reader that ignored them would misplace the instant;
//! - a period that is not one of the three shapes in RFC 9581
//!   section 5, and any tag other than the one asked for.

use std::fmt;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

/// RFC 9581 tag for extended time.
pub const TAG_EXTENDED_TIME: u64 = 1001;
/// RFC 9581 tag for a duration.
pub const TAG_DURATION: u64 = 1002;
/// RFC 9581 tag for a period.
pub const TAG_PERIOD: u64 = 1003;

/// The fractional keys' decimal exponents, finest last.
const FRACTION_DIGITS: [u8; 6] = [3, 6, 9, 12, 15, 18];

/// A registered timescale (RFC 9581 section 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timescale {
    /// `0`: UTC with the POSIX epoch.
    Utc,
    /// `1`: TAI with the PTP epoch.
    Tai,
}

/// Which key carried the timescale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimescaleKey {
    /// `-1`, the legacy elective key.
    Legacy,
    /// `-13`, the elective key.
    Elective,
    /// `13`, the critical key.
    Critical,
}

/// Whether a key must be understood (`10`, `11`) or may be
/// ignored (`-10`, `-11`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criticality {
    /// The negative, elective key.
    Elective,
    /// The unsigned, critical key.
    Critical,
}

/// A sub-second fraction: `value` units of `10^-digits` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    /// The decimal exponent: 3, 6, 9, 12, 15 or 18.
    pub digits: u8,
    /// The count of units, below `10^digits`.
    pub value: u64,
}

/// An uncertainty or guarantee value: `~time / ~duration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// Whole seconds.
    Seconds(i64),
    /// A detailed duration body (an untagged 1002 map).
    Detailed(Box<ExtendedTime>),
}

/// The body of a tag 1001 (an instant) or tag 1002 (a duration).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtendedTime {
    /// Key `1`: whole seconds (since the epoch for a 1001 instant).
    pub seconds: i64,
    /// One of keys `-3` .. `-18`.
    pub fraction: Option<Fraction>,
    /// One of keys `-1`, `-13`, `13`; absent means UTC.
    pub timescale: Option<(TimescaleKey, Timescale)>,
    /// Key `-2`: PTP clock class.
    pub clock_class: Option<u8>,
    /// Key `-4`: clock accuracy.
    pub clock_accuracy: Option<u8>,
    /// Key `-5`: offset scaled log variance.
    pub offset_scaled_log_variance: Option<u16>,
    /// Key `-7`: expanded uncertainty (k = 2).
    pub uncertainty: Option<Bound>,
    /// Key `-8`: guaranteed maximum deviation.
    pub guarantee: Option<Bound>,
    /// Key `-10` or `10`: the display time-zone hint.
    pub time_zone: Option<(Criticality, String)>,
    /// Key `-11`: elective suffix information, text keys.
    pub suffix: Vec<(String, Value)>,
    /// Key `11`: critical suffix information, text keys.
    pub suffix_critical: Vec<(String, Value)>,
    /// Other negative-integer or text keys, kept verbatim.
    pub extensions: Vec<(Value, Value)>,
}

/// A tag 1003 period: exactly two of start, end and duration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Period {
    /// `[start, end]`.
    StartEnd {
        /// The start instant.
        start: ExtendedTime,
        /// The end instant.
        end: ExtendedTime,
    },
    /// `[start, null, duration]`.
    StartDuration {
        /// The start instant.
        start: ExtendedTime,
        /// The length.
        duration: ExtendedTime,
    },
    /// `[null, end, duration]`.
    EndDuration {
        /// The end instant.
        end: ExtendedTime,
        /// The length.
        duration: ExtendedTime,
    },
}

/// Why a time tag was refused. Never a panic, never a coercion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeTagError {
    /// The body broke the canonical profile (floats land here).
    Cbor(CborError),
    /// The outer tag was not the one asked for (`None`: no tag, or
    /// a tag head not in its two-byte shortest form).
    WrongTag {
        /// The tag the caller asked for.
        expected: u64,
        /// The tag found.
        found: Option<u64>,
    },
    /// A 1001/1002 body that is not a map.
    NotAMap,
    /// No base-time key `1`.
    MissingBaseTime,
    /// Base time as decimal fraction (`4`) or bigfloat (`5`).
    UnsupportedBaseTime {
        /// The key.
        key: u64,
    },
    /// A known key carried a value of the wrong type or size.
    InvalidValue {
        /// The key.
        key: i64,
    },
    /// A fraction at or above `10^k`.
    FractionOutOfRange {
        /// The fractional key.
        key: i64,
    },
    /// More than one fractional key.
    MultipleFractions,
    /// More than one of `-1`, `-13`, `13`.
    MultipleTimescales,
    /// A timescale this reader does not know (unregistered or a
    /// text, experimental one).
    UnknownTimescale,
    /// An unsigned key this reader does not know.
    UnknownCriticalKey {
        /// The key.
        key: u64,
    },
    /// Both `-10` and `10`.
    ConflictingTimeZone,
    /// A key in both `-11` and `11`, or a non-text suffix key.
    InvalidSuffix,
    /// A 1003 body that is not one of the three period shapes.
    InvalidPeriod,
    /// The value cannot be encoded as given (a fraction with an
    /// unsupported exponent, or an extension that uses a key this
    /// module owns).
    NotRepresentable,
}

impl fmt::Display for TimeTagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(e) => write!(f, "time tag body: {e}"),
            Self::WrongTag { expected, found } => match found {
                Some(found) => write!(f, "expected CBOR tag {expected}, found tag {found}"),
                None => write!(
                    f,
                    "expected CBOR tag {expected}, found no two-byte tag head"
                ),
            },
            Self::NotAMap => write!(f, "time tag body is not a map"),
            Self::MissingBaseTime => write!(f, "time tag has no base time (key 1)"),
            Self::UnsupportedBaseTime { key } => {
                write!(
                    f,
                    "base time key {key} needs tags the profile does not carry"
                )
            }
            Self::InvalidValue { key } => write!(f, "time tag key {key} has an invalid value"),
            Self::FractionOutOfRange { key } => {
                write!(f, "fractional key {key} is not below one second")
            }
            Self::MultipleFractions => write!(f, "more than one fractional key"),
            Self::MultipleTimescales => write!(f, "more than one timescale key"),
            Self::UnknownTimescale => write!(f, "unknown or experimental timescale"),
            Self::UnknownCriticalKey { key } => write!(f, "unknown critical time tag key {key}"),
            Self::ConflictingTimeZone => write!(f, "both elective and critical time zone"),
            Self::InvalidSuffix => write!(f, "invalid or overlapping suffix information"),
            Self::InvalidPeriod => {
                write!(f, "period is not start+end, start+duration or end+duration")
            }
            Self::NotRepresentable => write!(f, "time value cannot be encoded as given"),
        }
    }
}

impl std::error::Error for TimeTagError {}

impl From<CborError> for TimeTagError {
    fn from(e: CborError) -> Self {
        Self::Cbor(e)
    }
}

fn tag_head(tag: u64) -> [u8; 3] {
    // Tags 1001..=1003 all need the two-byte argument form.
    let [hi, lo] = u16::try_from(tag).unwrap_or(0).to_be_bytes();
    [0xd9, hi, lo]
}

fn strip_tag(bytes: &[u8], expected: u64) -> Result<&[u8], TimeTagError> {
    let found = match bytes {
        [0xd9, hi, lo, ..] => Some(u64::from(u16::from_be_bytes([*hi, *lo]))),
        _ => None,
    };
    if found != Some(expected) {
        return Err(TimeTagError::WrongTag { expected, found });
    }
    Ok(bytes.get(3..).unwrap_or_default())
}

fn int_of(value: &Value) -> Option<i64> {
    match value {
        Value::UInt(n) => i64::try_from(*n).ok(),
        Value::Int(n) => Some(*n),
        _ => None,
    }
}

fn int_value(n: i64) -> Value {
    u64::try_from(n).map_or(Value::Int(n), Value::UInt)
}

const fn uint_at_most(value: &Value, max: u64, key: i64) -> Result<u64, TimeTagError> {
    match value {
        Value::UInt(n) if *n <= max => Ok(*n),
        _ => Err(TimeTagError::InvalidValue { key }),
    }
}

const fn timescale_of(value: &Value) -> Result<Timescale, TimeTagError> {
    match value {
        Value::UInt(0) => Ok(Timescale::Utc),
        Value::UInt(1) => Ok(Timescale::Tai),
        _ => Err(TimeTagError::UnknownTimescale),
    }
}

fn suffix_of(value: &Value, key: i64) -> Result<Vec<(String, Value)>, TimeTagError> {
    let Value::Map(entries) = value else {
        return Err(TimeTagError::InvalidValue { key });
    };
    entries
        .iter()
        .map(|(k, v)| match k {
            Value::Text(text) => Ok((text.clone(), v.clone())),
            _ => Err(TimeTagError::InvalidSuffix),
        })
        .collect()
}

fn bound_of(value: &Value, key: i64) -> Result<Bound, TimeTagError> {
    match value {
        Value::Map(_) => Ok(Bound::Detailed(Box::new(ExtendedTime::from_value(value)?))),
        other => int_of(other)
            .map(Bound::Seconds)
            .ok_or(TimeTagError::InvalidValue { key }),
    }
}

fn bound_value(bound: &Bound) -> Value {
    match bound {
        Bound::Seconds(n) => int_value(*n),
        Bound::Detailed(body) => body.to_value(),
    }
}

/// The keys this module interprets; an extension may not reuse one.
const fn is_known_key(key: i64) -> bool {
    matches!(
        key,
        -1 | -2 | -3 | -4 | -5 | -6 | -7 | -8 | -9 | -10 | -11 | -12 | -13 | -15 | -18
    )
}

impl ExtendedTime {
    /// Whole seconds with no fraction or annotations.
    #[must_use]
    pub fn from_seconds(seconds: i64) -> Self {
        Self {
            seconds,
            ..Self::default()
        }
    }

    /// Nanoseconds from the epoch (or nanoseconds of length), as a
    /// microsecond- or nanosecond-precision body: nanosecond `-9`
    /// when the value is not a whole number of microseconds, `-6`
    /// when it is not a whole number of milliseconds, and so on.
    #[must_use]
    pub fn from_nanos(nanos: i128) -> Self {
        let seconds = nanos.div_euclid(1_000_000_000);
        let rem = u64::try_from(nanos.rem_euclid(1_000_000_000)).unwrap_or(0);
        let fraction = if rem == 0 {
            None
        } else if rem % 1_000_000 == 0 {
            Some(Fraction {
                digits: 3,
                value: rem / 1_000_000,
            })
        } else if rem % 1_000 == 0 {
            Some(Fraction {
                digits: 6,
                value: rem / 1_000,
            })
        } else {
            Some(Fraction {
                digits: 9,
                value: rem,
            })
        };
        Self {
            seconds: i64::try_from(seconds).unwrap_or(if seconds < 0 {
                i64::MIN
            } else {
                i64::MAX
            }),
            fraction,
            ..Self::default()
        }
    }

    /// The value in nanoseconds; finer fractions are floored. The
    /// timescale is the caller's to apply.
    #[must_use]
    pub fn total_nanos(&self) -> i128 {
        let whole = i128::from(self.seconds) * 1_000_000_000;
        let Some(fraction) = self.fraction else {
            return whole;
        };
        let value = i128::from(fraction.value);
        let nanos = match fraction.digits {
            3 => value * 1_000_000,
            6 => value * 1_000,
            9 => value,
            12 => value / 1_000,
            15 => value / 1_000_000,
            _ => value / 1_000_000_000,
        };
        whole + nanos
    }

    /// The untagged body as a canonical-profile map.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut entries = vec![(Value::UInt(1), int_value(self.seconds))];
        if let Some(fraction) = self.fraction {
            entries.push((
                Value::Int(-i64::from(fraction.digits)),
                Value::UInt(fraction.value),
            ));
        }
        if let Some((key, scale)) = self.timescale {
            let key = match key {
                TimescaleKey::Legacy => Value::Int(-1),
                TimescaleKey::Elective => Value::Int(-13),
                TimescaleKey::Critical => Value::UInt(13),
            };
            let scale = Value::UInt(match scale {
                Timescale::Utc => 0,
                Timescale::Tai => 1,
            });
            entries.push((key, scale));
        }
        if let Some(class) = self.clock_class {
            entries.push((Value::Int(-2), Value::UInt(u64::from(class))));
        }
        if let Some(accuracy) = self.clock_accuracy {
            entries.push((Value::Int(-4), Value::UInt(u64::from(accuracy))));
        }
        if let Some(variance) = self.offset_scaled_log_variance {
            entries.push((Value::Int(-5), Value::UInt(u64::from(variance))));
        }
        if let Some(bound) = &self.uncertainty {
            entries.push((Value::Int(-7), bound_value(bound)));
        }
        if let Some(bound) = &self.guarantee {
            entries.push((Value::Int(-8), bound_value(bound)));
        }
        if let Some((criticality, zone)) = &self.time_zone {
            let key = match criticality {
                Criticality::Elective => Value::Int(-10),
                Criticality::Critical => Value::UInt(10),
            };
            entries.push((key, Value::Text(zone.clone())));
        }
        let suffix_map = |suffix: &[(String, Value)]| {
            Value::Map(
                suffix
                    .iter()
                    .map(|(k, v)| (Value::Text(k.clone()), v.clone()))
                    .collect(),
            )
        };
        if !self.suffix.is_empty() {
            entries.push((Value::Int(-11), suffix_map(&self.suffix)));
        }
        if !self.suffix_critical.is_empty() {
            entries.push((Value::UInt(11), suffix_map(&self.suffix_critical)));
        }
        entries.extend(self.extensions.iter().cloned());
        Value::Map(entries)
    }

    /// Read an untagged 1001/1002 body.
    ///
    /// # Errors
    ///
    /// Any [`TimeTagError`] rule in the module docs.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn from_value(value: &Value) -> Result<Self, TimeTagError> {
        let Value::Map(entries) = value else {
            return Err(TimeTagError::NotAMap);
        };
        let mut out = Self::default();
        let mut seconds = None;
        for (key, val) in entries {
            match key {
                Value::UInt(1) => {
                    seconds = Some(int_of(val).ok_or(TimeTagError::InvalidValue { key: 1 })?);
                }
                Value::UInt(key @ (4 | 5)) => {
                    return Err(TimeTagError::UnsupportedBaseTime { key: *key });
                }
                Value::UInt(10) => out.set_time_zone(Criticality::Critical, val, 10)?,
                Value::UInt(11) => out.suffix_critical = suffix_of(val, 11)?,
                Value::UInt(13) => out.set_timescale(TimescaleKey::Critical, val)?,
                Value::UInt(key) => return Err(TimeTagError::UnknownCriticalKey { key: *key }),
                Value::Int(-1) => out.set_timescale(TimescaleKey::Legacy, val)?,
                Value::Int(-13) => out.set_timescale(TimescaleKey::Elective, val)?,
                Value::Int(-2) => out.clock_class = Some(u8_of(val, -2)?),
                Value::Int(-4) => out.clock_accuracy = Some(u8_of(val, -4)?),
                Value::Int(-5) => {
                    let n = uint_at_most(val, u64::from(u16::MAX), -5)?;
                    out.offset_scaled_log_variance =
                        Some(u16::try_from(n).map_err(|_| TimeTagError::InvalidValue { key: -5 })?);
                }
                Value::Int(-7) => out.uncertainty = Some(bound_of(val, -7)?),
                Value::Int(-8) => out.guarantee = Some(bound_of(val, -8)?),
                Value::Int(-10) => out.set_time_zone(Criticality::Elective, val, -10)?,
                Value::Int(-11) => out.suffix = suffix_of(val, -11)?,
                Value::Int(key @ (-3 | -6 | -9 | -12 | -15 | -18)) => {
                    out.set_fraction(*key, val)?;
                }
                _ => out.extensions.push((key.clone(), val.clone())),
            }
        }
        out.seconds = seconds.ok_or(TimeTagError::MissingBaseTime)?;
        if out
            .suffix
            .iter()
            .any(|(k, _)| out.suffix_critical.iter().any(|(c, _)| c == k))
        {
            return Err(TimeTagError::InvalidSuffix);
        }
        Ok(out)
    }

    fn set_timescale(&mut self, key: TimescaleKey, value: &Value) -> Result<(), TimeTagError> {
        if self.timescale.is_some() {
            return Err(TimeTagError::MultipleTimescales);
        }
        self.timescale = Some((key, timescale_of(value)?));
        Ok(())
    }

    fn set_time_zone(
        &mut self,
        criticality: Criticality,
        value: &Value,
        key: i64,
    ) -> Result<(), TimeTagError> {
        if self.time_zone.is_some() {
            return Err(TimeTagError::ConflictingTimeZone);
        }
        let Value::Text(zone) = value else {
            return Err(TimeTagError::InvalidValue { key });
        };
        self.time_zone = Some((criticality, zone.clone()));
        Ok(())
    }

    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    fn set_fraction(&mut self, key: i64, value: &Value) -> Result<(), TimeTagError> {
        if self.fraction.is_some() {
            return Err(TimeTagError::MultipleFractions);
        }
        let digits = u8::try_from(-key).map_err(|_| TimeTagError::InvalidValue { key })?;
        let Value::UInt(n) = value else {
            return Err(TimeTagError::InvalidValue { key });
        };
        if *n >= 10u64.pow(u32::from(digits)) {
            return Err(TimeTagError::FractionOutOfRange { key });
        }
        self.fraction = Some(Fraction { digits, value: *n });
        Ok(())
    }

    /// The struct-level rules a round trip cannot see: a fraction
    /// with an exponent RFC 9581 does not define, or an extension
    /// on a key this module owns, would come back as a different
    /// field with the same bytes.
    fn check_representable(&self) -> Result<(), TimeTagError> {
        if self
            .fraction
            .is_some_and(|f| !FRACTION_DIGITS.contains(&f.digits))
        {
            return Err(TimeTagError::NotRepresentable);
        }
        let reserved = self.extensions.iter().any(|(k, _)| match k {
            Value::Int(n) => *n >= 0 || is_known_key(*n),
            Value::Text(_) => false,
            _ => true,
        });
        if reserved {
            return Err(TimeTagError::NotRepresentable);
        }
        for bound in [&self.uncertainty, &self.guarantee].into_iter().flatten() {
            if let Bound::Detailed(body) = bound {
                body.check_representable()?;
            }
        }
        Ok(())
    }

    fn encode_with(&self, tag: u64) -> Result<Vec<u8>, TimeTagError> {
        self.check_representable()?;
        let body = encode_canonical(&self.to_value())?;
        let mut out = tag_head(tag).to_vec();
        out.extend_from_slice(&body);
        // The encoder never emits what the decoder refuses: run the
        // whole set of body rules on the bytes it made, and refuse a
        // value whose meaning would change on the way back (compared
        // canonically, so entry order in the struct is free).
        let back = Self::decode_with(&out, tag)?;
        if encode_canonical(&back.to_value())? != body {
            return Err(TimeTagError::NotRepresentable);
        }
        Ok(out)
    }

    fn decode_with(bytes: &[u8], tag: u64) -> Result<Self, TimeTagError> {
        Self::from_value(&decode_canonical(strip_tag(bytes, tag)?)?)
    }

    /// Encode as a tag 1001 extended time.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] when the value breaks a body rule.
    pub fn encode_time(&self) -> Result<Vec<u8>, TimeTagError> {
        self.encode_with(TAG_EXTENDED_TIME)
    }

    /// Decode a tag 1001 extended time.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] for another tag or a refused body.
    pub fn decode_time(bytes: &[u8]) -> Result<Self, TimeTagError> {
        Self::decode_with(bytes, TAG_EXTENDED_TIME)
    }

    /// Encode as a tag 1002 duration.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] when the value breaks a body rule.
    pub fn encode_duration(&self) -> Result<Vec<u8>, TimeTagError> {
        self.encode_with(TAG_DURATION)
    }

    /// Decode a tag 1002 duration.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] for another tag or a refused body.
    pub fn decode_duration(bytes: &[u8]) -> Result<Self, TimeTagError> {
        Self::decode_with(bytes, TAG_DURATION)
    }
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn u8_of(value: &Value, key: i64) -> Result<u8, TimeTagError> {
    let n = uint_at_most(value, u64::from(u8::MAX), key)?;
    u8::try_from(n).map_err(|_| TimeTagError::InvalidValue { key })
}

impl Period {
    /// The untagged body as a canonical-profile array.
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self {
            Self::StartEnd { start, end } => Value::Array(vec![start.to_value(), end.to_value()]),
            Self::StartDuration { start, duration } => {
                Value::Array(vec![start.to_value(), Value::Null, duration.to_value()])
            }
            Self::EndDuration { end, duration } => {
                Value::Array(vec![Value::Null, end.to_value(), duration.to_value()])
            }
        }
    }

    /// Read an untagged 1003 body.
    ///
    /// # Errors
    ///
    /// [`TimeTagError::InvalidPeriod`] for any other shape, or the
    /// element's own error.
    pub fn from_value(value: &Value) -> Result<Self, TimeTagError> {
        let Value::Array(items) = value else {
            return Err(TimeTagError::InvalidPeriod);
        };
        match items.as_slice() {
            [start @ Value::Map(_), end @ Value::Map(_)] => Ok(Self::StartEnd {
                start: ExtendedTime::from_value(start)?,
                end: ExtendedTime::from_value(end)?,
            }),
            [start @ Value::Map(_), Value::Null, duration @ Value::Map(_)] => {
                Ok(Self::StartDuration {
                    start: ExtendedTime::from_value(start)?,
                    duration: ExtendedTime::from_value(duration)?,
                })
            }
            [Value::Null, end @ Value::Map(_), duration @ Value::Map(_)] => Ok(Self::EndDuration {
                end: ExtendedTime::from_value(end)?,
                duration: ExtendedTime::from_value(duration)?,
            }),
            _ => Err(TimeTagError::InvalidPeriod),
        }
    }

    /// Encode as a tag 1003 period.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] when an element breaks a body rule.
    pub fn encode(&self) -> Result<Vec<u8>, TimeTagError> {
        let (first, second) = match self {
            Self::StartEnd { start, end } => (start, end),
            Self::StartDuration { start, duration } => (start, duration),
            Self::EndDuration { end, duration } => (end, duration),
        };
        first.check_representable()?;
        second.check_representable()?;
        let body = encode_canonical(&self.to_value())?;
        let mut out = tag_head(TAG_PERIOD).to_vec();
        out.extend_from_slice(&body);
        let back = Self::decode(&out)?;
        if encode_canonical(&back.to_value())? != body {
            return Err(TimeTagError::NotRepresentable);
        }
        Ok(out)
    }

    /// Decode a tag 1003 period.
    ///
    /// # Errors
    ///
    /// [`TimeTagError`] for another tag or a refused body.
    pub fn decode(bytes: &[u8]) -> Result<Self, TimeTagError> {
        Self::from_value(&decode_canonical(strip_tag(bytes, TAG_PERIOD)?)?)
    }
}
