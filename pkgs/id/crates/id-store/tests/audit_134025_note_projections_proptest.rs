#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::note_projections` (audit batch 2026-12-26T13:40:25Z).
//!
//! Covers:
//! - Gregorian & leap-year validation in `CalendarDate::check`
//! - Outline unfolding, folding monotonicity, and read-authority gating in `readable_outline`
//! - Journal date/note ordering, read-authority omission, and `capture_target` enforcement
//! - Database filter evaluation, column projection cardinality, and `describe_cell_edit` gating
//! - Transclusion read-authority and whole-note degradation in `render_transclusion`

use std::collections::{BTreeMap, BTreeSet};

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_projections::{
    CalendarDate, CaptureTarget, DatabaseDefinition, DateError, NoteProperty, OutlineMode,
    ProjectedNote, PropertyFilter, PropertyValue, SortDirection, TransclusionRender,
    capture_target, database_view, describe_cell_edit, folded_entries, journal_view,
    outline_entries, readable_outline, render_transclusion,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_byte(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn valid_date_strategy() -> impl Strategy<Value = CalendarDate> {
    (1970u16..=2100u16, 1u8..=12u8).prop_flat_map(|(year, month)| {
        let max_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                if leap { 29 } else { 28 }
            }
            _ => 28,
        };
        (Just(year), Just(month), 1u8..=max_day).prop_map(|(y, m, d)| CalendarDate {
            year: y,
            month: m,
            day: d,
        })
    })
}

fn make_two_level_tree(root_count: usize, children_per_root: usize) -> BlockTree {
    let mut blocks = Vec::with_capacity(root_count);
    for r in 0..root_count {
        let mut children = Vec::with_capacity(children_per_root);
        for c in 0..children_per_root {
            children.push(Block {
                id: BlockId(format!("r{r}-c{c}")),
                kind: BlockKind::Paragraph,
                text: format!("child {r}-{c}"),
                children: Vec::new(),
            });
        }
        blocks.push(Block {
            id: BlockId(format!("r{r}")),
            kind: BlockKind::Heading { level: 1 },
            text: format!("root {r}"),
            children,
        });
    }
    BlockTree { blocks }
}

proptest! {
    #[test]
    fn calendar_date_check_accepts_valid_dates_and_rejects_out_of_range(
        date in valid_date_strategy(),
        bad_month in prop_oneof![Just(0u8), 13u8..=255u8],
    ) {
        prop_assert!(date.check().is_ok());

        let invalid_m = CalendarDate {
            year: date.year,
            month: bad_month,
            day: 1,
        };
        prop_assert_eq!(invalid_m.check(), Err(DateError::Month(bad_month)));

        let zero_day = CalendarDate {
            year: date.year,
            month: date.month,
            day: 0,
        };
        prop_assert_eq!(
            zero_day.check(),
            Err(DateError::Day(0, date.year, date.month))
        );
    }

    #[test]
    fn outline_folding_and_read_authority_invariants(
        root_count in 1usize..=4,
        children_per_root in 0usize..=4,
        fold_mask in any::<u8>(),
        note_byte in any::<u8>(),
        allow_read in any::<bool>(),
    ) {
        let tree = make_two_level_tree(root_count, children_per_root);
        let full = outline_entries(&tree);
        prop_assert_eq!(full.len(), root_count * (1 + children_per_root));

        let empty_fold = BTreeSet::new();
        prop_assert_eq!(folded_entries(&tree, &empty_fold), full.clone());

        let mut collapsed = BTreeSet::new();
        let mut folded_roots = 0usize;
        for r in 0..root_count {
            if (fold_mask & (1u8 << r)) != 0 {
                collapsed.insert(BlockId(format!("r{r}")));
                folded_roots += 1;
            }
        }
        let folded = folded_entries(&tree, &collapsed);
        prop_assert_eq!(folded.len(), full.len() - folded_roots * children_per_root);

        let note_id = hash_from_byte(note_byte);
        let can_read = move |_: &Hash| allow_read;
        let gated = readable_outline(&note_id, &tree, OutlineMode::Folded(&collapsed), &can_read);
        if allow_read {
            prop_assert_eq!(gated, Some(folded));
        } else {
            prop_assert!(gated.is_none());
        }
    }

    #[test]
    fn journal_view_and_capture_target_respect_read_authority_and_ordering(
        entries in prop::collection::vec((any::<u8>(), valid_date_strategy(), any::<bool>()), 0..=12),
        query_date in valid_date_strategy(),
    ) {
        let mut readable_ids = BTreeSet::new();
        let mut notes = Vec::with_capacity(entries.len());
        for (idx, (byte, date, can_see)) in entries.into_iter().enumerate() {
            let note_id = hash_from_byte(byte.wrapping_add(idx as u8));
            if can_see {
                readable_ids.insert(note_id);
            }
            notes.push(ProjectedNote {
                note: note_id,
                revision: hash_from_byte(byte.wrapping_add(100)),
                tree: BlockTree { blocks: Vec::new() },
                dates: vec![date],
                properties: Vec::new(),
            });
        }

        let can_read = |id: &Hash| readable_ids.contains(id);
        let rows = journal_view(&notes, &can_read);

        for row in &rows {
            prop_assert!(readable_ids.contains(&row.note.note));
        }
        for pair in rows.windows(2) {
            let ord = pair[0]
                .date
                .cmp(&pair[1].date)
                .then_with(|| pair[0].note.note.cmp(&pair[1].note.note));
            prop_assert!(ord.is_le());
        }

        match capture_target(&notes, query_date, &can_read) {
            CaptureTarget::Existing { note } => {
                prop_assert!(readable_ids.contains(&note.note));
                prop_assert!(note.dates.contains(&query_date));
            }
            CaptureTarget::Create { date } => {
                prop_assert_eq!(date, query_date);
                prop_assert!(notes
                    .iter()
                    .all(|n| !readable_ids.contains(&n.note) || !n.dates.contains(&query_date)));
            }
        }
    }

    #[test]
    fn database_view_and_cell_edit_enforce_filters_columns_and_read_authority(
        scores in prop::collection::vec((-50i64..=50i64, any::<bool>()), 0..=12),
        threshold in -40i64..=40i64,
        descending in any::<bool>(),
    ) {
        let mut readable_ids = BTreeSet::new();
        let mut notes = Vec::with_capacity(scores.len());
        for (idx, (score, can_see)) in scores.into_iter().enumerate() {
            let note_id = hash_from_byte(idx as u8);
            if can_see {
                readable_ids.insert(note_id);
            }
            notes.push(ProjectedNote {
                note: note_id,
                revision: hash_from_byte((idx as u8).wrapping_add(128)),
                tree: BlockTree { blocks: Vec::new() },
                dates: Vec::new(),
                properties: vec![NoteProperty {
                    name: "score".to_owned(),
                    value: PropertyValue::Integer(score),
                }],
            });
        }

        let mut filters = BTreeMap::new();
        filters.insert("score".to_owned(), PropertyFilter::GreaterThan(threshold));
        let def = DatabaseDefinition {
            name: "scores".to_owned(),
            filters,
            columns: vec!["score".to_owned(), "missing".to_owned()],
            sort: Some((
                "score".to_owned(),
                if descending {
                    SortDirection::Descending
                } else {
                    SortDirection::Ascending
                },
            )),
        };

        let can_read = |id: &Hash| readable_ids.contains(id);
        let rows = database_view(&def, &notes, &can_read);

        for row in &rows {
            prop_assert!(readable_ids.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), 2);
            prop_assert!(row.cells[1].is_none());
            match row.cells[0] {
                Some(PropertyValue::Integer(n)) => prop_assert!(*n > threshold),
                other => prop_assert!(false, "unexpected cell: {other:?}"),
            }
        }

        for note in &notes {
            let edit = describe_cell_edit(note, "score", PropertyValue::Integer(0), &can_read);
            prop_assert_eq!(edit.is_some(), readable_ids.contains(&note.note));
        }
    }

    #[test]
    fn transclusion_degrades_when_unreadable_or_whole_note(
        target_byte in any::<u8>(),
        source_byte in any::<u8>(),
        allow_read in any::<bool>(),
    ) {
        let target_note = hash_from_byte(target_byte);
        let source_note = hash_from_byte(source_byte);
        let tree = make_two_level_tree(1, 1);
        let block_id = BlockId("r0".to_owned());

        let deny = |_: &Hash| false;
        prop_assert_eq!(
            render_transclusion(
                &target_note,
                None,
                Some(&block_id),
                None,
                Some(&tree),
                &source_note,
                &deny,
            ),
            TransclusionRender::Unresolved
        );

        let predicate = move |_: &Hash| allow_read;
        prop_assert_eq!(
            render_transclusion(
                &target_note,
                None,
                None,
                None,
                Some(&tree),
                &source_note,
                &predicate,
            ),
            TransclusionRender::Unresolved
        );
    }
}
