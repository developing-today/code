//! Cross-module property-based integration tests for `note_navigation`,
//! `note_projections`, `related_links`, and `removal_visibility`.
//!
//! Validates:
//! - [`CalendarDate::check`] Gregorian leap-year and month/day bounds.
//! - [`outline_entries`], [`folded_entries`], and [`hoisted_entries`] tree
//!   traversal invariants (count conservation, depth monotonicity, folding).
//! - [`PathRef::new`], [`is_valid_relation`], [`canonical_links`], and
//!   [`resolve_link`] syntax bounds, permutation invariance, and resolution.
//! - [`RemovalVisibility`] visibility oracle and serde JSON round-trip.
//! - [`project_navigation_subgraph`] empty/hidden-note isolation.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_links::LinkProjection;
use id_store::note_navigation::project_navigation_subgraph;
use id_store::note_projections::{
    CalendarDate, DateError, folded_entries, hoisted_entries, outline_entries,
};
use id_store::related_links::{
    LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathRef, RelatedLink,
    canonical_links, is_valid_relation, resolve_link,
};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn arb_content_kind() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn arb_membership() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn arb_hide() -> impl Strategy<Value = Option<HideDirective>> {
    prop::option::of(("[a-z0-9_-]{1,16}", "[a-zA-Z0-9 _.-]{1,32}").prop_map(
        |(issued_by, reason)| HideDirective { issued_by, reason },
    ))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CalendarDate::check` must match the Gregorian calendar for any year,
    /// month, and day combination.
    #[test]
    fn prop_calendar_date_check_matches_gregorian_oracle(
        year in 0u16..=4000u16,
        month in 0u8..=15u8,
        day in 0u8..=35u8,
    ) {
        let date = CalendarDate { year, month, day };
        let res = date.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let max_day = days_in_month(year, month);
            if day == 0 || day > max_day {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }
    }

    /// Outline traversal visits every block exactly once; folding a parent
    /// hides strictly its descendants while keeping the parent visible;
    /// hoisting to a present block returns its subtree starting at depth 0.
    #[test]
    fn prop_note_projections_outline_fold_and_hoist_invariants(
        child_count in 0usize..=6usize,
        grandchild_count in 0usize..=3usize,
        collapse_root in any::<bool>(),
    ) {
        let mut children = Vec::with_capacity(child_count);
        for c in 0..child_count {
            let mut grandchildren = Vec::with_capacity(grandchild_count);
            for g in 0..grandchild_count {
                grandchildren.push(Block {
                    id: BlockId(format!("gc-{c}-{g}")),
                    kind: BlockKind::ListItem,
                    text: format!("grandchild {c}-{g}"),
                    children: Vec::new(),
                });
            }
            children.push(Block {
                id: BlockId(format!("c-{c}")),
                kind: BlockKind::Paragraph,
                text: format!("child {c}"),
                children: grandchildren,
            });
        }

        let root_id = BlockId("root-0".to_owned());
        let tree = BlockTree {
            blocks: vec![Block {
                id: root_id.clone(),
                kind: BlockKind::Paragraph,
                text: "root".to_owned(),
                children,
            }],
        };

        let expected_total = 1 + child_count * (1 + grandchild_count);
        let unfolded = outline_entries(&tree);
        prop_assert_eq!(unfolded.len(), expected_total);
        prop_assert_eq!(unfolded[0].depth, 0);

        let mut collapsed = BTreeSet::new();
        if collapse_root {
            collapsed.insert(root_id.clone());
        }
        let folded = folded_entries(&tree, &collapsed);
        if collapse_root {
            prop_assert_eq!(folded.len(), 1);
            prop_assert_eq!(&folded[0].block.id, &root_id);
        } else {
            prop_assert_eq!(folded.len(), expected_total);
        }

        let hoisted = hoisted_entries(&tree, &root_id).unwrap();
        prop_assert_eq!(hoisted.len(), expected_total);
        prop_assert_eq!(hoisted[0].depth, 0);
        prop_assert!(hoisted_entries(&tree, &BlockId("nonexistent".to_owned())).is_none(), "assertion failed");
    }

    /// `PathRef::new` accepts normalized relative segments within
    /// `MAX_PATH_REF_BYTES`, rejects leading slashes, `.`/`..`, and oversized
    /// paths, and `canonical_links` is invariant under input reversal.
    #[test]
    fn prop_related_links_path_ref_bounds_and_canonical_order(
        seg_a in "[a-z0-9_-]{1,16}",
        seg_b in "[a-z0-9_-]{1,16}",
        extra_bytes in 1usize..=64usize,
    ) {
        let valid_path = format!("{seg_a}/{seg_b}");
        let parsed = PathRef::new(&valid_path).unwrap();
        prop_assert_eq!(parsed.as_str(), valid_path.as_str());

        let leading = format!("/{seg_a}");
        prop_assert!(matches!(
            PathRef::new(&leading),
            Err(LinkError::InvalidPathRef { .. })
        ), "assertion failed");
        let dotdot = format!("{seg_a}/../{seg_b}");
        prop_assert!(matches!(
            PathRef::new(&dotdot),
            Err(LinkError::InvalidPathRef { .. })
        ), "assertion failed");
        let oversized = "a".repeat(MAX_PATH_REF_BYTES + extra_bytes);
        prop_assert!(matches!(
            PathRef::new(&oversized),
            Err(LinkError::ResourceLimit { .. })
        ), "assertion failed");

        prop_assert!(is_valid_relation("references"), "assertion failed");
        prop_assert!(!is_valid_relation(""), "assertion failed");

        let link_a = RelatedLink::new("references", LinkTarget::PathRef(parsed.clone()));
        let link_b = RelatedLink::new(
            "see-also",
            LinkTarget::PathRef(PathRef::new(&seg_a).unwrap()),
        );
        let forward = canonical_links(&[link_a.clone(), link_b.clone()]).unwrap();
        let reversed = canonical_links(&[link_b, link_a.clone()]).unwrap();
        prop_assert_eq!(forward, reversed);

        let present = resolve_link(&link_a, |_| true);
        let missing = resolve_link(&link_a, |_| false);
        prop_assert_ne!(present, missing);
        prop_assert!(matches!(missing, LinkResolution::Dangling { .. }), "assertion failed");
    }

    /// `RemovalVisibility` hides content iff `concurrent_with_removal` is true
    /// and an explicit `HideDirective` is present; JSON serialization is
    /// lossless; empty note projections return an empty navigation graph.
    #[test]
    fn prop_removal_visibility_oracle_and_empty_nav_subgraph(
        content_id in "[a-z0-9_-]{1,24}",
        kind in arb_content_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership(),
        hide in arb_hide(),
    ) {
        let rec = RemovalVisibility {
            content_id: content_id.clone(),
            kind,
            concurrent_with_removal,
            membership,
            hide: hide.clone(),
        };
        let expected_hidden = concurrent_with_removal && hide.is_some();
        let expected_vis = if expected_hidden {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(rec.visibility(), expected_vis);
        prop_assert_eq!(rec.is_visible(), !expected_hidden);

        let json = serde_json::to_string(&rec).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, rec);

        let kept = RemovalVisibility::kept(content_id, kind, membership);
        prop_assert!(kept.is_visible(), "assertion failed");

        let links = LinkProjection::default();
        let nav = project_navigation_subgraph(&[], &links, &[], &|_| Some(1), &|_| true).unwrap();
        prop_assert_eq!(nav.node_count(), 0);
    }
}
