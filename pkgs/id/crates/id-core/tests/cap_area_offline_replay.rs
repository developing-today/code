//! Defensive offline-replay verification suite for `id_core::cap_area` (Refs #21527).
//!
//! Validates Meadowcap-style 3D capability area algebra: half-open `[start, end)`
//! time ranges, non-widening attenuation (`contains`), commutative/idempotent
//! intersection (`intersect`), point membership (`includes`), canonical CBOR
//! round-tripping including negative Unix timestamps, and fail-closed rejection
//! of malformed or foreign-profile CBOR encodings.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::cap_area::{AREA_PROFILE, Area, AreaError, AreaPoint, TimeRange};

fn path(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn time_range_half_open_bounds_covering_and_disjoint_touching_intersection() {
    let r = TimeRange {
        start: Some(100),
        end: Some(200),
    };
    assert!(!r.contains(99));
    assert!(r.contains(100));
    assert!(r.contains(199));
    assert!(!r.contains(200));

    // Merely touching [100, 200) and [200, 300) share no instant.
    let next = TimeRange {
        start: Some(200),
        end: Some(300),
    };
    assert_eq!(r.intersect(&next), None);
    assert_eq!(next.intersect(&r), None);

    // Overlapping [100, 200) and [150, 250) yields [150, 200).
    let overlap = TimeRange {
        start: Some(150),
        end: Some(250),
    };
    assert_eq!(
        r.intersect(&overlap),
        Some(TimeRange {
            start: Some(150),
            end: Some(200),
        })
    );

    // Unbounded covers bounded, but bounded never covers unbounded.
    assert!(TimeRange::all().covers(&r));
    assert!(!r.covers(&TimeRange::all()));
    assert!(!r.covers(&TimeRange {
        start: None,
        end: Some(200),
    }));
    assert!(!r.covers(&TimeRange {
        start: Some(100),
        end: None,
    }));
}

#[test]
fn area_attenuation_contains_blocks_widening_across_all_three_axes() {
    let parent = Area {
        namespace: "world-alpha".to_owned(),
        path_prefix: path(&["docs", "public"]),
        time: TimeRange {
            start: Some(1_000),
            end: Some(2_000),
        },
    };
    let narrower = Area {
        namespace: "world-alpha".to_owned(),
        path_prefix: path(&["docs", "public", "notes"]),
        time: TimeRange {
            start: Some(1_200),
            end: Some(1_800),
        },
    };
    assert!(parent.contains(&narrower));
    assert!(!narrower.contains(&parent));

    // Widening namespace fails.
    let other_ns = Area {
        namespace: "world-beta".to_owned(),
        ..narrower.clone()
    };
    assert!(!parent.contains(&other_ns));

    // Shortening path prefix fails.
    let shorter_path = Area {
        path_prefix: path(&["docs"]),
        ..narrower.clone()
    };
    assert!(!parent.contains(&shorter_path));

    // Extending time start earlier or end later fails.
    let earlier_start = Area {
        time: TimeRange {
            start: Some(999),
            end: Some(1_800),
        },
        ..narrower.clone()
    };
    let later_end = Area {
        time: TimeRange {
            start: Some(1_200),
            end: Some(2_001),
        },
        ..narrower
    };
    assert!(!parent.contains(&earlier_start));
    assert!(!parent.contains(&later_end));
}

#[test]
fn area_intersection_is_commutative_idempotent_and_rejects_disjoint_inputs() {
    let a = Area {
        namespace: "ns-1".to_owned(),
        path_prefix: path(&["rooms"]),
        time: TimeRange {
            start: Some(10),
            end: Some(100),
        },
    };
    let b = Area {
        namespace: "ns-1".to_owned(),
        path_prefix: path(&["rooms", "lobby"]),
        time: TimeRange {
            start: Some(50),
            end: Some(200),
        },
    };
    let ab = a.intersect(&b).expect("overlapping areas intersect");
    let ba = b.intersect(&a).expect("intersection is commutative");
    assert_eq!(ab, ba);
    assert_eq!(ab.path_prefix, path(&["rooms", "lobby"]));
    assert_eq!(
        ab.time,
        TimeRange {
            start: Some(50),
            end: Some(100),
        }
    );
    assert_eq!(ab.intersect(&ab), Some(ab));

    // Different namespaces or sibling paths yield None.
    let diff_ns = Area::whole_namespace("ns-2");
    assert_eq!(a.intersect(&diff_ns), None);

    let sibling = Area {
        namespace: "ns-1".to_owned(),
        path_prefix: path(&["rooms", "vault"]),
        time: TimeRange::all(),
    };
    assert_eq!(b.intersect(&sibling), None);
}

#[test]
fn area_includes_enforces_exact_namespace_prefix_and_half_open_time() {
    let area = Area {
        namespace: "ns-1".to_owned(),
        path_prefix: path(&["a", "b"]),
        time: TimeRange {
            start: Some(500),
            end: Some(600),
        },
    };
    let inside = AreaPoint {
        namespace: "ns-1".to_owned(),
        path: path(&["a", "b", "c"]),
        time: 500,
    };
    assert!(area.includes(&inside));

    // Prefix boundary: ["a", "bc"] does NOT match prefix ["a", "b"].
    let prefix_spoof = AreaPoint {
        namespace: "ns-1".to_owned(),
        path: path(&["a", "bc"]),
        time: 550,
    };
    assert!(!area.includes(&prefix_spoof));

    // Exclusive upper time bound is rejected.
    let at_end = AreaPoint {
        time: 600,
        ..inside
    };
    assert!(!area.includes(&at_end));
}

#[test]
fn canonical_cbor_roundtrip_preserves_negative_timestamps_and_open_bounds() {
    let cases = vec![
        Area::whole_namespace("root-space"),
        Area {
            namespace: "hist".to_owned(),
            path_prefix: path(&["era", "pre-epoch"]),
            time: TimeRange {
                start: Some(-86_400),
                end: Some(-1),
            },
        },
        Area {
            namespace: "bounded".to_owned(),
            path_prefix: path(&["x", "y"]),
            time: TimeRange {
                start: Some(0),
                end: Some(i64::MAX),
            },
        },
    ];
    for area in cases {
        let bytes = area.to_canonical_bytes().expect("canonical encode");
        let decoded = Area::from_canonical_bytes(&bytes).expect("canonical decode");
        assert_eq!(decoded, area);
        assert_eq!(decoded.to_canonical_bytes().expect("re-encode"), bytes);
    }
}

#[test]
fn from_canonical_bytes_rejects_wrong_profile_kind_arity_and_overflow() {
    let bad_profile = encode_canonical(&Value::Array(vec![
        Value::Text("id-willow/v99".to_owned()),
        Value::Text("area".to_owned()),
        Value::Text("ns".to_owned()),
        Value::Array(vec![]),
        Value::Null,
        Value::Null,
    ]))
    .expect("encode bad profile");
    assert_eq!(
        Area::from_canonical_bytes(&bad_profile),
        Err(AreaError::Malformed("unknown profile"))
    );

    let bad_kind = encode_canonical(&Value::Array(vec![
        Value::Text(AREA_PROFILE.to_owned()),
        Value::Text("grant".to_owned()),
        Value::Text("ns".to_owned()),
        Value::Array(vec![]),
        Value::Null,
        Value::Null,
    ]))
    .expect("encode bad kind");
    assert_eq!(
        Area::from_canonical_bytes(&bad_kind),
        Err(AreaError::Malformed("unknown value kind"))
    );

    let bad_arity = encode_canonical(&Value::Array(vec![Value::Text(AREA_PROFILE.to_owned())]))
        .expect("encode bad arity");
    assert_eq!(
        Area::from_canonical_bytes(&bad_arity),
        Err(AreaError::Malformed("expected six fields"))
    );

    let overflow_bound = encode_canonical(&Value::Array(vec![
        Value::Text(AREA_PROFILE.to_owned()),
        Value::Text("area".to_owned()),
        Value::Text("ns".to_owned()),
        Value::Array(vec![]),
        Value::UInt(u64::MAX),
        Value::Null,
    ]))
    .expect("encode overflow bound");
    assert_eq!(
        Area::from_canonical_bytes(&overflow_bound),
        Err(AreaError::Malformed("time bound exceeds i64"))
    );
}
