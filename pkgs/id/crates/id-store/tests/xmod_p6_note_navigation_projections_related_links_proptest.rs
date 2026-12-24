//! Cross-module Phase 6 property-based tests spanning `note_navigation`,
//! `note_projections`, and `related_links` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_core::id_shape::{ContentId, HashProfile};
use id_store::note_projections::{CalendarDate, DateError};
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkTarget, MAX_PATH_REF_BYTES, PathComparison, PathRef, RelatedLink,
    canonical_links, is_valid_relation, set_view_links, view_links,
};

fn valid_relation() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_\\-]{0,20}"
}

fn valid_path_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._\\-]{1,16}"
        .prop_filter("dot segments are rejected by PathRef::new", |s| {
            s != "." && s != ".."
        })
}

proptest! {
    #[test]
    fn calendar_date_leap_year_and_range_invariants(
        year in 1u16..=4000u16,
        month in 0u8..=20u8,
        day in 0u8..=35u8,
    ) {
        let date = CalendarDate { year, month, day };
        let res = date.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let max_day = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => if leap { 29 } else { 28 },
                _ => unreachable!(),
            };
            if day == 0 || day > max_day {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert!(res.is_ok(), "assertion failed");
            }
        }
    }

    #[test]
    fn related_links_relation_path_and_canonical_view_roundtrip(
        rel_a in valid_relation(),
        rel_b in valid_relation(),
        seg_a in valid_path_segment(),
        seg_b in valid_path_segment(),
        digest in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(LINKS_VIEW_KEY, "related_links");
        prop_assert!(is_valid_relation(&rel_a), "assertion failed");
        prop_assert!(!is_valid_relation(""), "assertion failed");
        prop_assert!(!is_valid_relation("UPPER"), "assertion failed");
        prop_assert!(!is_valid_relation("9starts-with-digit"), "assertion failed");

        let raw_path = format!("{seg_a}/{seg_b}");
        let path_ref = PathRef::new(&raw_path).unwrap();
        prop_assert!(path_ref.same_target(&path_ref, PathComparison::Exact), "assertion failed");
        prop_assert!(PathRef::new("").is_err(), "assertion failed");
        let too_long = "a".repeat(MAX_PATH_REF_BYTES + 1);
        prop_assert!(PathRef::new(&too_long).is_err(), "assertion failed");

        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
        let link_content = RelatedLink::new(rel_a, LinkTarget::ContentRef(cid));
        let link_path = RelatedLink::new(rel_b, LinkTarget::PathRef(path_ref));

        // CBOR Value round-trip for each link.
        prop_assert_eq!(RelatedLink::from_value(&link_content.to_value()).unwrap(), link_content.clone());
        prop_assert_eq!(RelatedLink::from_value(&link_path.to_value()).unwrap(), link_path.clone());

        // Canonicalization is idempotent and deduplicates repeated links.
        let duped = vec![link_content.clone(), link_path.clone(), link_content];
        let canon = canonical_links(&duped).unwrap();
        let canon_again = canonical_links(&canon).unwrap();
        prop_assert_eq!(canon.clone(), canon_again);

        let mut view = BTreeMap::new();
        set_view_links(&mut view, &duped).unwrap();
        let read_back = view_links(&view).unwrap();
        prop_assert_eq!(read_back, canon);
    }
}
