#![allow(missing_docs)]

use chrono::NaiveDate;
use id_core::{
    canonical_cbor::decode_canonical,
    cbor_date::{CalendarDate, DateTagError},
};

#[test]
fn rfc8943_dates_preserve_tags_and_meaning() {
    for (year, month, day, count, numeric) in [
        (1940, 10, 9, -10676, vec![0xd8, 100, 0x39, 0x29, 0xb3]),
        (1980, 12, 8, 3994, vec![0xd8, 100, 0x19, 0x0f, 0x9a]),
        (1970, 1, 1, 0, vec![0xd8, 100, 0]),
        (1969, 12, 31, -1, vec![0xd8, 100, 0x20]),
    ] {
        let date = NaiveDate::from_ymd_opt(year, month, day);
        assert!(date.is_some());
        if let Some(date) = date {
            let full = CalendarDate::FullDate(date);
            let days = CalendarDate::Days(count);
            let mut text = vec![0xd9, 0x03, 0xec, 0x6a];
            text.extend(format!("{year:04}-{month:02}-{day:02}").bytes());
            assert_eq!(full.encode(), Ok(text.clone()));
            assert_eq!(CalendarDate::decode(&text), Ok(full));
            assert_eq!(days.encode(), Ok(numeric.clone()));
            assert_eq!(CalendarDate::decode(&numeric), Ok(days));
            assert_eq!(days.to_date(), Some(date));
            assert_eq!(CalendarDate::from_date_as_days(date), Some(days));
            assert!(decode_canonical(&text).is_err());
            assert!(decode_canonical(&numeric).is_err());
        }
    }
}

#[test]
fn malformed_and_out_of_profile_values_are_not_coerced() {
    for text in [
        "2023-02-29",
        "1900-02-29",
        "2024-13-01",
        "2024-2-01 ",
        "2024-02-01T00:00:00Z",
    ] {
        let mut bytes = vec![0xd9, 0x03, 0xec, 0x60 + text.len() as u8];
        bytes.extend(text.bytes());
        assert_eq!(CalendarDate::decode(&bytes), Err(DateTagError::InvalidDate));
    }
    for raw in [
        [0xd9, 0, 100, 0].as_slice(),
        &[0xc0, 0x60],
        &[0xd8, 100, 0x18, 0],
        &[0xd8, 100, 0, 0],
        &[0xd8, 100, 0x60],
        &[0xd9, 3, 0xec, 0],
    ] {
        assert!(CalendarDate::decode(raw).is_err());
    }
    for days in [i128::from(i64::MIN), i128::from(u64::MAX)] {
        let value = CalendarDate::Days(days);
        let encoded = value.encode();
        assert!(encoded.is_ok(), "representable canonical integer refused");
        if let Ok(bytes) = encoded {
            assert_eq!(CalendarDate::decode(&bytes), Ok(value));
        }
        assert_eq!(value.to_date(), None);
    }
    assert_eq!(
        CalendarDate::Days(i128::from(u64::MAX) + 1).encode(),
        Err(DateTagError::InvalidDate)
    );
    assert_eq!(
        CalendarDate::Days(i128::from(i64::MIN) - 1).encode(),
        Err(DateTagError::InvalidDate)
    );
    let leap_date = NaiveDate::from_ymd_opt(2000, 2, 29);
    assert!(leap_date.is_some());
    if let Some(leap) = leap_date {
        let value = CalendarDate::FullDate(leap);
        assert_eq!(
            value
                .encode()
                .and_then(|bytes| CalendarDate::decode(&bytes)),
            Ok(value)
        );
    }
}
