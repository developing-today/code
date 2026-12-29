//! Property-based tests for `id_store::note_links` op validation, permutation
//! invariance, backlink inversion, visibility-filtered pagination, and error
//! guards (Refs #13583, #3816, #2048, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashSet;

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp,
    check_note_link_op, is_note_link_kind, project_links,
};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn check_note_link_op_enforces_kind_surface_bounds_and_nfc(
        surface in "[a-zA-Z0-9 _-]{1,64}",
        extra_bytes in 1usize..=32,
        bad_kind in "[a-z]{3,10}\\.[a-z]{3,10}",
    ) {
        prop_assume!(bad_kind != LINK_KIND);
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(!is_note_link_kind(&bad_kind));

        let valid_op = NoteLinkOp::Assert {
            source: Hash::digest(b"s"),
            revision: Hash::digest(b"r"),
            target: Hash::digest(b"t"),
            surface,
            pin: None,
        };
        prop_assert!(check_note_link_op(LINK_KIND, &valid_op).is_ok());
        prop_assert!(matches!(
            check_note_link_op(&bad_kind, &valid_op),
            Err(NoteLinkError::KindMismatch { .. })
        ), "expected KindMismatch");

        let empty_op = NoteLinkOp::Assert {
            source: Hash::digest(b"s"),
            revision: Hash::digest(b"r"),
            target: Hash::digest(b"t"),
            surface: String::new(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &empty_op),
            Err(NoteLinkError::Field(_))
        ));

        let long_op = NoteLinkOp::Assert {
            source: Hash::digest(b"s"),
            revision: Hash::digest(b"r"),
            target: Hash::digest(b"t"),
            surface: "s".repeat(MAX_SURFACE_BYTES + extra_bytes),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &long_op),
            Err(NoteLinkError::Field(_))
        ));

        let nfd_op = NoteLinkOp::Assert {
            source: Hash::digest(b"s"),
            revision: Hash::digest(b"r"),
            target: Hash::digest(b"t"),
            surface: "cafe\u{0301}".to_owned(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &nfd_op),
            Err(NoteLinkError::Field(_))
        ));
    }

    #[test]
    fn project_links_is_permutation_invariant_and_paginates_visible_edges_exactly(
        note_count in 2usize..=6,
        edge_specs in prop::collection::vec((0usize..6, 0usize..6, "[a-z]{1,8}", any::<bool>()), 1..=16),
        visible_mask in any::<u8>(),
        page_limit in 1usize..=4,
    ) {
        let owner = [7u8; 32];
        let doc = DocumentRef::for_bytes("text/plain", b"note body").expect("doc");
        let mut store = NoteCheckpoints::new();
        let mut note_ids = Vec::with_capacity(note_count);
        for i in 0..note_count {
            let id = Hash::digest(&format!("note-{i}").into_bytes());
            store.create(id, owner, doc.clone()).expect("create note");
            note_ids.push(id);
        }
        let notes = store.notes().expect("notes");

        let mut links = Vec::with_capacity(edge_specs.len());
        for (idx, (s_idx, t_idx, surface, pin_flag)) in edge_specs.into_iter().enumerate() {
            let src = note_ids[s_idx % note_count];
            let dst = note_ids[t_idx % note_count];
            links.push(AppliedLink {
                id: Hash::digest(&format!("link-{idx}").into_bytes()),
                author: owner,
                op: NoteLinkOp::Assert {
                    source: src,
                    revision: src,
                    target: dst,
                    surface,
                    pin: if pin_flag { Some(dst) } else { None },
                },
            });
        }

        let proj_fwd = project_links(&notes, &links).expect("project forward");
        let mut notes_rev = notes.clone();
        notes_rev.reverse();
        let mut links_rev = links.clone();
        links_rev.reverse();
        let proj_rev = project_links(&notes_rev, &links_rev).expect("project reversed");
        prop_assert_eq!(&proj_fwd, &proj_rev);

        // Edges must be sorted by (source, target, surface, id).
        for pair in proj_fwd.edges().windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            prop_assert!(
                (a.source, a.target, a.surface.as_str(), a.id)
                    <= (b.source, b.target, b.surface.as_str(), b.id)
            );
        }

        // Backlinks must invert links_from across all notes.
        let visible: HashSet<Hash> = note_ids
            .iter()
            .enumerate()
            .filter(|(i, _)| (visible_mask >> (i % 8)) & 1 == 1)
            .map(|(_, id)| *id)
            .collect();

        for &nid in &note_ids {
            let out_vis = proj_fwd.links_from_visible(nid, &visible);
            for e in &out_vis {
                prop_assert!(visible.contains(&e.source) && visible.contains(&e.target));
            }
            // Paginated walk over visible outgoing edges must match out_vis exactly.
            let mut paged_ids = Vec::new();
            let mut cursor = None;
            loop {
                let page = proj_fwd.links_from_visible_page(nid, &visible, page_limit, cursor);
                prop_assert!(page.edges.len() <= page_limit);
                for e in &page.edges {
                    paged_ids.push(e.id);
                }
                if !page.has_next {
                    break;
                }
                cursor = page.edges.last().map(|e| e.id);
            }
            let expected_ids: Vec<Hash> = out_vis.iter().map(|e| e.id).collect();
            prop_assert_eq!(paged_ids, expected_ids);

            // Unknown cursor always returns empty page with has_next == false.
            let stray = proj_fwd.backlinks_to_visible_page(
                nid,
                &visible,
                page_limit,
                Some(Hash::digest(b"nonexistent-cursor")),
            );
            prop_assert!(stray.edges.is_empty());
            prop_assert!(!stray.has_next);
        }
    }

    #[test]
    fn project_links_rejects_duplicate_ids_and_unknown_endpoints(
        seed in any::<[u8; 32]>(),
    ) {
        let owner = [9u8; 32];
        let doc = DocumentRef::for_bytes("text/plain", b"body").expect("doc");
        let n1 = Hash::digest(&seed);
        let missing = Hash::digest(b"missing-note");
        let mut store = NoteCheckpoints::new();
        store.create(n1, owner, doc).expect("create n1");
        let notes = store.notes().expect("notes");

        let dup_id = Hash::digest(b"dup-link");
        let link = AppliedLink {
            id: dup_id,
            author: owner,
            op: NoteLinkOp::Assert {
                source: n1,
                revision: n1,
                target: n1,
                surface: "self".to_owned(),
                pin: None,
            },
        };
        prop_assert_eq!(
            project_links(&notes, &[link.clone(), link]),
            Err(LinkProjectionError::DuplicateEvent(dup_id))
        );

        let bad_target = AppliedLink {
            id: Hash::digest(b"bad-dst"),
            author: owner,
            op: NoteLinkOp::Assert {
                source: n1,
                revision: n1,
                target: missing,
                surface: "broken".to_owned(),
                pin: None,
            },
        };
        prop_assert!(matches!(
            project_links(&notes, &[bad_target]),
            Err(LinkProjectionError::UnknownTarget { .. })
        ), "expected UnknownTarget");
    }
}
