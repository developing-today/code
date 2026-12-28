#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::note_links` (run 074239, Refs #4405, #20785).

use std::collections::HashSet;

use id_store::documents::DocumentRef;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp,
    check_note_link_op, is_note_link_kind, project_links,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u16(tag: u8, n: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[1..3].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn doc_ref(seed: u8) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", &[b'a', seed]).unwrap()
}

fn arb_surface() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 _-]{1,48}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn check_note_link_op_validates_kind_and_surface(
        surface in arb_surface(),
        bad_kind in "[a-z.]{1,24}".prop_filter("not LINK_KIND", |k| k != LINK_KIND),
        extra in 1usize..=64,
    ) {
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(!is_note_link_kind(&bad_kind));

        let op = NoteLinkOp::Assert {
            source: hash_from_u16(1, 1),
            revision: hash_from_u16(1, 1),
            target: hash_from_u16(1, 2),
            surface,
            pin: None,
        };
        prop_assert!(check_note_link_op(LINK_KIND, &op).is_ok());
        prop_assert!(
            matches!(
                check_note_link_op(&bad_kind, &op),
                Err(NoteLinkError::KindMismatch { .. })
            ),
            "expected KindMismatch for a mismatched link kind"
        );

        let empty_op = NoteLinkOp::Assert {
            source: hash_from_u16(1, 1),
            revision: hash_from_u16(1, 1),
            target: hash_from_u16(1, 2),
            surface: String::new(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &empty_op),
            Err(NoteLinkError::Field(_))
        ));

        let overlong_op = NoteLinkOp::Assert {
            source: hash_from_u16(1, 1),
            revision: hash_from_u16(1, 1),
            target: hash_from_u16(1, 2),
            surface: "x".repeat(MAX_SURFACE_BYTES + extra),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &overlong_op),
            Err(NoteLinkError::Field(_))
        ));

        let nfd_op = NoteLinkOp::Assert {
            source: hash_from_u16(1, 1),
            revision: hash_from_u16(1, 1),
            target: hash_from_u16(1, 2),
            surface: "cafe\u{0301}".to_owned(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &nfd_op),
            Err(NoteLinkError::Field(_))
        ));
    }

    #[test]
    fn project_links_is_order_independent_and_backlinks_invert_links(
        note_count in 2usize..=6,
        specs in prop::collection::vec((0usize..6, 0usize..6, arb_surface(), any::<bool>()), 1..=12),
    ) {
        let note_events: Vec<AppliedNote> = (0..note_count)
            .map(|i| AppliedNote {
                id: hash_from_u16(1, i as u16),
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: doc_ref(i as u8),
                },
            })
            .collect();
        let notes = fold_notes(&note_events).unwrap();

        let links: Vec<AppliedLink> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (s, t, surface, pinned))| {
                let src = hash_from_u16(1, (s % note_count) as u16);
                let tgt = hash_from_u16(1, (t % note_count) as u16);
                AppliedLink {
                    id: hash_from_u16(2, idx as u16),
                    author: [2u8; 32],
                    op: NoteLinkOp::Assert {
                        source: src,
                        revision: src,
                        target: tgt,
                        surface,
                        pin: pinned.then_some(tgt),
                    },
                }
            })
            .collect();

        let mut reversed = links.clone();
        reversed.reverse();

        let proj_fwd = project_links(&notes, &links).unwrap();
        let proj_rev = project_links(&notes, &reversed).unwrap();
        prop_assert_eq!(&proj_fwd, &proj_rev);
        prop_assert_eq!(proj_fwd.edges().len(), links.len());

        for s in 0..note_count {
            let src = hash_from_u16(1, s as u16);
            for t in 0..note_count {
                let tgt = hash_from_u16(1, t as u16);
                let fwd_ids: HashSet<Hash> = proj_fwd
                    .links_from(src)
                    .into_iter()
                    .filter(|e| e.target == tgt)
                    .map(|e| e.id)
                    .collect();
                let back_ids: HashSet<Hash> = proj_fwd
                    .backlinks_to(tgt)
                    .into_iter()
                    .filter(|e| e.source == src)
                    .map(|e| e.id)
                    .collect();
                prop_assert_eq!(fwd_ids, back_ids);
            }
        }
    }

    #[test]
    fn superseded_revision_links_are_dropped_and_head_links_kept(
        old_surface in arb_surface(),
        new_surface in arb_surface(),
    ) {
        let src_create = hash_from_u16(1, 1);
        let src_rev = hash_from_u16(1, 2);
        let tgt = hash_from_u16(1, 3);
        let missing_tgt = hash_from_u16(9, 99);

        let notes = fold_notes(&[
            AppliedNote {
                id: src_create,
                author: [1u8; 32],
                op: NoteOp::Create { content: doc_ref(1) },
            },
            AppliedNote {
                id: src_rev,
                author: [1u8; 32],
                op: NoteOp::Revise {
                    note: src_create,
                    content: doc_ref(2),
                    parents: vec![src_create],
                    proposal: None,
                },
            },
            AppliedNote {
                id: tgt,
                author: [1u8; 32],
                op: NoteOp::Create { content: doc_ref(3) },
            },
        ])
        .unwrap();

        let old_link = AppliedLink {
            id: hash_from_u16(2, 1),
            author: [2u8; 32],
            op: NoteLinkOp::Assert {
                source: src_create,
                revision: src_create,
                target: missing_tgt,
                surface: old_surface,
                pin: None,
            },
        };
        let head_link = AppliedLink {
            id: hash_from_u16(2, 2),
            author: [2u8; 32],
            op: NoteLinkOp::Assert {
                source: src_create,
                revision: src_rev,
                target: tgt,
                surface: new_surface,
                pin: Some(tgt),
            },
        };

        let proj = project_links(&notes, &[old_link, head_link.clone()]).unwrap();
        prop_assert_eq!(proj.edges().len(), 1);
        prop_assert_eq!(proj.edges()[0].id, head_link.id);
        prop_assert_eq!(proj.edges()[0].revision, src_rev);
    }

    #[test]
    fn visible_link_pagination_matches_visible_list_and_blocks_hidden_cursors(
        surfaces in prop::collection::vec(arb_surface(), 2..=8),
        visible_mask in prop::collection::vec(any::<bool>(), 2..=8),
        limit in 1usize..=4,
    ) {
        let count = surfaces.len().min(visible_mask.len());
        let src = hash_from_u16(1, 0);
        let mut note_events = vec![AppliedNote {
            id: src,
            author: [1u8; 32],
            op: NoteOp::Create { content: doc_ref(0) },
        }];
        let mut links = Vec::with_capacity(count);
        let mut visible = HashSet::new();
        visible.insert(src);
        let mut hidden_link_id = None;

        for i in 0..count {
            let tgt = hash_from_u16(1, (i + 1) as u16);
            note_events.push(AppliedNote {
                id: tgt,
                author: [1u8; 32],
                op: NoteOp::Create { content: doc_ref((i + 1) as u8) },
            });
            let lid = hash_from_u16(2, i as u16);
            if visible_mask[i] {
                visible.insert(tgt);
            } else if hidden_link_id.is_none() {
                hidden_link_id = Some(lid);
            }
            links.push(AppliedLink {
                id: lid,
                author: [2u8; 32],
                op: NoteLinkOp::Assert {
                    source: src,
                    revision: src,
                    target: tgt,
                    surface: surfaces[i].clone(),
                    pin: None,
                },
            });
        }

        let notes = fold_notes(&note_events).unwrap();
        let proj = project_links(&notes, &links).unwrap();
        let expected: Vec<Hash> = proj
            .links_from_visible(src, &visible)
            .into_iter()
            .map(|e| e.id)
            .collect();

        let mut collected = Vec::new();
        let mut cursor = None;
        loop {
            let page = proj.links_from_visible_page(src, &visible, limit, cursor);
            prop_assert!(page.edges.len() <= limit);
            for edge in &page.edges {
                prop_assert!(visible.contains(&edge.target));
                collected.push(edge.id);
            }
            if !page.has_next {
                break;
            }
            cursor = page.edges.last().map(|e| e.id);
        }
        prop_assert_eq!(collected, expected);

        if let Some(hidden) = hidden_link_id {
            let hidden_page = proj.links_from_visible_page(src, &visible, limit, Some(hidden));
            prop_assert!(hidden_page.edges.is_empty());
            prop_assert!(!hidden_page.has_next);
        }

        let dup = vec![links[0].clone(), links[0].clone()];
        prop_assert_eq!(
            project_links(&notes, &dup).unwrap_err(),
            LinkProjectionError::DuplicateEvent(links[0].id)
        );
    }
}
