//! ABI.md boundary audit (Run 251, `2027-01-01T16:11:25Z` / `2027-01-01T10:11:25-0600`).
//!
//! This Rust spec-table test exercises `id_core::cbor_time` purely on the native
//! host side and does not export or call any Wasm32 guest symbols (`plaza_*` in
//! `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Spec-derived test table: RFC 9581 CBOR time tags 1001-1003 (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/cbor_time.rs` (#26564).
//!
//! - Outer tag heads use the canonical two-byte form:
//!   - Tag 1001 (`TAG_EXTENDED_TIME`): `[0xd9, 0x03, 0xe9]`
//!   - Tag 1002 (`TAG_DURATION`): `[0xd9, 0x03, 0xea]`
//!   - Tag 1003 (`TAG_PERIOD`): `[0xd9, 0x03, 0xeb]`
//! - Fractional keys `-3`, `-6`, `-9`, `-12`, `-15`, `-18` always add to key `1`
//!   (seconds), so `-1.5 s` is `{1: -2, -3: 500}`.
//! - `from_nanos` selects the coarsest exact decimal precision among `None`,
//!   `-3` (ms), `-6` (us), and `-9` (ns); `total_nanos` floors finer fractions.
//! - Unknown unsigned keys (critical), decimal/bigfloat base times (`4`/`5`),
//!   out-of-range or duplicate fractions, duplicate or unknown timescales,
//!   conflicting time-zone hints (`-10` + `10`), overlapping suffix keys
//!   (`-11` + `11`), and non-RFC-9581 period shapes all fail closed with a
//!   typed `TimeTagError`.
//!
//! Coverage statement: covers `from_nanos`/`total_nanos`, tag headers and
//! roundtrips for 1001/1002/1003, cross-tag refusal, all `ExtendedTime`
//! fail-closed `TimeTagError` variants, and invalid `Period` shapes. Does not
//! cover CBOR low-level canonical-profile fuzzing (covered in
//! `spec_table_canonical_cbor.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::Value;
use id_core::cbor_time::{
    ExtendedTime, Fraction, Period, TAG_DURATION, TAG_EXTENDED_TIME, TAG_PERIOD, TimeTagError,
};

#[test]
fn cbor_time_from_nanos_and_total_nanos_table() {
    let rows: &[(i128, i64, Option<Fraction>, &str)] = &[
        (0, 0, None, "epoch zero"),
        (1_000_000_000, 1, None, "exact whole second"),
        (
            1_500_000_000,
            1,
            Some(Fraction {
                digits: 3,
                value: 500,
            }),
            "millisecond precision",
        ),
        (
            1_000_500_000,
            1,
            Some(Fraction {
                digits: 6,
                value: 500,
            }),
            "microsecond precision",
        ),
        (
            1_000_000_005,
            1,
            Some(Fraction {
                digits: 9,
                value: 5,
            }),
            "nanosecond precision",
        ),
        (
            -1_500_000_000,
            -2,
            Some(Fraction {
                digits: 3,
                value: 500,
            }),
            "negative instant uses additive positive fraction (-2 + 0.5)",
        ),
    ];

    for &(nanos, exp_secs, exp_frac, note) in rows {
        let t = ExtendedTime::from_nanos(nanos);
        assert_eq!(t.seconds, exp_secs, "{note}: seconds");
        assert_eq!(t.fraction, exp_frac, "{note}: fraction");
        assert_eq!(t.total_nanos(), nanos, "{note}: total_nanos roundtrip");
    }

    // Sub-nanosecond picosecond fraction floors in total_nanos().
    let mut pico = ExtendedTime::from_seconds(10);
    pico.fraction = Some(Fraction {
        digits: 12,
        value: 1_999,
    });
    assert_eq!(pico.total_nanos(), 10_000_000_001);
}

#[test]
fn cbor_time_tag_headers_and_roundtrip_table() {
    let instant = ExtendedTime::from_nanos(1_700_000_000_250_000_000);
    let time_bytes = instant.encode_time().expect("encode tag 1001");
    assert_eq!(&time_bytes[..3], &[0xd9, 0x03, 0xe9]);
    assert_eq!(ExtendedTime::decode_time(&time_bytes), Ok(instant.clone()));

    let dur = ExtendedTime::from_seconds(60);
    let dur_bytes = dur.encode_duration().expect("encode tag 1002");
    assert_eq!(&dur_bytes[..3], &[0xd9, 0x03, 0xea]);
    assert_eq!(ExtendedTime::decode_duration(&dur_bytes), Ok(dur.clone()));

    // Cross-tag refusal: decoding tag 1002 bytes as tag 1001 fails closed.
    assert_eq!(
        ExtendedTime::decode_time(&dur_bytes),
        Err(TimeTagError::WrongTag {
            expected: TAG_EXTENDED_TIME,
            found: Some(TAG_DURATION),
        })
    );
    assert_eq!(
        ExtendedTime::decode_duration(&time_bytes),
        Err(TimeTagError::WrongTag {
            expected: TAG_DURATION,
            found: Some(TAG_EXTENDED_TIME),
        })
    );
    assert_eq!(
        Period::decode(&time_bytes),
        Err(TimeTagError::WrongTag {
            expected: TAG_PERIOD,
            found: Some(TAG_EXTENDED_TIME),
        })
    );

    let end = ExtendedTime::from_seconds(1_700_000_060);
    let periods = [
        Period::StartEnd {
            start: instant.clone(),
            end: end.clone(),
        },
        Period::StartDuration {
            start: instant,
            duration: dur.clone(),
        },
        Period::EndDuration { end, duration: dur },
    ];
    for period in periods {
        let encoded = period.encode().expect("encode tag 1003");
        assert_eq!(&encoded[..3], &[0xd9, 0x03, 0xeb]);
        assert_eq!(Period::decode(&encoded), Ok(period));
    }
}

#[test]
fn cbor_time_fail_closed_error_table() {
    let cases: &[(&str, Value, TimeTagError)] = &[
        ("non-map body", Value::Array(vec![]), TimeTagError::NotAMap),
        (
            "missing base time key 1",
            Value::Map(vec![]),
            TimeTagError::MissingBaseTime,
        ),
        (
            "unsupported decimal fraction base time key 4",
            Value::Map(vec![(Value::UInt(4), Value::UInt(0))]),
            TimeTagError::UnsupportedBaseTime { key: 4 },
        ),
        (
            "unsupported bigfloat base time key 5",
            Value::Map(vec![(Value::UInt(5), Value::UInt(0))]),
            TimeTagError::UnsupportedBaseTime { key: 5 },
        ),
        (
            "unknown unsigned critical key 99",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::UInt(99), Value::UInt(1)),
            ]),
            TimeTagError::UnknownCriticalKey { key: 99 },
        ),
        (
            "millisecond fraction out of range (1000 >= 10^3)",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::Int(-3), Value::UInt(1000)),
            ]),
            TimeTagError::FractionOutOfRange { key: -3 },
        ),
        (
            "multiple fractional keys (-3 and -6)",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::Int(-3), Value::UInt(1)),
                (Value::Int(-6), Value::UInt(1)),
            ]),
            TimeTagError::MultipleFractions,
        ),
        (
            "multiple timescale keys (-1 and 13)",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::Int(-1), Value::UInt(0)),
                (Value::UInt(13), Value::UInt(1)),
            ]),
            TimeTagError::MultipleTimescales,
        ),
        (
            "unregistered timescale value 2",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::Int(-13), Value::UInt(2)),
            ]),
            TimeTagError::UnknownTimescale,
        ),
        (
            "conflicting elective (-10) and critical (10) time zone",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (Value::Int(-10), Value::Text("UTC".to_string())),
                (Value::UInt(10), Value::Text("UTC".to_string())),
            ]),
            TimeTagError::ConflictingTimeZone,
        ),
        (
            "overlapping suffix key between -11 and 11",
            Value::Map(vec![
                (Value::UInt(1), Value::UInt(0)),
                (
                    Value::Int(-11),
                    Value::Map(vec![(Value::Text("cal".to_string()), Value::UInt(1))]),
                ),
                (
                    Value::UInt(11),
                    Value::Map(vec![(Value::Text("cal".to_string()), Value::UInt(2))]),
                ),
            ]),
            TimeTagError::InvalidSuffix,
        ),
    ];

    for (note, val, expected) in cases {
        assert_eq!(
            ExtendedTime::from_value(val),
            Err(expected.clone()),
            "{note}"
        );
    }
}

#[test]
fn cbor_time_invalid_period_shapes_table() {
    let t = ExtendedTime::from_seconds(100).to_value();
    let invalid: &[(&str, Value)] = &[
        ("non-array", Value::Map(vec![])),
        ("empty array", Value::Array(vec![])),
        ("1-element array", Value::Array(vec![t.clone()])),
        (
            "all three non-null",
            Value::Array(vec![t.clone(), t.clone(), t.clone()]),
        ),
        (
            "both start and end null",
            Value::Array(vec![Value::Null, Value::Null, t.clone()]),
        ),
        (
            "4-element array",
            Value::Array(vec![t.clone(), t.clone(), t.clone(), t]),
        ),
    ];

    for (note, val) in invalid {
        assert_eq!(
            Period::from_value(val),
            Err(TimeTagError::InvalidPeriod),
            "{note}"
        );
    }
}
