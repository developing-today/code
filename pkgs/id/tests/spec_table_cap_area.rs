#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::cap_area`.
//!
//! Covers `TimeRange` half-open containment/covering/intersection, `Area`
//! point inclusion, attenuation (`contains`), intersection, and `id-willow/v1`
//! canonical CBOR encoding and error rejection.

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::cap_area::{AREA_PROFILE, Area, AreaError, AreaPoint, TimeRange};

fn area(ns: &str, path: &[&str], start: Option<i64>, end: Option<i64>) -> Area {
    Area {
        namespace: ns.to_owned(),
        path_prefix: path.iter().map(|s| (*s).to_owned()).collect(),
        time: TimeRange { start, end },
    }
}

fn point(ns: &str, path: &[&str], time: i64) -> AreaPoint {
    AreaPoint {
        namespace: ns.to_owned(),
        path: path.iter().map(|s| (*s).to_owned()).collect(),
        time,
    }
}

#[test]
fn area_profile_constant_and_whole_namespace_defaults() {
    assert_eq!(AREA_PROFILE, "id-willow/v1");
    let whole = Area::whole_namespace("home");
    assert_eq!(whole.namespace, "home");
    assert!(whole.path_prefix.is_empty());
    assert_eq!(whole.time, TimeRange::all());
    assert!(whole.includes(&point("home", &["a", "b"], i64::MIN)));
    assert!(whole.includes(&point("home", &[], i64::MAX)));
    assert!(!whole.includes(&point("other", &[], 0)));
}

#[test]
fn time_range_contains_covers_and_intersect_tables() {
    let bounded = TimeRange {
        start: Some(10),
        end: Some(20),
    };
    let contains_cases = [
        ("below start", 9, false),
        ("at inclusive start", 10, true),
        ("interior", 15, true),
        ("just before end", 19, true),
        ("at exclusive end", 20, false),
    ];
    for (label, t, expected) in contains_cases {
        assert_eq!(bounded.contains(t), expected, "{label}");
    }

    let open_left = TimeRange {
        start: None,
        end: Some(20),
    };
    let open_right = TimeRange {
        start: Some(10),
        end: None,
    };
    let inner = TimeRange {
        start: Some(12),
        end: Some(18),
    };
    let disjoint = TimeRange {
        start: Some(20),
        end: Some(30),
    };

    assert!(TimeRange::all().covers(&bounded));
    assert!(bounded.covers(&inner));
    assert!(!inner.covers(&bounded));
    assert!(open_left.covers(&bounded));
    assert!(open_right.covers(&bounded));
    assert!(!bounded.covers(&open_left));
    assert!(!bounded.covers(&open_right));

    assert_eq!(open_left.intersect(&open_right), Some(bounded));
    assert_eq!(bounded.intersect(&inner), Some(inner));
    assert_eq!(bounded.intersect(&disjoint), None);
}

#[test]
fn area_includes_contains_and_intersect_matrix() {
    let parent = area("home", &["docs"], Some(100), Some(500));
    let child = area("home", &["docs", "notes"], Some(150), Some(400));
    let sibling = area("home", &["photos"], Some(150), Some(400));
    let other_ns = area("work", &["docs", "notes"], Some(150), Some(400));
    let wider_time = area("home", &["docs", "notes"], Some(50), Some(400));
    let overlap_time = area("home", &["docs", "notes"], Some(400), Some(600));
    let touching_time = area("home", &["docs", "notes"], Some(500), Some(600));

    assert!(parent.includes(&point("home", &["docs"], 100)));
    assert!(parent.includes(&point("home", &["docs", "notes", "a"], 499)));
    assert!(!parent.includes(&point("home", &["docs"], 500)));
    assert!(!parent.includes(&point("home", &["doc"], 200)));
    assert!(!parent.includes(&point("work", &["docs"], 200)));

    assert!(parent.contains(&parent));
    assert!(parent.contains(&child));
    assert!(!child.contains(&parent));
    assert!(!parent.contains(&sibling));
    assert!(!parent.contains(&other_ns));
    assert!(!parent.contains(&wider_time));

    assert_eq!(parent.intersect(&child), Some(child.clone()));
    assert_eq!(child.intersect(&parent), Some(child));
    assert_eq!(
        parent.intersect(&overlap_time),
        Some(area("home", &["docs", "notes"], Some(400), Some(500)))
    );
    assert_eq!(parent.intersect(&sibling), None);
    assert_eq!(parent.intersect(&other_ns), None);
    assert_eq!(parent.intersect(&touching_time), None);
}

#[test]
fn canonical_cbor_round_trip_and_rejection_table() {
    let valid_areas = [
        Area::whole_namespace("root"),
        area("home", &["docs", "2026"], Some(-100), Some(200)),
        area("home", &[], Some(0), None),
        area("home", &["a"], None, Some(-1)),
    ];
    for item in valid_areas {
        let bytes = item.to_canonical_bytes().unwrap();
        let decoded = Area::from_canonical_bytes(&bytes).unwrap();
        assert_eq!(decoded, item);
        assert_eq!(decoded.to_canonical_bytes().unwrap(), bytes);
    }

    let malformed_values: [(&str, Value); 5] = [
        ("wrong top-level type", Value::Text("not-array".to_owned())),
        (
            "wrong profile tag",
            Value::Array(vec![
                Value::Text("id-willow/v2".to_owned()),
                Value::Text("area".to_owned()),
                Value::Text("home".to_owned()),
                Value::Array(vec![]),
                Value::Null,
                Value::Null,
            ]),
        ),
        (
            "wrong kind tag",
            Value::Array(vec![
                Value::Text(AREA_PROFILE.to_owned()),
                Value::Text("point".to_owned()),
                Value::Text("home".to_owned()),
                Value::Array(vec![]),
                Value::Null,
                Value::Null,
            ]),
        ),
        (
            "non-text path component",
            Value::Array(vec![
                Value::Text(AREA_PROFILE.to_owned()),
                Value::Text("area".to_owned()),
                Value::Text("home".to_owned()),
                Value::Array(vec![Value::UInt(7)]),
                Value::Null,
                Value::Null,
            ]),
        ),
        (
            "time bound overflows i64",
            Value::Array(vec![
                Value::Text(AREA_PROFILE.to_owned()),
                Value::Text("area".to_owned()),
                Value::Text("home".to_owned()),
                Value::Array(vec![]),
                Value::UInt(u64::MAX),
                Value::Null,
            ]),
        ),
    ];

    for (label, value) in malformed_values {
        let bytes = encode_canonical(&value).unwrap();
        let err = Area::from_canonical_bytes(&bytes).unwrap_err();
        assert!(matches!(err, AreaError::Malformed(_)), "{label}: {err:?}");
    }

    let cbor_err = Area::from_canonical_bytes(&[0xff]).unwrap_err();
    assert!(matches!(cbor_err, AreaError::Cbor(_)));
}
