#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::social_paging`.
//!
//! Covers paged DFS equivalence with unbounded traversal, per-page
//! `max_visited` and `max_bytes` inclusive budgets, absolute `max_depth`
//! folding, missing/unauthorized root and cursor-mismatch errors,
//! `ItemExceedsBudget`, and missing objects on resumed pages.

use id_core::graph::social::{
    SocialObject, SocialObjectKind, TraversalEntry, TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::social_envelope::SOCIAL_SCHEMA_VERSION;
use id_core::graph::social_paging::{PagingError, traverse_page};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn oid(n: u32) -> ObjectRef {
    let mut digest = [0u8; 32];
    digest[..4].copy_from_slice(&n.to_be_bytes());
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    )))
}

fn make_obj(id: u32, parent: Option<u32>, author_len: usize) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: if parent.is_some() {
            SocialObjectKind::Comment
        } else {
            SocialObjectKind::Topic
        },
        author: "a".repeat(author_len),
        created_claim: 0,
        parent_ref: parent.map(oid),
        content_ref: oid(1_000_000 + id),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

fn allow_all(_: &SocialObject) -> bool {
    true
}

#[test]
fn spec_table_paged_walk_matches_unbounded_traverse() {
    let objects = vec![
        make_obj(0, None, 4),
        make_obj(1, Some(0), 4),
        make_obj(2, Some(1), 4),
        make_obj(3, Some(0), 4),
        make_obj(4, Some(3), 4),
    ];

    let full_profile = TraversalProfile {
        max_depth: 10,
        max_visited: 100,
        max_bytes: 1_000_000,
    };
    let expected = traverse(&objects, &oid(0), &full_profile, allow_all);
    assert!(expected.complete);

    for page_limit in [1usize, 2, 3, 5] {
        let paged_profile = TraversalProfile {
            max_depth: 10,
            max_visited: page_limit,
            max_bytes: 1_000_000,
        };
        let mut combined: Vec<TraversalEntry> = Vec::new();
        let mut cursor = None;
        let mut page_count = 0usize;

        loop {
            let page = traverse_page(&objects, &oid(0), &paged_profile, allow_all, cursor).unwrap();
            page_count += 1;
            assert!(page.missing.is_empty());
            assert!(page.entries.len() <= page_limit);
            combined.extend(page.entries);
            cursor = page.cursor;
            if let Some(ref c) = cursor {
                assert_eq!(c.root(), &oid(0));
                assert!(c.visited_count() > 0);
                assert!(c.pending() > 0);
            } else {
                break;
            }
        }

        assert_eq!(combined, expected.entries, "page_limit {page_limit}");
        assert!(page_count >= 1);
    }
}

#[test]
fn spec_table_depth_folding_and_error_conditions() {
    let chain = vec![
        make_obj(0, None, 8),
        make_obj(1, Some(0), 8),
        make_obj(2, Some(1), 8),
    ];
    // The documented per-entry charge (social.rs): two digests plus the
    // author claim bytes. entry_cost itself is pub(super) on main.
    let item_cost = 32 + 32 + chain[0].author.len();

    let missing_root = traverse_page(
        &chain,
        &oid(999),
        &TraversalProfile {
            max_depth: 4,
            max_visited: 4,
            max_bytes: 10_000,
        },
        allow_all,
        None,
    );
    assert_eq!(missing_root, Err(PagingError::MissingRoot));

    let too_small_budget = traverse_page(
        &chain,
        &oid(0),
        &TraversalProfile {
            max_depth: 4,
            max_visited: 4,
            max_bytes: item_cost.saturating_sub(1),
        },
        allow_all,
        None,
    );
    assert_eq!(too_small_budget, Err(PagingError::ItemExceedsBudget));

    let depth_profile = TraversalProfile {
        max_depth: 1,
        max_visited: 10,
        max_bytes: 10_000,
    };
    let folded = traverse_page(&chain, &oid(0), &depth_profile, allow_all, None).unwrap();
    assert!(folded.cursor.is_none());
    assert_eq!(folded.entries.len(), 3);
    assert_eq!(folded.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(folded.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(folded.entries[2].mark, TraversalMark::TruncatedDepth);
    assert_eq!(folded.entries[2].depth, 2);
}

#[test]
fn spec_table_cursor_mismatch_and_revoked_pending_child() {
    let star = vec![
        make_obj(0, None, 2),
        make_obj(1, Some(0), 2),
        make_obj(2, Some(0), 2),
    ];
    let profile_one = TraversalProfile {
        max_depth: 4,
        max_visited: 1,
        max_bytes: 10_000,
    };
    let first = traverse_page(&star, &oid(0), &profile_one, allow_all, None).unwrap();
    let cursor = first.cursor.unwrap();

    let wrong_profile = TraversalProfile {
        max_depth: 4,
        max_visited: 2,
        max_bytes: 10_000,
    };
    assert_eq!(
        traverse_page(
            &star,
            &oid(0),
            &wrong_profile,
            allow_all,
            Some(cursor.clone())
        ),
        Err(PagingError::CursorMismatch)
    );
    assert_eq!(
        traverse_page(
            &star,
            &oid(1),
            &profile_one,
            allow_all,
            Some(cursor.clone())
        ),
        Err(PagingError::CursorMismatch)
    );

    let second = traverse_page(
        &star,
        &oid(0),
        &profile_one,
        |obj| obj.object_id != oid(1),
        Some(cursor),
    )
    .unwrap();
    assert_eq!(second.missing, vec![oid(1)]);
    assert_eq!(second.entries.len(), 1);
    assert_eq!(second.entries[0].object_id, oid(2));
    assert!(second.cursor.is_none());
}
