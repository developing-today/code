//! RFC 9581 time tag vectors over the canonical CBOR profile
//! (#26564).
//!
//! Oracle: the hex below was produced by an independent encoder
//! (a few lines of Python building each item from its diagnostic
//! notation, map keys sorted by encoded bytes), not by this crate.
//! The first four accepted vectors are RFC 9581's own examples
//! (sections 3.5.4 and 3.7); its third uncertainty example uses a
//! float, which the profile refuses, so it is a rejection here.
//!
//! ABI drift audit (`2026-12-26T07:31:48Z`): Rust-only RFC 9581 CBOR time vector test
//! suite with no C FFI exports or Roc host shims; verified free of drift against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{CborError, Value};
use id_core::cbor_time::{
    Bound, Criticality, ExtendedTime, Fraction, Period, TimeTagError, Timescale, TimescaleKey,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

const RFC_UNCERTAINTY_US: &str = "d903e9a3011a65313952251a000d534e26a20100251903e8";
const RFC_UNCERTAINTY_MS: &str = "d903e9a3011a65313952251a000d534e26a201002201";
const RFC_UNCERTAINTY_FLOAT: &str = "d903e9a3011a65313952251a000d534e26a101fb3f50624dd2f1a9fc";
const RFC_IXDTF: &str =
    "d903e9a3011a32b9e05d2973416d65726963612f4c6f735f416e67656c65732aa164752d636166686562726577";

/// Every accepted extended-time vector decodes and re-encodes to
/// the same bytes.
#[test]
fn accepted_time_vectors_round_trip() {
    for vector in [
        RFC_UNCERTAINTY_US,
        RFC_UNCERTAINTY_MS,
        RFC_IXDTF,
        "d903e9a2011a6553f1000d01",
        "d903e9a20121221901f4",
        "d903e9a3010538626178646e6f7465f5",
    ] {
        let decoded = ExtendedTime::decode_time(&unhex(vector)).unwrap();
        assert_eq!(hex(&decoded.encode_time().unwrap()), vector);
    }
}

/// RFC 9581 section 3.5.4: the microsecond and millisecond
/// uncertainty forms, built from fields, give the RFC's items.
#[test]
fn rfc_uncertainty_examples_from_fields() {
    let base = |uncertainty: Fraction| ExtendedTime {
        seconds: 1_697_724_754,
        fraction: Some(Fraction {
            digits: 6,
            value: 873_294,
        }),
        uncertainty: Some(Bound::Detailed(Box::new(ExtendedTime {
            seconds: 0,
            fraction: Some(uncertainty),
            ..ExtendedTime::default()
        }))),
        ..ExtendedTime::default()
    };
    let us = base(Fraction {
        digits: 6,
        value: 1000,
    });
    assert_eq!(hex(&us.encode_time().unwrap()), RFC_UNCERTAINTY_US);
    let ms = base(Fraction {
        digits: 3,
        value: 1,
    });
    assert_eq!(hex(&ms.encode_time().unwrap()), RFC_UNCERTAINTY_MS);
    assert_eq!(
        ExtendedTime::decode_time(&unhex(RFC_UNCERTAINTY_US)).unwrap(),
        us
    );
}

/// RFC 9581 section 3.7: the IXDTF example keeps its time-zone
/// hint and calendar suffix as elective keys.
#[test]
fn rfc_ixdtf_example_fields() {
    let decoded = ExtendedTime::decode_time(&unhex(RFC_IXDTF)).unwrap();
    assert_eq!(decoded.seconds, 851_042_397);
    assert_eq!(
        decoded.time_zone,
        Some((Criticality::Elective, "America/Los_Angeles".to_owned()))
    );
    assert_eq!(
        decoded.suffix,
        vec![("u-ca".to_owned(), Value::Text("hebrew".to_owned()))]
    );
    assert_eq!(
        decoded.suffix_critical,
        [] as [(std::string::String, id_core::canonical_cbor::Value); 0]
    );
}

/// Timescale, fraction sign rule and elective extensions.
#[test]
fn timescale_fraction_and_extensions() {
    let tai = ExtendedTime::decode_time(&unhex("d903e9a2011a6553f1000d01")).unwrap();
    assert_eq!(
        tai.timescale,
        Some((TimescaleKey::Critical, Timescale::Tai))
    );

    let negative = ExtendedTime::decode_time(&unhex("d903e9a20121221901f4")).unwrap();
    assert_eq!(negative.total_nanos(), -1_500_000_000);
    assert_eq!(ExtendedTime::from_nanos(-1_500_000_000), negative);
    assert_eq!(
        ExtendedTime::from_nanos(1_000_000_001).fraction,
        Some(Fraction {
            digits: 9,
            value: 1
        })
    );
    assert_eq!(
        ExtendedTime::from_nanos(2_000_250_000).fraction,
        Some(Fraction {
            digits: 6,
            value: 250
        })
    );
    let femto = ExtendedTime {
        seconds: 0,
        fraction: Some(Fraction {
            digits: 15,
            value: 1_999_999,
        }),
        ..ExtendedTime::default()
    };
    assert_eq!(femto.total_nanos(), 1, "finer fractions floor");

    let extended = ExtendedTime::decode_time(&unhex("d903e9a3010538626178646e6f7465f5")).unwrap();
    assert_eq!(
        extended.extensions,
        vec![
            (Value::Int(-99), Value::Text("x".to_owned())),
            (Value::Text("note".to_owned()), Value::Bool(true)),
        ]
    );
}

/// Tag 1002 and the three tag 1003 shapes.
#[test]
fn duration_and_period_vectors() {
    let hour = ExtendedTime::from_seconds(3600);
    assert_eq!(hex(&hour.encode_duration().unwrap()), "d903eaa101190e10");
    assert_eq!(
        ExtendedTime::decode_duration(&unhex("d903eaa101190e10")).unwrap(),
        hour
    );

    let start = ExtendedTime::from_seconds(1_700_000_000);
    let end = ExtendedTime::from_seconds(1_700_003_600);
    let cases = [
        (
            Period::StartEnd {
                start: start.clone(),
                end: end.clone(),
            },
            "d903eb82a1011a6553f100a1011a6553ff10",
        ),
        (
            Period::StartDuration {
                start,
                duration: ExtendedTime::from_nanos(3_600_000_000_005),
            },
            "d903eb83a1011a6553f100f6a201190e102805",
        ),
        (
            Period::EndDuration {
                end,
                duration: hour,
            },
            "d903eb83f6a1011a6553ff10a101190e10",
        ),
    ];
    for (period, vector) in cases {
        assert_eq!(hex(&period.encode().unwrap()), vector);
        assert_eq!(Period::decode(&unhex(vector)).unwrap(), period);
    }
}

/// Every refused shape fails closed with its named error.
#[test]
fn rejections_fail_closed() {
    let time_cases: &[(&str, TimeTagError)] = &[
        (
            RFC_UNCERTAINTY_FLOAT,
            TimeTagError::Cbor(CborError::UnsupportedType { byte: 0xfb }),
        ),
        (
            "d903e9a101fb3ff8000000000000",
            TimeTagError::Cbor(CborError::UnsupportedType { byte: 0xfb }),
        ),
        (
            "d903e9a104822201",
            TimeTagError::UnsupportedBaseTime { key: 4 },
        ),
        (
            "d903e9a201000701",
            TimeTagError::UnknownCriticalKey { key: 7 },
        ),
        ("d903e9a12501", TimeTagError::MissingBaseTime),
        ("d903e9a3010022012501", TimeTagError::MultipleFractions),
        (
            "d903e9a20100221903e8",
            TimeTagError::FractionOutOfRange { key: -3 },
        ),
        ("d903e9a301000d012000", TimeTagError::MultipleTimescales),
        ("d903e9a201002c02", TimeTagError::UnknownTimescale),
        ("d903e9a201002c63677073", TimeTagError::UnknownTimescale),
        (
            "d903e9a301000a635554432963555443",
            TimeTagError::ConflictingTimeZone,
        ),
        (
            "d903e9a301000ba164752d636161622aa164752d63616161",
            TimeTagError::InvalidSuffix,
        ),
        (
            "d903e9a2010021190100",
            TimeTagError::InvalidValue { key: -2 },
        ),
        (
            "d903eaa10100",
            TimeTagError::WrongTag {
                expected: 1001,
                found: Some(1002),
            },
        ),
        (
            "c100",
            TimeTagError::WrongTag {
                expected: 1001,
                found: None,
            },
        ),
        (
            "da000003e9a10100",
            TimeTagError::WrongTag {
                expected: 1001,
                found: None,
            },
        ),
        (
            "d903e9a225010100",
            TimeTagError::Cbor(CborError::KeysOutOfOrder),
        ),
        (
            "d903e9a1010000",
            TimeTagError::Cbor(CborError::TrailingBytes),
        ),
        ("d903e981a10100", TimeTagError::NotAMap),
    ];
    for (vector, expected) in time_cases {
        assert_eq!(
            ExtendedTime::decode_time(&unhex(vector)).unwrap_err(),
            *expected,
            "{vector}"
        );
    }
    for vector in [
        "d903eb83a10100a10101a10101",
        "d903eb82a10100f6",
        "d903eba10100",
    ] {
        assert_eq!(
            Period::decode(&unhex(vector)).unwrap_err(),
            TimeTagError::InvalidPeriod,
            "{vector}"
        );
    }
}

/// The encoder refuses values that would come back as something
/// else, instead of emitting them.
#[test]
fn encoder_refuses_unrepresentable_values() {
    let odd_fraction = ExtendedTime {
        fraction: Some(Fraction {
            digits: 4,
            value: 1,
        }),
        ..ExtendedTime::default()
    };
    assert_eq!(
        odd_fraction.encode_time().unwrap_err(),
        TimeTagError::NotRepresentable
    );
    let owned_key = ExtendedTime {
        extensions: vec![(Value::Int(-2), Value::UInt(6))],
        ..ExtendedTime::default()
    };
    assert_eq!(
        owned_key.encode_time().unwrap_err(),
        TimeTagError::NotRepresentable
    );
    let critical_extension = ExtendedTime {
        extensions: vec![(Value::UInt(7), Value::UInt(6))],
        ..ExtendedTime::default()
    };
    assert_eq!(
        critical_extension.encode_time().unwrap_err(),
        TimeTagError::NotRepresentable
    );
    let too_fine = ExtendedTime {
        fraction: Some(Fraction {
            digits: 3,
            value: 1000,
        }),
        ..ExtendedTime::default()
    };
    assert_eq!(
        too_fine.encode_time().unwrap_err(),
        TimeTagError::FractionOutOfRange { key: -3 }
    );
    let bad_period = Period::StartEnd {
        start: odd_fraction,
        end: ExtendedTime::default(),
    };
    assert_eq!(
        bad_period.encode().unwrap_err(),
        TimeTagError::NotRepresentable
    );
}
