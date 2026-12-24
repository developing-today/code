//! Property-based tests for `id_store::note_projections`.
//!
//! Validates calendar date boundaries, outline/fold/hoist tree
//! invariants and read-authority fail-closed isolation, journal/capture
//! permutation and omission invariants, database view filtering/sorting/cell
//! projection, and transclusion read-authority degradation.
//!
//! Refs #8218, #5839, #5678, #12751, #9114, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn hash_of(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn expected_days_in_month(year: u16, month: u8) -> Option<u8> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn arb_valid_date() -> impl Strategy<Value = CalendarDate> {
    (1900u16..=2400u16, 1u8..=12u8).prop_flat_map(|(year, month)| {
        let max_day = expected_days_in_month(year, month).unwrap();
        (Just(year), Just(month), 1u8..=max_day).prop_map(|(y, m, d)| CalendarDate {
            year: y,
            month: m,
            day: d,
        })
    })
}

fn arb_tree(prefix: String, max_depth: u32) -> impl Strategy<Value = BlockTree> {
    let leaf_prefix = prefix.clone();
    let leaf = (0u8..4u8, "[a-z]{0,8}").prop_map(move |(idx, text)| Block {
        id: BlockId(format!("{leaf_prefix}-{idx}")),
        kind: BlockKind::Paragraph,
        text,
        children: Vec::new(),
    });
    if max_depth == 0 {
        return prop::collection::vec(leaf, 0..=3)
            .prop_map(|blocks| BlockTree { blocks })
            .boxed();
    }
    prop::collection::vec(
        (
            0u8..3u8,
            "[a-z]{0,6}",
            prop::collection::vec((0u8..3u8, "[a-z]{0,6}"), 0..=2),
        ),
        0..=3,
    )
    .prop_map(move |items| {
        let mut blocks = Vec::new();
        for (i, (tag, text, kids)) in items.into_iter().enumerate() {
            let pid = format!("{prefix}-p{i}-{tag}");
            let children = kids
                .into_iter()
                .enumerate()
                .map(|(j, (ktag, ktext))| Block {
                    id: BlockId(format!("{pid}-c{j}-{ktag}")),
                    kind: BlockKind::Paragraph,
                    text: ktext,
                    children: Vec::new(),
                })
                .collect();
            blocks.push(Block {
                id: BlockId(pid),
                kind: BlockKind::Heading { level: 1 },
                text,
                children,
            });
        }
        BlockTree { blocks }
    })
    .boxed()
}

fn arb_prop_value() -> impl Strategy<Value = PropertyValue> {
    prop_oneof![
        "[a-z]{0,8}".prop_map(PropertyValue::Text),
        (-100i64..=100i64).prop_map(PropertyValue::Integer),
        any::<bool>().prop_map(PropertyValue::Flag),
        arb_valid_date().prop_map(PropertyValue::Date),
    ]
}

fn arb_note(id_byte: u8) -> impl Strategy<Value = ProjectedNote> {
    (
        arb_tree(format!("n{id_byte}"), 1),
        prop::collection::vec(arb_valid_date(), 0..=3),
        prop::collection::vec(
            (
                prop_oneof![Just("status"), Just("prio"), Just("flag"), Just("due")],
                arb_prop_value(),
            ),
            0..=4,
        ),
    )
        .prop_map(move |(tree, dates, raw_props)| {
            let mut seen = BTreeSet::new();
            let mut properties = Vec::new();
            for (name, value) in raw_props {
                if seen.insert(name) {
                    properties.push(NoteProperty {
                        name: name.to_owned(),
                        value,
                    });
                }
            }
            ProjectedNote {
                note: hash_of(id_byte),
                revision: hash_of(id_byte.wrapping_add(100)),
                tree,
                dates,
                properties,
            }
        })
}

proptest! {
    #[test]
    fn calendar_date_check_matches_gregorian_rules(
        year in 0u16..=4000u16,
        month in 0u8..=15u8,
        day in 0u8..=35u8,
    ) {
        let d = CalendarDate { year, month, day };
        match expected_days_in_month(year, month) {
            None => prop_assert_eq!(d.check(), Err(DateError::Month(month))),
            Some(max_day) => {
                if day == 0 || day > max_day {
                    prop_assert_eq!(d.check(), Err(DateError::Day(day, year, month)));
                } else {
                    prop_assert_eq!(d.check(), Ok(()));
                }
            }
        }
    }

    #[test]
    fn outline_fold_hoist_and_read_authority_invariants(
        tree in arb_tree("root".to_owned(), 1),
        allow_read in any::<bool>(),
        fold_first in any::<bool>(),
    ) {
        let note = ProjectedNote {
            note: hash_of(7),
            revision: hash_of(107),
            tree: tree.clone(),
            dates: Vec::new(),
            properties: Vec::new(),
        };
        let full = outline_entries(&tree);
        // Every top-level block has depth 0; children have depth >= 1.
        for e in &full {
            if tree.blocks.iter().any(|b| b.id == e.block.id) {
                prop_assert_eq!(e.depth, 0);
            } else {
                prop_assert!(e.depth >= 1);
            }
        }

        let mut collapsed = BTreeSet::new();
        if fold_first && let Some(first) = tree.blocks.first() {
            collapsed.insert(first.id.clone());
        }
        let folded = folded_entries(&tree, &collapsed);
        prop_assert!(folded.len() <= full.len());
        if fold_first && let Some(first) = tree.blocks.first() {
            prop_assert_eq!(folded.len(), full.len() - first.children.len());
        }

        let can_read = |_: &Hash| allow_read;
        let rendered = readable_outline(&note.note, &note.tree, OutlineMode::Full, &can_read);
        if !allow_read {
            prop_assert!(rendered.is_none());
        } else {
            prop_assert_eq!(rendered.unwrap().len(), full.len());
        }

        // Hoisting to an absent block always returns None.
        let missing = BlockId("definitely-absent-id".to_owned());
        prop_assert!(hoisted_entries(&tree, &missing).is_none());

        // Hoisting to an existing top-level block starts at depth 0 with exact subtree size.
        if let Some(first) = tree.blocks.first() {
            let hoisted = hoisted_entries(&tree, &first.id).unwrap();
            prop_assert_eq!(hoisted[0].depth, 0);
            prop_assert_eq!(&hoisted[0].block.id, &first.id);
            prop_assert_eq!(hoisted.len(), 1 + first.children.len());
        }
    }

    #[test]
    fn journal_view_and_capture_target_respect_read_authority_and_date_order(
        n1 in arb_note(1),
        n2 in arb_note(2),
        n3 in arb_note(3),
        readable_mask in 0u8..8u8,
        today in arb_valid_date(),
    ) {
        let notes = vec![n1, n2, n3];
        let can_read = |h: &Hash| {
            let b = h.as_bytes()[0];
            if (1..=3).contains(&b) {
                (readable_mask & (1u8 << (b - 1))) != 0
            } else {
                false
            }
        };

        let view = journal_view(&notes, &can_read);
        // Every emitted row must be readable and sorted by date,
        // oldest first (production journal_view contract).
        for row in &view {
            prop_assert!(can_read(&row.note.note));
        }
        for pair in view.windows(2) {
            prop_assert!(pair[0].date <= pair[1].date);
        }

        let cap = capture_target(&notes, today, &can_read);
        let any_readable_today = notes
            .iter()
            .any(|n| can_read(&n.note) && n.dates.contains(&today));
        match cap {
            CaptureTarget::Existing { note: n } => {
                prop_assert!(any_readable_today);
                prop_assert!(can_read(&n.note));
                prop_assert!(n.dates.contains(&today));
            }
            CaptureTarget::Create { date } => {
                prop_assert!(!any_readable_today);
                prop_assert_eq!(date, today);
            }
        }
    }

    #[test]
    fn database_view_filters_sorts_projects_and_guards_cell_edits(
        n1 in arb_note(10),
        n2 in arb_note(11),
        n3 in arb_note(12),
        readable_mask in 0u8..8u8,
        descending in any::<bool>(),
        sort_absent_col in any::<bool>(),
    ) {
        let notes = vec![n1, n2, n3];
        let can_read = |h: &Hash| {
            let b = h.as_bytes()[0];
            if (10..=12).contains(&b) {
                (readable_mask & (1u8 << (b - 10))) != 0
            } else {
                false
            }
        };

        let columns = vec!["status".to_owned(), "prio".to_owned(), "due".to_owned()];
        let sort_col = if sort_absent_col {
            "not_in_columns".to_owned()
        } else {
            "prio".to_owned()
        };
        let dir = if descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        let def = DatabaseDefinition {
            name: "test-db".to_owned(),
            filters: BTreeMap::from([("status".to_owned(), PropertyFilter::Present)]),
            columns: columns.clone(),
            sort: Some((sort_col, dir)),
        };

        let rows = database_view(&def, &notes, &can_read);
        for row in &rows {
            prop_assert!(can_read(&row.note.note));
            prop_assert_eq!(row.cells.len(), columns.len());
            prop_assert!(row.note.properties.iter().any(|p| p.name == "status"));
        }

        // describe_cell_edit must fail closed whenever can_read is false.
        for n in &notes {
            let edit = describe_cell_edit(
                n,
                "status",
                PropertyValue::Text("done".to_owned()),
                &can_read,
            );
            prop_assert_eq!(edit.is_some(), can_read(&n.note));
        }
    }

    #[test]
    fn transclusion_always_degrades_when_source_unreadable(
        tree in arb_tree("src".to_owned(), 1),
        allow_source in any::<bool>(),
    ) {
        let target_note = hash_of(42);
        let source_note = hash_of(43);
        let target_block = tree.blocks.first().map(|b| b.id.clone());
        let can_read = |h: &Hash| allow_source && *h == source_note;

        let out = render_transclusion(
            &target_note,
            None,
            target_block.as_ref(),
            None,
            Some(&tree),
            &source_note,
            &can_read,
        );
        if !allow_source || target_block.is_none() {
            prop_assert_eq!(out, TransclusionRender::Unresolved);
        } else {
            match out {
                TransclusionRender::Content { block, pinned } => {
                    prop_assert!(!pinned);
                    prop_assert_eq!(Some(&block.id), target_block.as_ref());
                }
                TransclusionRender::Unresolved => {
                    prop_assert!(false, "expected Content when source is readable and block exists");
                }
            }
        }
    }
}
