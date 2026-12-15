#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::timeparse::{
    CalendarDuration, ISSUER_DEFAULT_LIFETIME_YEARS, LEAF_DEFAULT_LIFETIME_DAYS,
    ROOT_DEFAULT_LIFETIME_YEARS, Rfc3339, resolve_validity,
};

#[test]
fn timeparse_rfc3339_and_calendar_duration() {
    assert_eq!(ROOT_DEFAULT_LIFETIME_YEARS, 20);
    assert_eq!(ISSUER_DEFAULT_LIFETIME_YEARS, 5);
    assert_eq!(LEAF_DEFAULT_LIFETIME_DAYS, 90);

    let ts = Rfc3339::parse("2026-12-08T10:00:00Z").unwrap();
    assert_eq!(ts.to_string_canonical(), "2026-12-08T10:00:00Z");
    assert!(Rfc3339::parse("not-a-timestamp").is_err());

    let dur = CalendarDuration::parse("90d").unwrap();
    assert!(!dur.is_zero());
    let end = dur.add_to(ts).unwrap();
    assert_ne!(end.to_string_canonical(), ts.to_string_canonical());

    let (nb, na) = resolve_validity(
        Some(ts),
        Some(CalendarDuration::days(30)),
        None,
        CalendarDuration::years(1),
    )
    .unwrap();
    assert_eq!(nb.to_string_canonical(), "2026-12-08T10:00:00Z");
    assert_ne!(na.to_string_canonical(), nb.to_string_canonical());
}
