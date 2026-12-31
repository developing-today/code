//! Pass 5 Batch 18 property-based audit tests for `id_store::note_links`.
//!
//! Covers `is_note_link_kind`, `check_note_link_op` surface byte-length and NFC
//! boundaries, `NoteLinkOp` serde round-trips, `project_links` permutation
//! invariance, head-only filtering, backlink duality, error variants, and
//! derived-visibility pagination cursor isolation.
//!
//! Refs #13582, Refs #13583, Refs #2048, Refs #3816, Refs #4372.

use std::collections::{BTreeSet, HashSet};

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp,
    check_note_link_op, is_note_link_kind, project_links,
};
use id_store::notes::{AppliedNote, NoteOp, NoteRecord, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author_from_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn make_doc(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes)
        .map_err(|e| TestCaseError::fail(e.to_string()))
}

fn make_create(id: u8, body: &[u8]) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash_from_u8(id),
        author: author_from_u8(1),
        op: NoteOp::Create {
            content: make_doc(body)?,
        },
    })
}

fn make_revise(
    id: u8,
    note: u8,
    body: &[u8],
    parents: &[u8],
) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash_from_u8(id),
        author: author_from_u8(1),
        op: NoteOp::Revise {
            note: hash_from_u8(note),
            content: make_doc(body)?,
            parents: parents.iter().map(|p| hash_from_u8(*p)).collect(),
            proposal: None,
        },
    })
}

fn make_link(
    id: u8,
    source: u8,
    revision: u8,
    target: u8,
    surface: String,
    pin: Option<u8>,
) -> AppliedLink {
    AppliedLink {
        id: hash_from_u8(id),
        author: author_from_u8(2),
        op: NoteLinkOp::Assert {
            source: hash_from_u8(source),
            revision: hash_from_u8(revision),
            target: hash_from_u8(target),
            surface,
            pin: pin.map(hash_from_u8),
        },
    }
}

proptest! {
    #[test]
    fn check_note_link_op_surface_boundaries_and_serde(
        len in 0usize..=(MAX_SURFACE_BYTES + 16),
        bad_kind in "[a-z.]{1,20}".prop_filter("not note.link", |k| k != LINK_KIND),
        pin_opt in prop::option::of(1u8..=250u8),
    ) {
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(!is_note_link_kind(&bad_kind));

        let surface = "a".repeat(len);
        let op = NoteLinkOp::Assert {
            source: hash_from_u8(1),
            revision: hash_from_u8(1),
            target: hash_from_u8(2),
            surface,
            pin: pin_opt.map(hash_from_u8),
        };

        // Serde JSON round-trip.
        let encoded = serde_json::to_string(&op)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: NoteLinkOp = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, op.clone());

        // Wrong kind always produces KindMismatch.
        prop_assert_eq!(
            check_note_link_op(&bad_kind, &op),
            Err(NoteLinkError::KindMismatch { kind: bad_kind })
        );

        // Exact length boundary check for NFC ASCII surface.
        let res = check_note_link_op(LINK_KIND, &op);
        if len == 0 || len > MAX_SURFACE_BYTES {
            prop_assert!(matches!(res, Err(NoteLinkError::Field(_))));
        } else {
            prop_assert_eq!(res, Ok(()));
        }

        // Non-NFC surface (decomposed e + combining acute) is rejected.
        let nfd_op = NoteLinkOp::Assert {
            source: hash_from_u8(1),
            revision: hash_from_u8(1),
            target: hash_from_u8(2),
            surface: "e\u{0301}".to_owned(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &nfd_op),
            Err(NoteLinkError::Field(_))
        ));
    }

    #[test]
    fn project_links_permutation_invariance_duality_and_pagination(
        edge_specs in prop::collection::vec((1u8..=6u8, 1u8..=6u8, "[a-z]{1,8}"), 0..16),
        visible_mask in 0u8..=63u8,
        page_limit in 1usize..=5usize,
    ) {
        let mut note_events = Vec::new();
        for nid in 1u8..=6u8 {
            note_events.push(make_create(nid, format!("note-{nid}").as_bytes())?);
        }
        let notes: Vec<NoteRecord> = fold_notes(&note_events)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut links = Vec::with_capacity(edge_specs.len());
        for (idx, (src, dst, surf)) in edge_specs.into_iter().enumerate() {
            let link_id = u8::try_from(100 + idx).unwrap_or(250);
            links.push(make_link(link_id, src, src, dst, surf, Some(dst)));
        }

        let proj_fwd = project_links(&notes, &links)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut rev_notes = notes.clone();
        rev_notes.reverse();
        let mut rev_links = links.clone();
        rev_links.reverse();
        let proj_rev = project_links(&rev_notes, &rev_links)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Permutation invariance over both notes and links.
        prop_assert_eq!(&proj_fwd, &proj_rev);

        // Backlink duality across all nodes.
        for s in 1u8..=6u8 {
            let sh = hash_from_u8(s);
            for edge in proj_fwd.links_from(sh) {
                let back = proj_fwd.backlinks_to(edge.target);
                prop_assert!(back.iter().any(|b| b.id == edge.id));
            }
        }

        // Visible set + pagination equivalence and hidden-cursor isolation.
        let mut visible = HashSet::new();
        for nid in 1u8..=6u8 {
            if ((visible_mask >> (nid - 1)) & 1) == 1 {
                visible.insert(hash_from_u8(nid));
            }
        }

        let visible_edge_ids: BTreeSet<Hash> = proj_fwd
            .edges()
            .iter()
            .filter(|e| visible.contains(&e.source) && visible.contains(&e.target))
            .map(|e| e.id)
            .collect();

        for nid in 1u8..=6u8 {
            let nh = hash_from_u8(nid);
            let expected_out = proj_fwd.links_from_visible(nh, &visible);
            let mut collected = Vec::new();
            let mut cursor: Option<Hash> = None;
            loop {
                let page = proj_fwd.links_from_visible_page(nh, &visible, page_limit, cursor);
                prop_assert!(page.edges.len() <= page_limit);
                if let Some(last) = page.edges.last() {
                    cursor = Some(last.id);
                }
                collected.extend(page.edges);
                if !page.has_next {
                    break;
                }
            }
            prop_assert_eq!(collected, expected_out);

            // Hidden/unknown cursor always yields an empty page with has_next == false.
            let unknown_cursor = hash_from_u8(255);
            let empty_page =
                proj_fwd.links_from_visible_page(nh, &visible, page_limit, Some(unknown_cursor));
            prop_assert!(empty_page.edges.is_empty());
            prop_assert!(!empty_page.has_next);

            for edge in proj_fwd.edges() {
                if !visible_edge_ids.contains(&edge.id) {
                    let hidden_page =
                        proj_fwd.links_from_visible_page(nh, &visible, page_limit, Some(edge.id));
                    prop_assert!(hidden_page.edges.is_empty());
                    prop_assert!(!hidden_page.has_next);
                }
            }
        }
    }

    #[test]
    fn project_links_head_filtering_and_error_variants(
        surface in "[a-z]{1,12}",
    ) {
        // Note 10 revised to head 11 (10 is superseded); Note 20 has head 20.
        let note_events = vec![
            make_create(10, b"v1")?,
            make_revise(11, 10, b"v2", &[10])?,
            make_create(20, b"target")?,
        ];
        let notes = fold_notes(&note_events)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Superseded revision 10 pointing to missing target 99 is dropped before target validation.
        let superseded = make_link(1, 10, 10, 99, surface.clone(), Some(99));
        let head_valid = make_link(2, 10, 11, 20, surface.clone(), Some(20));
        let proj = project_links(&notes, &[superseded, head_valid.clone()])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(proj.edges().len(), 1);
        prop_assert_eq!(proj.edges()[0].id, hash_from_u8(2));

        // DuplicateEvent
        let dup = project_links(&notes, &[head_valid.clone(), head_valid]);
        prop_assert_eq!(dup, Err(LinkProjectionError::DuplicateEvent(hash_from_u8(2))));

        // UnknownSource
        let unk_src = project_links(&notes, &[make_link(3, 88, 88, 20, surface.clone(), None)]);
        let is_unknown_source =
            matches!(unk_src, Err(LinkProjectionError::UnknownSource { .. }));
        prop_assert!(is_unknown_source);

        // RevisionNotOfSource
        let bad_rev = project_links(&notes, &[make_link(4, 10, 20, 20, surface.clone(), None)]);
        let is_revision_not_of_source =
            matches!(bad_rev, Err(LinkProjectionError::RevisionNotOfSource { .. }));
        prop_assert!(is_revision_not_of_source);

        // UnknownTarget on current head
        let unk_tgt = project_links(&notes, &[make_link(5, 10, 11, 77, surface.clone(), None)]);
        let is_unknown_target =
            matches!(unk_tgt, Err(LinkProjectionError::UnknownTarget { .. }));
        prop_assert!(is_unknown_target);

        // PinNotOfTarget on current head
        let bad_pin = project_links(&notes, &[make_link(6, 10, 11, 20, surface, Some(11))]);
        let is_pin_not_of_target =
            matches!(bad_pin, Err(LinkProjectionError::PinNotOfTarget { .. }));
        prop_assert!(is_pin_not_of_target);
    }
}
