//! Property-based tests for `id_store::note_links` (audit batch 2027-01-01T18:35:39Z).
//!
//! Covers:
//! - `is_note_link_kind` exact string matching
//! - `check_note_link_op` surface byte-length boundaries (`0`, `1..=MAX_SURFACE_BYTES`, `> MAX_SURFACE_BYTES`), NFC enforcement, and `KindMismatch`
//! - `NoteLinkOp` JSON round-trip determinism
//! - `project_links` order independence, deterministic sort order, and backlink duality
//! - `project_links` error variants (`DuplicateEvent`, `UnknownSource`, `RevisionNotOfSource`, `UnknownTarget`, `PinNotOfTarget`)
//! - `links_from_visible_page` / `backlinks_to_visible_page` cursor isolation (hidden/unknown cursor yields empty page with `has_next == false`)

use std::collections::HashSet;

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjection, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError,
    NoteLinkOp, check_note_link_op, is_note_link_kind, project_links,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn make_doc(body: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", body)
        .map_err(|e| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {e}")))
}

fn make_create(id: u8, body: &[u8]) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash_u8(id),
        author: author_u8(1),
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
        id: hash_u8(id),
        author: author_u8(1),
        op: NoteOp::Revise {
            note: hash_u8(note),
            content: make_doc(body)?,
            parents: parents.iter().map(|p| hash_u8(*p)).collect(),
            proposal: None,
        },
    })
}

fn make_assert(
    id: u8,
    source: u8,
    revision: u8,
    target: u8,
    surface: String,
    pin: Option<u8>,
) -> AppliedLink {
    AppliedLink {
        id: hash_u8(id),
        author: author_u8(2),
        op: NoteLinkOp::Assert {
            source: hash_u8(source),
            revision: hash_u8(revision),
            target: hash_u8(target),
            surface,
            pin: pin.map(hash_u8),
        },
    }
}

proptest! {
    #[test]
    fn kind_and_surface_validation_boundaries(
        wrong_kind in "[a-z.]{1,20}",
        len in 1usize..=MAX_SURFACE_BYTES,
        extra in 1usize..=32usize,
    ) {
        prop_assert!(is_note_link_kind(LINK_KIND));
        if wrong_kind != LINK_KIND {
            prop_assert!(!is_note_link_kind(&wrong_kind));
            let op = NoteLinkOp::Assert {
                source: hash_u8(1),
                revision: hash_u8(1),
                target: hash_u8(2),
                surface: String::from("ok"),
                pin: None,
            };
            prop_assert_eq!(
                check_note_link_op(&wrong_kind, &op),
                Err(NoteLinkError::KindMismatch { kind: wrong_kind })
            );
        }

        let valid_op = NoteLinkOp::Assert {
            source: hash_u8(1),
            revision: hash_u8(1),
            target: hash_u8(2),
            surface: "a".repeat(len),
            pin: Some(hash_u8(2)),
        };
        prop_assert_eq!(check_note_link_op(LINK_KIND, &valid_op), Ok(()));

        let encoded = serde_json::to_string(&valid_op)
            .map_err(|e| TestCaseError::fail(format!("serialize NoteLinkOp: {e}")))?;
        let decoded: NoteLinkOp = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize NoteLinkOp: {e}")))?;
        prop_assert_eq!(decoded, valid_op);

        let too_long = NoteLinkOp::Assert {
            source: hash_u8(1),
            revision: hash_u8(1),
            target: hash_u8(2),
            surface: "a".repeat(MAX_SURFACE_BYTES.saturating_add(extra)),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &too_long),
            Err(NoteLinkError::Field(_))
        ));
    }

    #[test]
    fn project_links_is_order_independent_and_preserves_backlink_duality(
        surfaces in prop::collection::vec("[a-z]{1,10}", 1..=5usize),
        page_limit in 1usize..=4usize,
    ) {
        let note_events = vec![
            make_create(1, b"source note")?,
            make_create(2, b"target note")?,
            make_create(3, b"hidden target")?,
        ];
        let notes = fold_notes(&note_events)
            .map_err(|e| TestCaseError::fail(format!("fold_notes failed: {e}")))?;

        let mut links: Vec<AppliedLink> = Vec::new();
        for (idx, surface) in surfaces.iter().enumerate() {
            let link_id = u8::try_from(idx.saturating_add(10))
                .map_err(|_| TestCaseError::fail("link id overflow"))?;
            let target = if idx % 2 == 0 { 2 } else { 3 };
            links.push(make_assert(link_id, 1, 1, target, surface.clone(), Some(target)));
        }

        let forward = project_links(&notes, &links)
            .map_err(|e| TestCaseError::fail(format!("forward project_links failed: {e}")))?;
        let mut reversed_links = links;
        reversed_links.reverse();
        let backward = project_links(&notes, &reversed_links)
            .map_err(|e| TestCaseError::fail(format!("backward project_links failed: {e}")))?;
        prop_assert_eq!(&forward, &backward);

        // Every edge from 1 to 2 appears in both links_from(1) and backlinks_to(2).
        let from_1 = forward.links_from(hash_u8(1));
        prop_assert_eq!(from_1.len(), forward.edges().len());
        let back_2 = forward.backlinks_to(hash_u8(2));
        let fwd_to_2 = from_1
            .iter()
            .filter(|edge| edge.target == hash_u8(2))
            .count();
        prop_assert_eq!(back_2.len(), fwd_to_2);

        // Hidden note 3 must never leak through visible queries or cursor lookup.
        let mut visible = HashSet::new();
        visible.insert(hash_u8(1));
        visible.insert(hash_u8(2));
        let vis_from_1 = forward.links_from_visible(hash_u8(1), &visible);
        prop_assert!(vis_from_1.iter().all(|e| e.target == hash_u8(2)));

        let first_page = forward.links_from_visible_page(hash_u8(1), &visible, page_limit, None);
        prop_assert!(first_page.edges.len() <= page_limit);
        prop_assert_eq!(
            first_page.has_next,
            first_page.edges.len() < vis_from_1.len()
        );

        // If any link targets hidden note 3, using that link ID as cursor returns empty page.
        if let Some(hidden_edge) = forward.edges().iter().find(|e| e.target == hash_u8(3)) {
            let hidden_page = forward.links_from_visible_page(
                hash_u8(1),
                &visible,
                page_limit,
                Some(hidden_edge.id),
            );
            prop_assert!(hidden_page.edges.is_empty());
            prop_assert!(!hidden_page.has_next);
        }
    }
}

#[test]
fn validation_errors_nfc_and_superseded_head_skip() {
    let empty_surface = NoteLinkOp::Assert {
        source: hash_u8(1),
        revision: hash_u8(1),
        target: hash_u8(2),
        surface: String::new(),
        pin: None,
    };
    assert!(matches!(
        check_note_link_op(LINK_KIND, &empty_surface),
        Err(NoteLinkError::Field(_))
    ));

    // NFD "e\u{0301}" must be rejected; NFC "\u{00e9}" must be accepted.
    let nfd = NoteLinkOp::Assert {
        source: hash_u8(1),
        revision: hash_u8(1),
        target: hash_u8(2),
        surface: String::from("e\u{0301}"),
        pin: None,
    };
    assert!(matches!(
        check_note_link_op(LINK_KIND, &nfd),
        Err(NoteLinkError::Field(_))
    ));
    let nfc = NoteLinkOp::Assert {
        source: hash_u8(1),
        revision: hash_u8(1),
        target: hash_u8(2),
        surface: String::from("\u{00e9}"),
        pin: None,
    };
    assert_eq!(check_note_link_op(LINK_KIND, &nfc), Ok(()));

    let empty_proj = LinkProjection::default();
    assert!(empty_proj.edges().is_empty());
    assert!(empty_proj.links_from(hash_u8(1)).is_empty());
    assert!(empty_proj.backlinks_to(hash_u8(2)).is_empty());
}

#[test]
fn project_links_error_variants_and_superseded_revision_behavior() -> Result<(), TestCaseError> {
    let events = vec![
        make_create(1, b"v1")?,
        make_revise(10, 1, b"v2", &[1])?,
        make_create(2, b"target")?,
    ];
    let notes = fold_notes(&events)
        .map_err(|e| TestCaseError::fail(format!("fold_notes failed: {e}")))?;

    // Duplicate event ID
    let dup = vec![
        make_assert(50, 1, 10, 2, String::from("a"), None),
        make_assert(50, 1, 10, 2, String::from("b"), None),
    ];
    assert_eq!(
        project_links(&notes, &dup),
        Err(LinkProjectionError::DuplicateEvent(hash_u8(50)))
    );

    // Unknown source
    let unk_src = vec![make_assert(51, 99, 99, 2, String::from("a"), None)];
    assert_eq!(
        project_links(&notes, &unk_src),
        Err(LinkProjectionError::UnknownSource {
            link: hash_u8(51),
            note: hash_u8(99),
        })
    );

    // Revision not of source
    let bad_rev = vec![make_assert(52, 1, 2, 2, String::from("a"), None)];
    assert_eq!(
        project_links(&notes, &bad_rev),
        Err(LinkProjectionError::RevisionNotOfSource {
            link: hash_u8(52),
            revision: hash_u8(2),
            note: hash_u8(1),
        })
    );

    // Unknown target on current head
    let unk_tgt = vec![make_assert(53, 1, 10, 99, String::from("a"), None)];
    assert_eq!(
        project_links(&notes, &unk_tgt),
        Err(LinkProjectionError::UnknownTarget {
            link: hash_u8(53),
            target: hash_u8(99),
        })
    );

    // Pin not of target on current head
    let bad_pin = vec![make_assert(54, 1, 10, 2, String::from("a"), Some(10))];
    assert_eq!(
        project_links(&notes, &bad_pin),
        Err(LinkProjectionError::PinNotOfTarget {
            link: hash_u8(54),
            pin: hash_u8(10),
            target: hash_u8(2),
        })
    );

    // Superseded revision (1) skips target/pin validation and drops out of projection
    let superseded = vec![make_assert(55, 1, 1, 99, String::from("old"), Some(88))];
    let proj = project_links(&notes, &superseded)
        .map_err(|e| TestCaseError::fail(format!("superseded link failed: {e}")))?;
    assert!(proj.edges().is_empty());

    Ok(())
}
