//! Property-based audit tests for `id_store::note_projections` (run 164910).
//!
//! Refs #12751, #5678, #5839, #8218.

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

fn hash_from_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn is_leap_year(year: u16) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn arb_valid_date() -> impl Strategy<Value = CalendarDate> {
    (1970u16..=2100u16, 1u8..=12u8).prop_flat_map(|(year, month)| {
        let max_day = days_in_month(year, month);
        (Just(year), Just(month), 1u8..=max_day).prop_map(|(y, m, d)| CalendarDate {
            year: y,
            month: m,
            day: d,
        })
    })
}

fn arb_property_value() -> impl Strategy<Value = PropertyValue> {
    prop_oneof![
        "[a-z0-9]{0,12}".prop_map(PropertyValue::Text),
        (-1000i64..=1000i64).prop_map(PropertyValue::Integer),
        any::<bool>().prop_map(PropertyValue::Flag),
        arb_valid_date().prop_map(PropertyValue::Date),
    ]
}

fn make_tree(spec: &[(u8, u8)]) -> BlockTree {
    let blocks = spec
        .iter()
        .enumerate()
        .map(|(i, &(child_count, grandchild_count))| {
            let children = (0..child_count)
                .map(|c| {
                    let grandchildren = (0..grandchild_count)
                        .map(|g| Block {
                            id: BlockId(format!("b-{i}-{c}-{g}")),
                            kind: BlockKind::Paragraph,
                            text: format!("g-{i}-{c}-{g}"),
                            children: Vec::new(),
                        })
                        .collect();
                    Block {
                        id: BlockId(format!("b-{i}-{c}")),
                        kind: BlockKind::Paragraph,
                        text: format!("c-{i}-{c}"),
                        children: grandchildren,
                    }
                })
                .collect();
            Block {
                id: BlockId(format!("b-{i}")),
                kind: BlockKind::Heading { level: 1 },
                text: format!("r-{i}"),
                children,
            }
        })
        .collect();
    BlockTree { blocks }
}

proptest! {
    /// `CalendarDate::check` matches the proleptic Gregorian calendar rules
    /// across all `(year, month, day)` combinations.
    #[test]
    fn calendar_date_check_matches_proleptic_gregorian(
        year in 0u16..=4000u16,
        month in 0u8..=15u8,
        day in 0u8..=35u8,
    ) {
        let date = CalendarDate { year, month, day };
        let res = date.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let max_d = days_in_month(year, month);
            if day == 0 || day > max_d {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }
    }

    /// Outline, folding, hoisting, and `readable_outline` obey containment,
    /// depth preservation, and read-authority non-leakage invariants.
    #[test]
    fn outline_fold_hoist_and_authority_invariants(
        spec in prop::collection::vec((0u8..=3u8, 0u8..=2u8), 1..=4),
        collapse_mask in prop::collection::vec(any::<bool>(), 1..=16),
        note_byte in any::<u8>(),
        allow in any::<bool>(),
    ) {
        let tree = make_tree(&spec);
        let full = outline_entries(&tree);
        let empty_collapsed = BTreeSet::new();
        prop_assert_eq!(&folded_entries(&tree, &empty_collapsed), &full);

        let mut collapsed = BTreeSet::new();
        for (idx, entry) in full.iter().enumerate() {
            if collapse_mask[idx % collapse_mask.len()] {
                collapsed.insert(entry.block.id.clone());
            }
        }
        let folded = folded_entries(&tree, &collapsed);
        prop_assert!(folded.len() <= full.len());

        // Folded entries must be an order-preserving subsequence of full entries with identical depth.
        let mut full_iter = full.iter();
        for f_entry in &folded {
            let matched = full_iter.find(|e| e.block.id == f_entry.block.id);
            prop_assert!(matched.is_some());
            prop_assert_eq!(matched.unwrap().depth, f_entry.depth);
        }

        // Hoisting to any existing block starts at depth 0; absent ID returns None.
        let first_id = &full[0].block.id;
        let hoisted = hoisted_entries(&tree, first_id).unwrap();
        prop_assert_eq!(hoisted[0].depth, 0);
        prop_assert_eq!(&hoisted[0].block.id, first_id);
        prop_assert_eq!(hoisted_entries(&tree, &BlockId("missing-id".to_owned())), None);

        // Read authority non-leakage across all three OutlineModes.
        let note_id = hash_from_u8(note_byte);
        let can_read = |n: &Hash| allow && *n == note_id;
        let ro_full = readable_outline(&note_id, &tree, OutlineMode::Full, &can_read);
        let ro_fold = readable_outline(&note_id, &tree, OutlineMode::Folded(&collapsed), &can_read);
        let ro_hoist = readable_outline(&note_id, &tree, OutlineMode::Hoisted(first_id), &can_read);
        if allow {
            prop_assert_eq!(ro_full, Some(full));
            prop_assert_eq!(ro_fold, Some(folded));
            prop_assert_eq!(ro_hoist, Some(hoisted));
        } else {
            prop_assert_eq!(ro_full, None);
            prop_assert_eq!(ro_fold, None);
            prop_assert_eq!(ro_hoist, None);
        }
    }

    /// `journal_view` and `capture_target` omit unreadable notes completely and
    /// preserve deterministic `(date, note_id)` ascending order.
    #[test]
    fn journal_view_and_capture_target_enforce_read_authority(
        items in prop::collection::vec(
            (any::<u8>(), prop::collection::vec(arb_valid_date(), 0..=3), any::<bool>()),
            0..=10,
        ),
        query_date in arb_valid_date(),
    ) {
        // Deduplicate note IDs so each note has a single consistent can_read decision.
        let mut seen = BTreeSet::new();
        let mut allowed_ids = BTreeSet::new();
        let mut notes = Vec::new();
        for (id_byte, dates, allow) in items {
            if !seen.insert(id_byte) {
                continue;
            }
            let h = hash_from_u8(id_byte);
            if allow {
                allowed_ids.insert(h);
            }
            notes.push(ProjectedNote {
                note: h,
                revision: hash_from_u8(id_byte.wrapping_add(1)),
                tree: BlockTree { blocks: Vec::new() },
                dates,
                properties: Vec::new(),
            });
        }
        let can_read = |n: &Hash| allowed_ids.contains(n);

        let rows = journal_view(&notes, &can_read);
        for row in &rows {
            prop_assert!(allowed_ids.contains(&row.note.note));
        }
        for pair in rows.windows(2) {
            let lhs = (pair[0].date, pair[0].note.note);
            let rhs = (pair[1].date, pair[1].note.note);
            prop_assert!(lhs <= rhs);
        }

        let target = capture_target(&notes, query_date, &can_read);
        match target {
            CaptureTarget::Existing { note } => {
                prop_assert!(allowed_ids.contains(&note.note));
                prop_assert!(note.dates.contains(&query_date));
            }
            CaptureTarget::Create { date } => {
                prop_assert_eq!(date, query_date);
                prop_assert!(notes.iter().all(|n| !allowed_ids.contains(&n.note) || !n.dates.contains(&query_date)));
            }
        }
    }

    /// `database_view` enforces `can_read`, conjunctive filters, exact column
    /// projection width, and `Ascending`/`Descending` sort order on projected columns.
    #[test]
    fn database_view_filters_projects_and_sorts_consistently(
        raw_notes in prop::collection::vec(
            (any::<u8>(), any::<bool>(), prop::option::of(arb_property_value()), prop::option::of(-100i64..=100i64)),
            0..=12,
        ),
        threshold in -50i64..=50i64,
        descending in any::<bool>(),
    ) {
        let mut seen = BTreeSet::new();
        let mut allowed_ids = BTreeSet::new();
        let mut notes = Vec::new();
        for (id_byte, allow, maybe_val, maybe_score) in raw_notes {
            if !seen.insert(id_byte) {
                continue;
            }
            let h = hash_from_u8(id_byte);
            if allow {
                allowed_ids.insert(h);
            }
            let mut props = Vec::new();
            if let Some(v) = maybe_val {
                props.push(NoteProperty { name: "tag".to_owned(), value: v });
            }
            if let Some(score) = maybe_score {
                props.push(NoteProperty { name: "score".to_owned(), value: PropertyValue::Integer(score) });
            }
            notes.push(ProjectedNote {
                note: h,
                revision: hash_from_u8(id_byte.wrapping_add(50)),
                tree: BlockTree { blocks: Vec::new() },
                dates: Vec::new(),
                properties: props,
            });
        }

        let mut filters = BTreeMap::new();
        filters.insert("score".to_owned(), PropertyFilter::GreaterThan(threshold));
        let def = DatabaseDefinition {
            name: "audit-db".to_owned(),
            filters,
            columns: vec!["score".to_owned(), "tag".to_owned()],
            sort: Some((
                "score".to_owned(),
                if descending {
                    SortDirection::Descending
                } else {
                    SortDirection::Ascending
                },
            )),
        };

        let can_read = |n: &Hash| allowed_ids.contains(n);
        let rows = database_view(&def, &notes, &can_read);

        for row in &rows {
            prop_assert!(allowed_ids.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), def.columns.len());
            match row.cells[0] {
                Some(PropertyValue::Integer(n)) => prop_assert!(*n > threshold),
                other => prop_assert!(false, "expected Integer > {threshold}, got {other:?}"),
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
    }

    /// `describe_cell_edit` and `render_transclusion` never leak content or
    /// produce edits when `can_read` denies the target/source note.
    #[test]
    fn cell_edit_and_transclusion_respect_read_authority(
        note_byte in any::<u8>(),
        allow in any::<bool>(),
        val in arb_property_value(),
    ) {
        let note_id = hash_from_u8(note_byte);
        let block_id = BlockId("b-0".to_owned());
        let tree = make_tree(&[(0, 0)]);
        let projected = ProjectedNote {
            note: note_id,
            revision: hash_from_u8(note_byte.wrapping_add(7)),
            tree: tree.clone(),
            dates: Vec::new(),
            properties: Vec::new(),
        };
        let can_read = |n: &Hash| allow && *n == note_id;

        let edit = describe_cell_edit(&projected, "col", val.clone(), &can_read);
        let rendered = render_transclusion(
            &note_id,
            None,
            Some(&block_id),
            None,
            Some(&tree),
            &note_id,
            &can_read,
        );
        if allow {
            let e = edit.unwrap();
            prop_assert_eq!(e.note, note_id);
            prop_assert_eq!(e.name, "col");
            prop_assert_eq!(e.value, val);
            prop_assert!(matches!(rendered, TransclusionRender::Content { pinned: false, .. }), "expected TransclusionRender::Content");
        } else {
            prop_assert_eq!(edit, None);
            prop_assert_eq!(rendered, TransclusionRender::Unresolved);
        }
    }
}
