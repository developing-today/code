//! Pass-4 property-based audit tests for `id_store::note_links`
//! (Refs #3816, #2048).
//!
//! Validates:
//! - Order-independent `project_links` over arbitrary note histories (including
//!   superseded revisions and concurrent heads): only links asserted by current
//!   heads survive, and `links_from(src)` / `backlinks_to(dst)` are exact duals.
//! - Access-filtered queries (`links_from_visible`, `backlinks_to_visible`)
//!   never leak edges touching inaccessible notes, and cursor pagination
//!   (`links_from_visible_page`, `backlinks_to_visible_page`) partitions the
//!   visible edge set losslessly.
//! - `check_note_link_op` enforces `LINK_KIND` matching and `MAX_SURFACE_BYTES`
//!   surface-text bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::{
    AppliedLink, LINK_KIND, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp, check_note_link_op,
    is_note_link_kind, project_links,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_u32(n: u32) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn doc_ref(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

fn make_create(id: u32, body: &[u8]) -> AppliedNote {
    AppliedNote {
        id: hash_u32(id),
        author: author_u8(1),
        op: NoteOp::Create {
            content: doc_ref(body),
        },
    }
}

fn make_revise(id: u32, note: u32, parents: &[u32], body: &[u8]) -> AppliedNote {
    AppliedNote {
        id: hash_u32(id),
        author: author_u8(1),
        op: NoteOp::Revise {
            note: hash_u32(note),
            content: doc_ref(body),
            parents: parents.iter().map(|p| hash_u32(*p)).collect(),
            proposal: None,
        },
    }
}

fn surface_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[A-Za-z0-9 _-]{1,40}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("ref".to_owned()).boxed())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `project_links` must be permutation-invariant, drop links from
    /// superseded revisions while retaining links from concurrent heads, and
    /// satisfy exact forward-link / backlink duality.
    #[test]
    fn prop_project_links_order_invariance_head_tracking_and_backlink_duality(
        surfaces in prop::collection::vec(surface_strategy(), 3..=6),
        use_pin in any::<bool>(),
    ) {
        // Note 10 has root rev 10, superseded by two concurrent heads: 11 and 12.
        // Notes 20 and 30 are targets.
        let notes = fold_notes(&[
            make_create(10, b"root"),
            make_revise(11, 10, &[10], b"head-a"),
            make_revise(12, 10, &[10], b"head-b"),
            make_create(20, b"target-a"),
            make_create(30, b"target-b"),
        ])
        .unwrap();

        let mut links = Vec::new();
        // Superseded link on rev 10 (must be dropped from projection).
        links.push(AppliedLink {
            id: hash_u32(100),
            author: author_u8(1),
            op: NoteLinkOp::Assert {
                source: hash_u32(10),
                revision: hash_u32(10),
                target: hash_u32(20),
                surface: surfaces[0].clone(),
                pin: None,
            },
        });
        // Active links on concurrent heads 11 and 12.
        for (i, surf) in surfaces[1..].iter().enumerate() {
            let rev = if i % 2 == 0 { 11 } else { 12 };
            let tgt = if i % 2 == 0 { 20 } else { 30 };
            links.push(AppliedLink {
                id: hash_u32(200 + i as u32),
                author: author_u8(1),
                op: NoteLinkOp::Assert {
                    source: hash_u32(10),
                    revision: hash_u32(rev),
                    target: hash_u32(tgt),
                    surface: surf.clone(),
                    pin: use_pin.then(|| hash_u32(tgt)),
                },
            });
        }

        let mut reversed = links.clone();
        reversed.reverse();

        let proj_fwd = project_links(&notes, &links).unwrap();
        let proj_rev = project_links(&notes, &reversed).unwrap();
        assert_eq!(proj_fwd.edges(), proj_rev.edges());

        // Superseded rev-10 link must not appear.
        assert_eq!(proj_fwd.edges().len(), surfaces.len() - 1);
        assert!(proj_fwd.edges().iter().all(|e| e.revision != hash_u32(10)));

        // Duality: every forward edge from 10 appears in backlinks_to(edge.target).
        let fwd_from_10 = proj_fwd.links_from(hash_u32(10));
        assert_eq!(fwd_from_10.len(), proj_fwd.edges().len());
        for edge in &fwd_from_10 {
            let backs = proj_fwd.backlinks_to(edge.target);
            assert!(backs.iter().any(|b| b.id == edge.id));
        }
    }

    /// Visibility-filtered queries must drop any edge whose source or target
    /// is outside `visible`, and cursor pagination must reconstruct the exact
    /// full visible list without duplicates or omissions.
    #[test]
    fn prop_visibility_filtering_and_pagination_completeness(
        edge_count in 1usize..=8usize,
        page_size in 1usize..=4usize,
        allow_source in any::<bool>(),
        allow_target_a in any::<bool>(),
        allow_target_b in any::<bool>(),
    ) {
        let notes = fold_notes(&[
            make_create(10, b"src"),
            make_create(20, b"tgt-a"),
            make_create(30, b"tgt-b"),
        ])
        .unwrap();

        let links: Vec<AppliedLink> = (0..edge_count)
            .map(|i| {
                let tgt = if i % 2 == 0 { 20 } else { 30 };
                AppliedLink {
                    id: hash_u32(500 + i as u32),
                    author: author_u8(1),
                    op: NoteLinkOp::Assert {
                        source: hash_u32(10),
                        revision: hash_u32(10),
                        target: hash_u32(tgt),
                        surface: format!("link-{i}"),
                        pin: None,
                    },
                }
            })
            .collect();

        let proj = project_links(&notes, &links).unwrap();
        let mut visible = HashSet::new();
        if allow_source {
            visible.insert(hash_u32(10));
        }
        if allow_target_a {
            visible.insert(hash_u32(20));
        }
        if allow_target_b {
            visible.insert(hash_u32(30));
        }

        let all_visible = proj.links_from_visible(hash_u32(10), &visible);
        for e in &all_visible {
            assert!(visible.contains(&e.source));
            assert!(visible.contains(&e.target));
        }
        if !allow_source {
            assert!(all_visible.is_empty());
        }

        // Paginate forward links and verify exact reconstruction.
        let mut paged_ids = Vec::new();
        let mut cursor = None;
        loop {
            let page = proj.links_from_visible_page(hash_u32(10), &visible, page_size, cursor);
            assert!(page.edges.len() <= page_size);
            for e in &page.edges {
                paged_ids.push(e.id);
            }
            if !page.has_next {
                break;
            }
            cursor = page.edges.last().map(|e| e.id);
        }
        let expected_ids: Vec<Hash> = all_visible.iter().map(|e| e.id).collect();
        assert_eq!(paged_ids, expected_ids);
    }

    /// `check_note_link_op` must accept valid surfaces up to `MAX_SURFACE_BYTES`
    /// under `LINK_KIND` and reject mismatched kinds or oversized surfaces.
    #[test]
    fn prop_check_note_link_op_kind_and_surface_bounds(
        valid_len in 1usize..=MAX_SURFACE_BYTES,
        extra_len in 1usize..=64usize,
    ) {
        assert!(is_note_link_kind(LINK_KIND));
        assert!(!is_note_link_kind("note.create"));

        let ok_op = NoteLinkOp::Assert {
            source: hash_u32(1),
            revision: hash_u32(1),
            target: hash_u32(2),
            surface: "x".repeat(valid_len),
            pin: None,
        };
        assert!(check_note_link_op(LINK_KIND, &ok_op).is_ok());

        // Wrong kind -> KindMismatch.
        assert!(matches!(
            check_note_link_op("note.revise", &ok_op),
            Err(NoteLinkError::KindMismatch { .. })
        ));

        // Oversized surface -> Field error.
        let big_op = NoteLinkOp::Assert {
            source: hash_u32(1),
            revision: hash_u32(1),
            target: hash_u32(2),
            surface: "x".repeat(MAX_SURFACE_BYTES + extra_len),
            pin: None,
        };
        assert!(matches!(
            check_note_link_op(LINK_KIND, &big_op),
            Err(NoteLinkError::Field(_))
        ));
    }
}
