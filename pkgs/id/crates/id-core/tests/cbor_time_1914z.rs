#![allow(missing_docs)]

use id_core::cbor_time::{
    Bound, Criticality, ExtendedTime, Fraction, Period, TAG_DURATION, TAG_EXTENDED_TIME,
    TAG_PERIOD, TimeTagError, Timescale, TimescaleKey,
};

#[test]
fn extended_time_seconds_nanos_and_tag_1001_roundtrip() {
    let instant = ExtendedTime::from_seconds(1_700_000_000);
    assert_eq!(instant.seconds, 1_700_000_000);
    assert_eq!(instant.fraction, None);
    assert_eq!(instant.total_nanos(), 1_700_000_000_i128 * 1_000_000_000);

    let encoded = instant.encode_time();
    assert!(encoded.is_ok());
    if let Ok(bytes) = encoded {
        // Two-byte tag head 0xd9 0x03 0xe9 for tag 1001.
        assert_eq!(&bytes[..3], &[0xd9, 0x03, 0xe9]);
        assert_eq!(ExtendedTime::decode_time(&bytes), Ok(instant.clone()));
        // Decoding a 1001 instant as a 1002 duration fails with WrongTag.
        assert_eq!(
            ExtendedTime::decode_duration(&bytes),
            Err(TimeTagError::WrongTag {
                expected: TAG_DURATION,
                found: Some(TAG_EXTENDED_TIME),
            })
        );
    }

    // Negative sub-second instant: -1.5s -> seconds=-2, fraction=+500_000_000 ns (or ms).
    let neg = ExtendedTime::from_nanos(-1_500_000_000);
    assert_eq!(neg.seconds, -2);
    assert_eq!(neg.total_nanos(), -1_500_000_000);
    if let Ok(bytes) = neg.encode_time() {
        assert_eq!(ExtendedTime::decode_time(&bytes), Ok(neg));
    }
}

#[test]
fn duration_tag_1002_with_timescale_quality_and_timezone_roundtrips() {
    let mut dur = ExtendedTime::from_seconds(3600);
    dur.fraction = Some(Fraction {
        digits: 3,
        value: 250,
    });
    dur.timescale = Some((TimescaleKey::Critical, Timescale::Tai));
    dur.clock_class = Some(6);
    dur.clock_accuracy = Some(32);
    dur.offset_scaled_log_variance = Some(1024);
    dur.uncertainty = Some(Bound::Seconds(2));
    dur.time_zone = Some((Criticality::Elective, "America/Chicago".to_owned()));

    let encoded = dur.encode_duration();
    assert!(encoded.is_ok());
    if let Ok(bytes) = encoded {
        assert_eq!(&bytes[..3], &[0xd9, 0x03, 0xea]);
        assert_eq!(ExtendedTime::decode_duration(&bytes), Ok(dur));
        assert_eq!(
            ExtendedTime::decode_time(&bytes),
            Err(TimeTagError::WrongTag {
                expected: TAG_EXTENDED_TIME,
                found: Some(TAG_DURATION),
            })
        );
    }
}

#[test]
fn period_tag_1003_all_three_shapes_roundtrip() {
    let start = ExtendedTime::from_seconds(1000);
    let end = ExtendedTime::from_seconds(2000);
    let duration = ExtendedTime::from_seconds(1000);

    let periods = [
        Period::StartEnd {
            start: start.clone(),
            end: end.clone(),
        },
        Period::StartDuration {
            start,
            duration: duration.clone(),
        },
        Period::EndDuration { end, duration },
    ];

    for period in periods {
        let encoded = period.encode();
        assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            assert_eq!(&bytes[..3], &[0xd9, 0x03, 0xeb]);
            assert_eq!(Period::decode(&bytes), Ok(period));
            assert_eq!(
                ExtendedTime::decode_time(&bytes),
                Err(TimeTagError::WrongTag {
                    expected: TAG_EXTENDED_TIME,
                    found: Some(TAG_PERIOD),
                })
            );
        }
    }
}

#[test]
fn rejects_unrepresentable_fractions_and_missing_tag_head() {
    let mut bad_exp = ExtendedTime::from_seconds(10);
    bad_exp.fraction = Some(Fraction {
        digits: 4,
        value: 1,
    });
    assert_eq!(bad_exp.encode_time(), Err(TimeTagError::NotRepresentable));

    let mut out_of_range = ExtendedTime::from_seconds(10);
    out_of_range.fraction = Some(Fraction {
        digits: 3,
        value: 1000,
    });
    assert_eq!(
        out_of_range.encode_time(),
        Err(TimeTagError::FractionOutOfRange { key: -3 })
    );

    assert_eq!(
        ExtendedTime::decode_time(&[0xa0]),
        Err(TimeTagError::WrongTag {
            expected: TAG_EXTENDED_TIME,
            found: None,
        })
    );
}
