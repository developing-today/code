//! Property-based tests for `id_store::note_projections` (outline, journal, database views, transclusion).
//!
//! Run `205002` (`Gemini` generic runtime, `2026-12-26T20:50:02Z` / `2026-12-26T14:50:02-06:00`).
//! Audits `pkgs/id/crates/id-store/src/note_projections.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_projections::{
    CalendarDate, CaptureTarget, DatabaseDefinition, DateError, NoteProperty, OutlineMode,
    ProjectedNote, PropertyFilter, PropertyValue, SortDirection, TransclusionRender,
    capture_target, database_view, describe_cell_edit, folded_entries, hoisted_entries,
    journal_view, outline_entries, readable_outline, render_transclusion,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_byte(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn valid_date_strategy() -> impl Strategy<Value = CalendarDate> {
    (1970u16..=2100u16, 1u8..=12u8, 1u8..=28u8).prop_map(|(year, month, day)| CalendarDate {
        year,
        month,
        day,
    })
}

fn make_block(id: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
}

fn sample_tree(child_count: usize) -> BlockTree {
    let children = (0..child_count)
        .map(|i| make_block(&format!("child-{i}"), &format!("body-{i}"), Vec::new()))
        .collect();
    BlockTree {
        blocks: vec![
            make_block("root-a", "A", children),
            make_block("root-b", "B", Vec::new()),
        ],
    }
}

proptest! {
    #[test]
    fn calendar_date_check_matches_gregorian_rules(
        year in any::<u16>(),
        month in any::<u8>(),
        day in any::<u8>(),
    ) {
        let d = CalendarDate { year, month, day };
        let res = d.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let max_day = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 if is_leap => 29,
                2 => 28,
                _ => unreachable!(),
            };
            if day == 0 || day > max_day {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }
    }

    #[test]
    fn outline_fold_hoist_and_read_authority_invariants(
        child_count in 0usize..=6usize,
        note_byte in any::<u8>(),
        allowed in any::<bool>(),
    ) {
        let tree = sample_tree(child_count);
        let full = outline_entries(&tree);
        prop_assert_eq!(full.len(), 2 + child_count);
        prop_assert_eq!(full[0].depth, 0);
        for entry in &full[1..=child_count] {
            prop_assert_eq!(entry.depth, 1);
        }

        // Empty collapse set equals full outline.
        let empty = BTreeSet::new();
        prop_assert_eq!(folded_entries(&tree, &empty), full.clone());

        // Collapsing root-a hides all its children while keeping root-a and root-b visible.
        let mut collapsed = BTreeSet::new();
        collapsed.insert(BlockId("root-a".to_owned()));
        let folded = folded_entries(&tree, &collapsed);
        prop_assert_eq!(folded.len(), 2);
        prop_assert_eq!(folded[0].block.id.0.as_str(), "root-a");
        prop_assert_eq!(folded[1].block.id.0.as_str(), "root-b");

        // Hoisting to root-a includes root-a (depth 0) and its children (depth 1), excluding root-b.
        let hoisted = hoisted_entries(&tree, &BlockId("root-a".to_owned()))
            .expect("root-a exists");
        prop_assert_eq!(hoisted.len(), 1 + child_count);
        prop_assert_eq!(hoisted[0].depth, 0);
        prop_assert!(hoisted_entries(&tree, &BlockId("missing".to_owned())).is_none());

        // Read authority gate: denied reader always gets None regardless of mode.
        let note_id = hash_from_byte(note_byte);
        let can_read = |_: &Hash| allowed;
        let res = readable_outline(&note_id, &tree, OutlineMode::Full, &can_read);
        if allowed {
            prop_assert_eq!(res, Some(full));
        } else {
            prop_assert!(res.is_none());
        }
    }

    #[test]
    fn journal_view_and_capture_target_respect_read_authority_and_date_order(
        entries in prop::collection::vec(
            (any::<u8>(), prop::collection::vec(valid_date_strategy(), 0..=3), any::<bool>()),
            0..=10,
        ),
        probe_date in valid_date_strategy(),
    ) {
        let mut readable_set = BTreeSet::new();
        let mut notes = Vec::new();
        for (idx, (b, dates, readable)) in entries.into_iter().enumerate() {
            let note_hash = hash_from_byte(b.wrapping_add(idx as u8));
            if readable {
                readable_set.insert(note_hash);
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: hash_from_byte(idx as u8),
                tree: BlockTree::default(),
                dates,
                properties: Vec::new(),
            });
        }

        let can_read = |h: &Hash| readable_set.contains(h);
        let rows = journal_view(&notes, &can_read);

        // Every returned row must be readable and sorted by (date, note_id).
        for row in &rows {
            prop_assert!(readable_set.contains(&row.note.note));
        }
        for pair in rows.windows(2) {
            let ord = pair[0]
                .date
                .cmp(&pair[1].date)
                .then_with(|| pair[0].note.note.cmp(&pair[1].note.note));
            prop_assert!(ord.is_le());
        }

        let any_readable_has_probe = notes
            .iter()
            .any(|n| readable_set.contains(&n.note) && n.dates.contains(&probe_date));
        match capture_target(&notes, probe_date, &can_read) {
            CaptureTarget::Existing { note } => {
                prop_assert!(any_readable_has_probe);
                prop_assert!(readable_set.contains(&note.note));
                prop_assert!(note.dates.contains(&probe_date));
            }
            CaptureTarget::Create { date } => {
                prop_assert!(!any_readable_has_probe);
                prop_assert_eq!(date, probe_date);
            }
        }
    }

    #[test]
    fn database_view_filters_sorts_and_gates_reads_and_edits(
        items in prop::collection::vec((any::<u8>(), -50i64..=50i64, any::<bool>()), 0..=10),
        threshold in -25i64..=25i64,
        descending in any::<bool>(),
    ) {
        let mut readable_set = BTreeSet::new();
        let mut notes = Vec::new();
        for (idx, (b, score, readable)) in items.into_iter().enumerate() {
            let note_hash = hash_from_byte(b.wrapping_add(idx as u8));
            if readable {
                readable_set.insert(note_hash);
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: hash_from_byte(idx as u8),
                tree: BlockTree::default(),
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

        let can_read = |h: &Hash| readable_set.contains(h);
        let rows = database_view(&def, &notes, &can_read);

        for row in &rows {
            prop_assert!(readable_set.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), 2);
            prop_assert!(row.cells[1].is_none());
            match row.cells[0] {
                Some(PropertyValue::Integer(n)) => prop_assert!(*n > threshold),
                other => prop_assert!(false, "expected Integer cell, got {:?}", other),
            }
        }

        for pair in rows.windows(2) {
            if let (Some(PropertyValue::Integer(a)), Some(PropertyValue::Integer(b))) =
                (pair[0].cells[0], pair[1].cells[0])
            {
                if descending {
                    prop_assert!(a >= b);
                } else {
                    prop_assert!(a <= b);
                }
            }
        }

        for note in &notes {
            let edit = describe_cell_edit(note, "score", PropertyValue::Integer(99), &can_read);
            prop_assert_eq!(edit.is_some(), readable_set.contains(&note.note));
        }
    }

    #[test]
    fn transclusion_denies_unreadable_source_or_missing_target_block(
        source_byte in any::<u8>(),
        target_byte in any::<u8>(),
    ) {
        let tree = sample_tree(1);
        let source = hash_from_byte(source_byte);
        let target = hash_from_byte(target_byte);
        let block_id = BlockId("root-a".to_owned());

        let deny = |_: &Hash| false;
        prop_assert_eq!(
            render_transclusion(&target, None, Some(&block_id), None, Some(&tree), &source, &deny),
            TransclusionRender::Unresolved
        );

        let allow = |_: &Hash| true;
        prop_assert_eq!(
            render_transclusion(&target, None, None, None, Some(&tree), &source, &allow),
            TransclusionRender::Unresolved
        );
    }
}
