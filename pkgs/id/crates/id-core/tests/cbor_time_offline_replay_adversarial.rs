//! Defensive offline-replay adversarial tests for `id_core::cbor_time` (#26564).
//!
//! Covers non-canonical tag-head and trailing-byte rejection, cross-tag
//! confusion, duplicate-timescale/timezone/suffix conflict rejection,
//! Euclidean negative-epoch nanosecond determinism and fraction bounds,
//! nested `Bound::Detailed` validation, `Period` shape enforcement, and
//! canonical key-order invariance.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::cbor_time::{
    Bound, Criticality, ExtendedTime, Fraction, Period, TAG_DURATION, TAG_EXTENDED_TIME,
    TAG_PERIOD, TimeTagError, Timescale, TimescaleKey,
};

#[test]
fn offline_replay_noncanonical_tag_heads_cross_tag_and_trailing_bytes_fail_closed() {
    let instant = ExtendedTime::from_seconds(1_700_000_000);
    let encoded_time = instant.encode_time().unwrap();
    let encoded_duration = instant.encode_duration().unwrap();
    let period = Period::StartDuration {
        start: ExtendedTime::from_seconds(1_700_000_000),
        duration: ExtendedTime::from_seconds(60),
    };
    let encoded_period = period.encode().unwrap();

    // Cross-tag substitution must fail closed with WrongTag.
    assert_eq!(
        ExtendedTime::decode_time(&encoded_duration),
        Err(TimeTagError::WrongTag {
            expected: TAG_EXTENDED_TIME,
            found: Some(TAG_DURATION),
        })
    );
    assert_eq!(
        ExtendedTime::decode_duration(&encoded_time),
        Err(TimeTagError::WrongTag {
            expected: TAG_DURATION,
            found: Some(TAG_EXTENDED_TIME),
        })
    );
    assert_eq!(
        Period::decode(&encoded_time),
        Err(TimeTagError::WrongTag {
            expected: TAG_PERIOD,
            found: Some(TAG_EXTENDED_TIME),
        })
    );
    assert_eq!(
        ExtendedTime::decode_time(&encoded_period),
        Err(TimeTagError::WrongTag {
            expected: TAG_EXTENDED_TIME,
            found: Some(TAG_PERIOD),
        })
    );

    // Overlong 4-byte CBOR tag head (0xda 0x00 0x00 0x03 0xe9) for tag 1001
    // must be rejected because canonical profile requires shortest 2-byte head.
    let body = &encoded_time[3..];
    let mut overlong_4byte = vec![0xda, 0x00, 0x00, 0x03, 0xe9];
    overlong_4byte.extend_from_slice(body);
    assert_eq!(
        ExtendedTime::decode_time(&overlong_4byte),
        Err(TimeTagError::WrongTag {
            expected: TAG_EXTENDED_TIME,
            found: None,
        })
    );

    // Empty and truncated tag headers must fail closed without panicking.
    for short in [&[][..], &[0xd9][..], &[0xd9, 0x03][..]] {
        assert_eq!(
            ExtendedTime::decode_time(short),
            Err(TimeTagError::WrongTag {
                expected: TAG_EXTENDED_TIME,
                found: None,
            })
        );
    }

    // Trailing bytes appended to a valid canonical time tag must fail closed.
    let mut with_trailing = encoded_time.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        ExtendedTime::decode_time(&with_trailing),
        Err(TimeTagError::Cbor(_))
    ));
}

#[test]
fn offline_replay_negative_epoch_nanos_and_subsecond_fraction_boundaries() {
    // -1.5 s must encode as seconds = -2, fraction = +500 ms (Euclidean floor).
    let neg_half = ExtendedTime::from_nanos(-1_500_000_000);
    assert_eq!(neg_half.seconds, -2);
    assert_eq!(
        neg_half.fraction,
        Some(Fraction {
            digits: 3,
            value: 500,
        })
    );
    assert_eq!(neg_half.total_nanos(), -1_500_000_000);

    let wire = neg_half.encode_time().unwrap();
    let decoded = ExtendedTime::decode_time(&wire).unwrap();
    assert_eq!(decoded, neg_half);
    assert_eq!(decoded.encode_time().unwrap(), wire);

    // Sub-nanosecond fractions (pico/femto/atto) floor in total_nanos() while
    // preserving exact canonical representation on round-trip.
    let atto = ExtendedTime {
        seconds: 42,
        fraction: Some(Fraction {
            digits: 18,
            value: 999_999_999_999_999_999,
        }),
        ..ExtendedTime::default()
    };
    let atto_wire = atto.encode_time().unwrap();
    let atto_back = ExtendedTime::decode_time(&atto_wire).unwrap();
    assert_eq!(atto_back, atto);
    assert_eq!(atto_back.total_nanos(), 42_999_999_999);

    // Fraction equal to 10^k must fail closed with FractionOutOfRange.
    let oob_ms = Value::Map(vec![
        (Value::UInt(1), Value::UInt(10)),
        (Value::Int(-3), Value::UInt(1_000)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&oob_ms),
        Err(TimeTagError::FractionOutOfRange { key: -3 })
    );

    let oob_as = Value::Map(vec![
        (Value::UInt(1), Value::UInt(10)),
        (Value::Int(-18), Value::UInt(1_000_000_000_000_000_000)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&oob_as),
        Err(TimeTagError::FractionOutOfRange { key: -18 })
    );

    // Two fractional keys in one map must fail closed with MultipleFractions.
    let dup_frac = Value::Map(vec![
        (Value::UInt(1), Value::UInt(10)),
        (Value::Int(-3), Value::UInt(1)),
        (Value::Int(-6), Value::UInt(1)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&dup_frac),
        Err(TimeTagError::MultipleFractions)
    );
}

#[test]
fn offline_replay_timescale_timezone_and_suffix_conflicts_fail_closed() {
    // Conflicting timescale keys (-1 and 13) must fail closed.
    let dup_timescale = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (Value::Int(-1), Value::UInt(0)),
        (Value::UInt(13), Value::UInt(1)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&dup_timescale),
        Err(TimeTagError::MultipleTimescales)
    );

    // Unregistered integer or experimental text timescale must fail closed.
    let unknown_int_scale = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (Value::Int(-13), Value::UInt(2)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&unknown_int_scale),
        Err(TimeTagError::UnknownTimescale)
    );
    let text_scale = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (Value::UInt(13), Value::Text("tai-exp".to_owned())),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&text_scale),
        Err(TimeTagError::UnknownTimescale)
    );

    // Both elective (-10) and critical (10) time zones must fail closed.
    let conflict_tz = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (Value::Int(-10), Value::Text("America/Chicago".to_owned())),
        (Value::UInt(10), Value::Text("UTC".to_owned())),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&conflict_tz),
        Err(TimeTagError::ConflictingTimeZone)
    );

    // Shared key between elective (-11) and critical (11) suffix maps must fail closed.
    let overlap_suffix = ExtendedTime {
        seconds: 100,
        suffix: vec![("u-ca".to_owned(), Value::Text("iso8601".to_owned()))],
        suffix_critical: vec![("u-ca".to_owned(), Value::Text("gregory".to_owned()))],
        ..ExtendedTime::default()
    };
    assert_eq!(
        overlap_suffix.encode_time(),
        Err(TimeTagError::InvalidSuffix)
    );

    // Non-text key inside a suffix map must fail closed with InvalidSuffix.
    let bad_suffix_key = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (
            Value::Int(-11),
            Value::Map(vec![(Value::UInt(7), Value::Text("v".to_owned()))]),
        ),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&bad_suffix_key),
        Err(TimeTagError::InvalidSuffix)
    );

    // Unknown unsigned critical keys and unsupported base-time keys (4, 5) fail closed.
    for key in [4_u64, 5_u64] {
        let map = Value::Map(vec![(Value::UInt(key), Value::UInt(1))]);
        assert_eq!(
            ExtendedTime::from_value(&map),
            Err(TimeTagError::UnsupportedBaseTime { key })
        );
    }
    let unknown_crit = Value::Map(vec![
        (Value::UInt(1), Value::UInt(100)),
        (Value::UInt(99), Value::UInt(1)),
    ]);
    assert_eq!(
        ExtendedTime::from_value(&unknown_crit),
        Err(TimeTagError::UnknownCriticalKey { key: 99 })
    );
}

#[test]
fn offline_replay_nested_bound_detailed_and_period_shapes_fail_closed() {
    // Nested Bound::Detailed with an invalid fraction exponent or reserved extension
    // key must be rejected by the encoder before emitting bytes.
    let bad_nested_frac = ExtendedTime {
        seconds: 1_000,
        uncertainty: Some(Bound::Detailed(Box::new(ExtendedTime {
            seconds: 0,
            fraction: Some(Fraction {
                digits: 4,
                value: 1,
            }),
            ..ExtendedTime::default()
        }))),
        ..ExtendedTime::default()
    };
    assert_eq!(
        bad_nested_frac.encode_time(),
        Err(TimeTagError::NotRepresentable)
    );

    let bad_nested_ext = ExtendedTime {
        seconds: 1_000,
        guarantee: Some(Bound::Detailed(Box::new(ExtendedTime {
            seconds: 1,
            extensions: vec![(Value::Int(-2), Value::UInt(1))],
            ..ExtendedTime::default()
        }))),
        ..ExtendedTime::default()
    };
    assert_eq!(
        bad_nested_ext.encode_time(),
        Err(TimeTagError::NotRepresentable)
    );

    // Valid nested Detailed uncertainty and guarantee round-trip canonically.
    let valid_nested = ExtendedTime {
        seconds: 1_700_000_000,
        timescale: Some((TimescaleKey::Critical, Timescale::Tai)),
        uncertainty: Some(Bound::Detailed(Box::new(ExtendedTime::from_nanos(500_000)))),
        guarantee: Some(Bound::Seconds(2)),
        time_zone: Some((Criticality::Elective, "America/Chicago".to_owned())),
        ..ExtendedTime::default()
    };
    let wire = valid_nested.encode_time().unwrap();
    assert_eq!(ExtendedTime::decode_time(&wire).unwrap(), valid_nested);

    // Invalid Period shapes must fail closed with InvalidPeriod.
    let valid_map = ExtendedTime::from_seconds(10).to_value();
    let bad_periods = [
        Value::Map(vec![]),
        Value::Array(vec![]),
        Value::Array(vec![valid_map.clone()]),
        Value::Array(vec![Value::Null, Value::Null]),
        Value::Array(vec![Value::Null, Value::Null, valid_map.clone()]),
        Value::Array(vec![valid_map.clone(), valid_map.clone(), valid_map]),
    ];
    for shape in &bad_periods {
        assert_eq!(Period::from_value(shape), Err(TimeTagError::InvalidPeriod));
    }

    // All three valid Period shapes round-trip deterministically.
    let shapes = [
        Period::StartEnd {
            start: ExtendedTime::from_seconds(100),
            end: ExtendedTime::from_seconds(200),
        },
        Period::StartDuration {
            start: ExtendedTime::from_seconds(100),
            duration: ExtendedTime::from_seconds(100),
        },
        Period::EndDuration {
            end: ExtendedTime::from_seconds(200),
            duration: ExtendedTime::from_seconds(100),
        },
    ];
    for p in &shapes {
        let bytes = p.encode().unwrap();
        assert_eq!(Period::decode(&bytes).unwrap(), *p);
    }
}

#[test]
fn offline_replay_extension_and_suffix_key_order_canonicalizes_deterministically() {
    // Reversed insertion order in extensions and suffix maps must yield
    // byte-identical canonical CBOR encodings for deterministic replay hashing.
    let first = ExtendedTime {
        seconds: 500,
        suffix: vec![
            ("b-key".to_owned(), Value::UInt(2)),
            ("a-key".to_owned(), Value::UInt(1)),
        ],
        extensions: vec![
            (Value::Text("z-ext".to_owned()), Value::UInt(9)),
            (Value::Int(-99), Value::Text("neg".to_owned())),
            (Value::Text("a-ext".to_owned()), Value::UInt(1)),
        ],
        ..ExtendedTime::default()
    };
    let second = ExtendedTime {
        seconds: 500,
        suffix: vec![
            ("a-key".to_owned(), Value::UInt(1)),
            ("b-key".to_owned(), Value::UInt(2)),
        ],
        extensions: vec![
            (Value::Text("a-ext".to_owned()), Value::UInt(1)),
            (Value::Text("z-ext".to_owned()), Value::UInt(9)),
            (Value::Int(-99), Value::Text("neg".to_owned())),
        ],
        ..ExtendedTime::default()
    };

    let bytes_first = first.encode_time().unwrap();
    let bytes_second = second.encode_time().unwrap();
    assert_eq!(bytes_first, bytes_second);

    // Body bytes must equal canonical CBOR of decoded value.
    let decoded = ExtendedTime::decode_time(&bytes_first).unwrap();
    let canonical_body = encode_canonical(&decoded.to_value()).unwrap();
    assert_eq!(&bytes_first[3..], canonical_body.as_slice());
}
