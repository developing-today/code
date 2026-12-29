//! Tests for the RFC 9557 IXDTF parser (code#25147).
//!
//! Named oracles: the RFC 9557 §1/§2 examples (zone-annotated and
//! calendar-annotated timestamps, critical annotations) and the
//! RFC 3339 core the format extends (calendar validation, the
//! leap-second form). Negative cases pin the suffix grammar of
//! §4: zone annotation first and at most once, no duplicate keys,
//! no malformed brackets.

use idp_provider::ixdtf::{IxdtfError, parse};

// ---- RFC 9557 examples ----------------------------------------------

#[test]
fn zone_annotated_timestamp() {
    // The RFC's motivating example shape: the offset alone would
    // lose the zone; the annotation preserves it.
    let x = parse("2022-08-08T10:00:00+01:00[Europe/London]").expect("parses");
    assert_eq!((x.year, x.month, x.day), (2022, 8, 8));
    let t = x.time.as_ref().expect("has time");
    assert_eq!((t.hour, t.minute, t.second), (10, 0, 0));
    assert_eq!(t.offset_minutes, 60);
    assert!(!t.zulu);
    assert_eq!(x.time_zone.as_deref(), Some("Europe/London"));
    assert!(!x.time_zone_critical);
    assert!(x.annotations.is_empty());
    assert_eq!(x.calendar(), None);
}

#[test]
fn fractional_seconds_with_zone() {
    let x = parse("2022-08-08T10:00:00.123456789+01:00[Europe/London]").expect("parses");
    assert_eq!(
        x.time.expect("has time").fraction.as_deref(),
        Some("123456789")
    );
}

#[test]
fn critical_zone_annotation() {
    let x = parse("2022-08-08T10:00:00+01:00[!Europe/London]").expect("parses");
    assert_eq!(x.time_zone.as_deref(), Some("Europe/London"));
    assert!(x.time_zone_critical);
    assert!(x.has_critical_annotations());
}

#[test]
fn calendar_annotation() {
    let x = parse("2022-08-08T10:00:00Z[u-ca=buddhist]").expect("parses");
    assert!(x.time.as_ref().expect("has time").zulu);
    assert_eq!(x.calendar(), Some("buddhist"));
    assert!(!x.has_critical_annotations());
}

#[test]
fn critical_calendar_annotation() {
    let x = parse("2022-08-08T10:00:00Z[!u-ca=buddhist]").expect("parses");
    assert_eq!(x.calendar(), Some("buddhist"));
    assert!(x.annotations[0].critical);
    assert!(x.has_critical_annotations());
}

#[test]
fn zone_then_annotations_in_order() {
    let x = parse("2024-01-15T09:00:00-05:00[America/New_York][u-ca=gregory]").expect("parses");
    assert_eq!(x.time_zone.as_deref(), Some("America/New_York"));
    assert_eq!(x.time.as_ref().expect("has time").offset_minutes, -300);
    assert_eq!(x.calendar(), Some("gregory"));
}

#[test]
fn date_only_with_suffix() {
    // Civil schedules name days in calendars: a date-only IXDTF
    // string carrying just its suffix.
    let x = parse("2024-02-29[u-ca=buddhist]").expect("parses");
    assert_eq!((x.year, x.month, x.day), (2024, 2, 29));
    assert!(x.time.is_none());
    assert_eq!(x.calendar(), Some("buddhist"));
}

#[test]
fn plain_rfc3339_still_parses() {
    let x = parse("2022-08-08t10:00:00z").expect("lowercase t/z parse");
    assert!(x.time_zone.is_none());
    assert!(x.annotations.is_empty());
}

// ---- RFC 3339 core validation ----------------------------------------

#[test]
fn leap_day_requires_a_leap_year() {
    assert!(parse("2024-02-29T00:00:00Z").is_ok());
    assert!(matches!(
        parse("2023-02-29T00:00:00Z"),
        Err(IxdtfError::InvalidDate(_))
    ));
    // Century rule: 1900 was not a leap year, 2000 was.
    assert!(parse("1900-02-29T00:00:00Z").is_err());
    assert!(parse("2000-02-29T00:00:00Z").is_ok());
}

#[test]
fn leap_second_form_is_accepted() {
    let x = parse("2016-12-31T23:59:60Z").expect("leap second parses");
    assert_eq!(x.time.expect("has time").second, 60);
    assert!(matches!(
        parse("2016-12-31T23:59:61Z"),
        Err(IxdtfError::InvalidTime(_))
    ));
}

#[test]
fn out_of_range_fields_are_rejected() {
    assert!(parse("2022-13-01T00:00:00Z").is_err(), "month 13");
    assert!(parse("2022-04-31T00:00:00Z").is_err(), "April has 30 days");
    assert!(parse("2022-08-08T24:00:00Z").is_err(), "hour 24");
    assert!(parse("2022-08-08T10:60:00Z").is_err(), "minute 60");
    assert!(
        parse("2022-08-08T10:00:00+24:00").is_err(),
        "offset hour 24"
    );
    assert!(parse("2022-08-08T10:00:00").is_err(), "missing offset");
}

// ---- Suffix grammar (§4) ----------------------------------------------

#[test]
fn zone_annotation_must_be_first() {
    assert!(matches!(
        parse("2022-08-08T10:00:00Z[u-ca=buddhist][Europe/London]"),
        Err(IxdtfError::InvalidSuffix(_))
    ));
}

#[test]
fn second_zone_annotation_is_rejected() {
    assert!(matches!(
        parse("2022-08-08T10:00:00Z[Europe/London][Europe/Paris]"),
        Err(IxdtfError::InvalidSuffix(_))
    ));
}

#[test]
fn duplicate_keys_are_rejected() {
    assert_eq!(
        parse("2022-08-08T10:00:00Z[u-ca=buddhist][u-ca=gregory]"),
        Err(IxdtfError::DuplicateKey("u-ca".to_string()))
    );
}

#[test]
fn malformed_suffixes_are_rejected() {
    assert!(
        parse("2022-08-08T10:00:00Z[Europe/London").is_err(),
        "unclosed"
    );
    assert!(parse("2022-08-08T10:00:00Z[]").is_err(), "empty brackets");
    assert!(parse("2022-08-08T10:00:00Z[u-ca=]").is_err(), "empty value");
    assert!(
        parse("2022-08-08T10:00:00Z[=buddhist]").is_err(),
        "empty key"
    );
    assert!(
        parse("2022-08-08T10:00:00Z[Europe/London]junk").is_err(),
        "trailing junk"
    );
    assert!(
        parse("2022-08-08T10:00:00Z[Bad Zone]").is_err(),
        "space in zone name"
    );
}
