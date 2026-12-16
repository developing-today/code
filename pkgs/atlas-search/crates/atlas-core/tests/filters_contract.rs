#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::filters::{
    CANONICAL_SENS_ORDER, LOCAL_SHAPE, SENS_ORDER, Sensitivity, TURSO_SHAPE, add_one_day,
    format_iso_date, parse_iso_date, split_csv,
};

#[test]
fn sensitivity_ordering_parsing_and_allowed_sets() {
    assert_eq!(SENS_ORDER.len(), 4);
    assert_eq!(CANONICAL_SENS_ORDER.len(), 4);

    assert_eq!(
        Sensitivity::from_name("shareable"),
        Some(Sensitivity::Public)
    );
    assert_eq!(
        Sensitivity::from_published_name("public"),
        Some(Sensitivity::Public)
    );
    assert_eq!(
        Sensitivity::from_ceiling_name("private"),
        Some(Sensitivity::Private)
    );
    assert!(Sensitivity::from_name("unknown").is_none());

    assert_eq!(Sensitivity::Public.allowed().len(), 1);
    assert_eq!(Sensitivity::Sensitive.allowed().len(), 4);
    assert_eq!(
        Sensitivity::Internal.allowed_published(),
        vec!["shareable", "public", "personal", "internal"]
    );
    assert_eq!(Sensitivity::Public.canonical_name(), "public");
    assert_eq!(Sensitivity::Public.name(), "shareable");
}

#[test]
fn filters_csv_dates_and_shapes() {
    assert_eq!(split_csv(Some("a, b , ,c")), vec!["a", "b", "c"]);
    assert!(split_csv(None).is_empty());

    let d = parse_iso_date("2026-12-31").unwrap();
    let next = add_one_day(d);
    assert_eq!(format_iso_date(next), "2027-01-01");
    assert!(parse_iso_date("not-a-date").is_none());

    assert!(!TURSO_SHAPE.labels_table.is_empty());
    assert!(!LOCAL_SHAPE.labels_table.is_empty());
}
