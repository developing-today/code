//! Cross-module property-based tests for `note_links`,
//! `note_projections`, and `related_links` (Refs #4405).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use id_core::id_shape::{ContentId, HashProfile};
use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_links::{
    LINK_KIND, LinkProjection, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp, check_note_link_op,
    is_note_link_kind,
};
use id_store::note_projections::{
    CalendarDate, DatabaseDefinition, NoteProperty, ProjectedNote, PropertyFilter, PropertyValue,
    SortDirection, database_view, journal_view, outline_entries,
};
use id_store::related_links::{LinkTarget, RelatedLink, canonical_links, is_valid_relation};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_note_link_surface_bounds_and_kind_guard(
        surface in "[a-zA-Z0-9 _-]{1,64}",
        extra in 1usize..=64,
        bad_kind in "[a-z]{3,10}\\.[a-z]{3,10}",
    ) {
        prop_assume!(bad_kind != LINK_KIND);

        let op = NoteLinkOp::Assert {
            source: Hash::digest(b"src-note"),
            revision: Hash::digest(b"rev-1"),
            target: Hash::digest(b"dst-note"),
            surface,
            pin: None,
        };
        prop_assert!(is_note_link_kind(LINK_KIND), "assertion failed");
        prop_assert!(!is_note_link_kind(&bad_kind), "assertion failed");
        prop_assert!(check_note_link_op(LINK_KIND, &op).is_ok(), "assertion failed");
        prop_assert!(matches!(
            check_note_link_op(&bad_kind, &op),
            Err(NoteLinkError::KindMismatch { .. })
        ), "assertion failed");

        let too_long = NoteLinkOp::Assert {
            source: Hash::digest(b"src-note"),
            revision: Hash::digest(b"rev-1"),
            target: Hash::digest(b"dst-note"),
            surface: "x".repeat(MAX_SURFACE_BYTES + extra),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &too_long),
            Err(NoteLinkError::Field(_))
        ), "assertion failed");

        let proj = LinkProjection::default();
        prop_assert!(proj.edges().is_empty(), "assertion failed");
        prop_assert!(proj.links_from(Hash::digest(b"src-note")).is_empty(), "assertion failed");
        prop_assert!(proj.backlinks_to(Hash::digest(b"dst-note")).is_empty(), "assertion failed");
    }

    #[test]
    fn prop_calendar_date_journal_and_database_views_respect_read_gate(
        year in 1970u16..=2100,
        month in 1u8..=12,
        day in 1u8..=28,
        scores in prop::collection::vec(0i64..=10_000, 1..=6),
        allow_all in any::<bool>(),
    ) {
        let date = CalendarDate { year, month, day };
        prop_assert!(date.check().is_ok(), "assertion failed");

        let notes: Vec<ProjectedNote> = scores
            .iter()
            .enumerate()
            .map(|(idx, &score)| ProjectedNote {
                note: Hash::digest(format!("note-{idx}").as_bytes()),
                revision: Hash::digest(format!("rev-{idx}").as_bytes()),
                tree: BlockTree {
                    blocks: vec![Block {
                        id: BlockId(format!("b-{idx}")),
                        kind: BlockKind::Paragraph,
                        text: format!("body-{idx}"),
                        children: Vec::new(),
                    }],
                },
                dates: vec![date],
                properties: vec![NoteProperty {
                    name: "score".to_owned(),
                    value: PropertyValue::Integer(score),
                }],
            })
            .collect();

        for n in &notes {
            let entries = outline_entries(&n.tree);
            prop_assert_eq!(entries.len(), 1);
            prop_assert_eq!(entries[0].depth, 0);
        }

        let journal = journal_view(&notes, &|_| allow_all);
        if allow_all {
            prop_assert_eq!(journal.len(), notes.len());
        } else {
            prop_assert!(journal.is_empty(), "assertion failed");
        }

        let def = DatabaseDefinition {
            name: "scores".to_owned(),
            filters: BTreeMap::from([("score".to_owned(), PropertyFilter::Present)]),
            columns: vec!["score".to_owned()],
            sort: Some(("score".to_owned(), SortDirection::Ascending)),
        };
        let rows = database_view(&def, &notes, &|_| allow_all);
        if allow_all {
            prop_assert_eq!(rows.len(), notes.len());
            let mut extracted = Vec::with_capacity(rows.len());
            for row in &rows {
                if let Some(PropertyValue::Integer(v)) = row.cells[0] {
                    extracted.push(*v);
                }
            }
            let mut expected = scores.clone();
            expected.sort();
            prop_assert_eq!(extracted, expected);
        } else {
            prop_assert!(rows.is_empty(), "assertion failed");
        }
    }

    #[test]
    fn prop_related_links_canonical_ordering_is_permutation_invariant(
        seeds in prop::collection::vec(1u8..=200, 1..=6),
        rel in "[a-z][a-z0-9-]{1,10}",
    ) {
        prop_assert!(is_valid_relation(&rel), "assertion failed");
        let mut links: Vec<RelatedLink> = seeds
            .iter()
            .map(|&s| {
                let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &[s; 8]).unwrap();
                RelatedLink::new(&rel, LinkTarget::ContentRef(cid))
            })
            .collect();

        let forward = canonical_links(&links).unwrap();
        links.reverse();
        let reversed = canonical_links(&links).unwrap();
        prop_assert_eq!(forward, reversed);
    }
}
