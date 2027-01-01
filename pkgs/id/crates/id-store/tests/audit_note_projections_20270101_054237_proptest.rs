//! Property-based audit test suite for `id_store::note_projections`.
//!
//! Strictly additive integration test verifying:
//! - `CalendarDate::check` leap-year and month/day bounds
//! - `outline_entries`, `folded_entries`, `hoisted_entries`, and `readable_outline`
//! - `journal_view` and `capture_target` ordering and read-authority isolation
//! - `PropertyFilter::matches`, `database_view` filtering/projection/sorting, and
//!   `DatabaseDefinition` serialization round-trips
//! - `describe_cell_edit` read-authority gating
//! - `render_transclusion` read-authority gating and pinned vs. head resolution

use std::collections::{BTreeMap, BTreeSet};

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_projections::{
    CalendarDate, CaptureTarget, DatabaseDefinition, DateError, NoteProperty, OutlineMode,
    ProjectedNote, PropertyEdit, PropertyFilter, PropertyValue, SortDirection, TransclusionRender,
    capture_target, database_view, describe_cell_edit, folded_entries, hoisted_entries,
    journal_view, outline_entries, readable_outline, render_transclusion,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn make_block_id(label: &str) -> BlockId {
    BlockId(label.to_owned())
}

fn make_para(label: &str, text: &str) -> Block {
    Block {
        id: make_block_id(label),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children: Vec::new(),
    }
}

fn expected_days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

fn build_two_level_tree(child_counts: &[u8]) -> BlockTree {
    let mut blocks = Vec::with_capacity(child_counts.len());
    for (root_idx, &count) in child_counts.iter().enumerate() {
        let mut children = Vec::with_capacity(usize::from(count));
        for child_idx in 0..usize::from(count) {
            let cid = format!("r{root_idx}_c{child_idx}");
            let body = format!("body_{root_idx}_{child_idx}");
            children.push(make_para(&cid, &body));
        }
        blocks.push(Block {
            id: make_block_id(&format!("r{root_idx}")),
            kind: BlockKind::Heading { level: 1 },
            text: format!("heading_{root_idx}"),
            children,
        });
    }
    BlockTree { blocks }
}

proptest! {
    #[test]
    fn prop_calendar_date_check_leap_year_and_bounds(
        year in any::<u16>(),
        month in 0u8..=20u8,
        day in 0u8..=35u8,
    ) {
        let date = CalendarDate { year, month, day };
        let res = date.check();

        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let max_day = expected_days_in_month(year, month);
            if day == 0 || day > max_day {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(res, Ok(()));
                let encoded = postcard::to_allocvec(&date);
                prop_assert!(encoded.is_ok());
                if let Ok(bytes) = encoded {
                    let decoded: Result<CalendarDate, _> = postcard::from_bytes(&bytes);
                    prop_assert_eq!(decoded.ok(), Some(date));
                }
            }
        }
    }

    #[test]
    fn prop_outline_fold_and_hoist_invariants(
        child_counts in prop::collection::vec(0u8..=4u8, 0..=5),
        collapse_mask in any::<u8>(),
    ) {
        let tree = build_two_level_tree(&child_counts);
        let full = outline_entries(&tree);

        let expected_total: usize = child_counts
            .iter()
            .map(|&c| 1usize.saturating_add(usize::from(c)))
            .sum();
        prop_assert_eq!(full.len(), expected_total);

        let empty_collapsed = BTreeSet::new();
        let unfolded = folded_entries(&tree, &empty_collapsed);
        prop_assert_eq!(unfolded, full);

        let mut collapsed = BTreeSet::new();
        let mut expected_folded_len: usize = 0;
        for (idx, &count) in child_counts.iter().enumerate() {
            let bit = 1u8.checked_shl(u32::try_from(idx).unwrap_or(7)).unwrap_or(0);
            if (collapse_mask & bit) != 0 {
                collapsed.insert(make_block_id(&format!("r{idx}")));
                expected_folded_len = expected_folded_len.saturating_add(1);
            } else {
                expected_folded_len = expected_folded_len
                    .saturating_add(1)
                    .saturating_add(usize::from(count));
            }
        }

        let folded = folded_entries(&tree, &collapsed);
        prop_assert_eq!(folded.len(), expected_folded_len);

        for entry in &folded {
            if entry.depth == 1 {
                let prefix = entry.block.id.0.split('_').next().unwrap_or("");
                prop_assert!(!collapsed.contains(&make_block_id(prefix)));
            }
        }

        for (idx, &count) in child_counts.iter().enumerate() {
            let root_id = make_block_id(&format!("r{idx}"));
            let hoisted = hoisted_entries(&tree, &root_id);
            prop_assert!(hoisted.is_some());
            if let Some(entries) = hoisted {
                prop_assert_eq!(entries.len(), 1usize.saturating_add(usize::from(count)));
                if let Some(first) = entries.first() {
                    prop_assert_eq!(&first.block.id, &root_id);
                    prop_assert_eq!(first.depth, 0);
                }
            }
        }

        prop_assert!(hoisted_entries(&tree, &make_block_id("nonexistent_block")).is_none());
    }

    #[test]
    fn prop_readable_outline_authority_and_mode_equivalence(
        note_byte in any::<u8>(),
        allowed in any::<bool>(),
        child_counts in prop::collection::vec(0u8..=3u8, 1..=4),
        mode_selector in 0u8..=2u8,
    ) {
        let tree = build_two_level_tree(&child_counts);
        let note_id = make_hash(note_byte);
        let collapsed: BTreeSet<BlockId> = [make_block_id("r0")].into_iter().collect();
        let focus = make_block_id("r0");

        let mode = match mode_selector {
            0 => OutlineMode::Full,
            1 => OutlineMode::Folded(&collapsed),
            _ => OutlineMode::Hoisted(&focus),
        };

        let pred = move |_: &Hash| allowed;
        let out = readable_outline(&note_id, &tree, mode, &pred);

        if !allowed {
            prop_assert!(out.is_none());
        } else {
            let expected = match mode_selector {
                0 => Some(outline_entries(&tree)),
                1 => Some(folded_entries(&tree, &collapsed)),
                _ => hoisted_entries(&tree, &focus),
            };
            prop_assert_eq!(out, expected);
        }
    }

    #[test]
    fn prop_journal_view_ordering_and_read_authority(
        specs in prop::collection::vec(
            (any::<u8>(), 2020u16..=2030u16, 1u8..=12u8, 1u8..=28u8, any::<bool>()),
            0..=10,
        ),
    ) {
        let mut readable_set = BTreeSet::new();
        let mut notes = Vec::with_capacity(specs.len());

        for (idx, &(note_byte, year, month, day, is_readable)) in specs.iter().enumerate() {
            let unique_byte = note_byte.wrapping_add(u8::try_from(idx).unwrap_or(0));
            let note_hash = make_hash(unique_byte);
            if is_readable {
                readable_set.insert(note_hash);
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: make_hash(unique_byte.wrapping_add(128)),
                tree: BlockTree::default(),
                dates: vec![CalendarDate { year, month, day }],
                properties: Vec::new(),
            });
        }

        let pred = |h: &Hash| readable_set.contains(h);
        let rows = journal_view(&notes, &pred);

        let expected_count = notes
            .iter()
            .filter(|n| readable_set.contains(&n.note))
            .map(|n| n.dates.len())
            .sum::<usize>();
        prop_assert_eq!(rows.len(), expected_count);

        for row in &rows {
            prop_assert!(readable_set.contains(&row.note.note));
        }
        for pair in rows.windows(2) {
            if let [a, b] = pair {
                let cmp = a
                    .date
                    .cmp(&b.date)
                    .then_with(|| a.note.note.cmp(&b.note.note));
                prop_assert!(cmp.is_le());
            }
        }
    }

    #[test]
    fn prop_capture_target_read_authority_and_fallback(
        specs in prop::collection::vec((any::<u8>(), 1u8..=5u8, any::<bool>()), 0..=8),
        target_day in 1u8..=6u8,
    ) {
        let mut readable_set = BTreeSet::new();
        let mut notes = Vec::with_capacity(specs.len());
        for (idx, &(byte, day, is_readable)) in specs.iter().enumerate() {
            let note_hash = make_hash(byte.wrapping_add(u8::try_from(idx).unwrap_or(0)));
            if is_readable {
                readable_set.insert(note_hash);
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: make_hash(byte.wrapping_add(64)),
                tree: BlockTree::default(),
                dates: vec![CalendarDate {
                    year: 2026,
                    month: 11,
                    day,
                }],
                properties: Vec::new(),
            });
        }

        let target = CalendarDate {
            year: 2026,
            month: 11,
            day: target_day,
        };
        let pred = |h: &Hash| readable_set.contains(h);
        let result = capture_target(&notes, target, &pred);

        let any_readable_match = notes
            .iter()
            .any(|n| readable_set.contains(&n.note) && n.dates.contains(&target));

        match result {
            CaptureTarget::Existing { note } => {
                prop_assert!(any_readable_match);
                prop_assert!(readable_set.contains(&note.note));
                prop_assert!(note.dates.contains(&target));
            }
            CaptureTarget::Create { date } => {
                prop_assert!(!any_readable_match);
                prop_assert_eq!(date, target);
            }
        }
    }

    #[test]
    fn prop_database_view_filter_sort_and_serde_roundtrip(
        specs in prop::collection::vec(
            (any::<u8>(), prop::option::of(-50i64..=50i64), any::<bool>(), any::<bool>()),
            0..=10,
        ),
        threshold in -20i64..=20i64,
        descending in any::<bool>(),
    ) {
        let mut readable_set = BTreeSet::new();
        let mut notes = Vec::with_capacity(specs.len());
        for (idx, &(byte, prio_opt, active, is_readable)) in specs.iter().enumerate() {
            let note_hash = make_hash(byte.wrapping_add(u8::try_from(idx).unwrap_or(0)));
            if is_readable {
                readable_set.insert(note_hash);
            }
            let mut properties = vec![NoteProperty {
                name: "active".to_owned(),
                value: PropertyValue::Flag(active),
            }];
            if let Some(prio) = prio_opt {
                properties.push(NoteProperty {
                    name: "prio".to_owned(),
                    value: PropertyValue::Integer(prio),
                });
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: make_hash(byte.wrapping_add(99)),
                tree: BlockTree::default(),
                dates: Vec::new(),
                properties,
            });
        }

        let dir = if descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        let mut filters = BTreeMap::new();
        filters.insert(
            "active".to_owned(),
            PropertyFilter::Equals(PropertyValue::Flag(true)),
        );
        filters.insert("prio".to_owned(), PropertyFilter::GreaterThan(threshold));

        let def = DatabaseDefinition {
            name: "audit_view".to_owned(),
            filters,
            columns: vec!["prio".to_owned(), "missing".to_owned()],
            sort: Some(("prio".to_owned(), dir.clone())),
        };

        let bytes = postcard::to_allocvec(&def);
        prop_assert!(bytes.is_ok());
        if let Ok(raw) = bytes {
            let back: Result<DatabaseDefinition, _> = postcard::from_bytes(&raw);
            prop_assert_eq!(back.ok(), Some(def.clone()));
        }

        let pred = |h: &Hash| readable_set.contains(h);
        let rows = database_view(&def, &notes, &pred);

        for row in &rows {
            prop_assert!(readable_set.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), 2);
            prop_assert_eq!(row.cells.get(1).copied().flatten(), None);
            if let Some(Some(PropertyValue::Integer(p))) = row.cells.first() {
                prop_assert!(*p > threshold);
            } else {
                prop_assert!(false, "expected integer prio cell");
            }
        }

        for pair in rows.windows(2) {
            if let [a, b] = pair
                && let (
                    Some(Some(PropertyValue::Integer(pa))),
                    Some(Some(PropertyValue::Integer(pb))),
                ) = (a.cells.first(), b.cells.first())
            {
                match dir {
                    SortDirection::Ascending => prop_assert!(pa <= pb),
                    SortDirection::Descending => prop_assert!(pa >= pb),
                }
            }
        }
    }

    #[test]
    fn prop_describe_cell_edit_authority_gate(
        note_byte in any::<u8>(),
        col_name in "[a-z_]{1,12}",
        int_val in any::<i64>(),
        allowed in any::<bool>(),
    ) {
        let note = ProjectedNote {
            note: make_hash(note_byte),
            revision: make_hash(note_byte.wrapping_add(1)),
            tree: BlockTree::default(),
            dates: Vec::new(),
            properties: Vec::new(),
        };
        let pred = move |_: &Hash| allowed;
        let edit = describe_cell_edit(&note, &col_name, PropertyValue::Integer(int_val), &pred);
        if allowed {
            prop_assert_eq!(
                edit,
                Some(PropertyEdit {
                    note: note.note,
                    name: col_name,
                    value: PropertyValue::Integer(int_val),
                })
            );
        } else {
            prop_assert!(edit.is_none());
        }
    }

    #[test]
    fn prop_render_transclusion_authority_and_pinning(
        note_byte in any::<u8>(),
        allowed in any::<bool>(),
        use_pin in any::<bool>(),
        has_block_id in any::<bool>(),
        in_pinned in any::<bool>(),
        in_head in any::<bool>(),
    ) {
        let note_hash = make_hash(note_byte);
        let pinned_rev = if use_pin {
            Some(make_hash(note_byte.wrapping_add(1)))
        } else {
            None
        };
        let target_id = make_block_id("blk");
        let target_opt = if has_block_id { Some(&target_id) } else { None };

        let pinned_tree = BlockTree {
            blocks: if in_pinned {
                vec![make_para("blk", "pinned_text")]
            } else {
                vec![make_para("other_p", "p")]
            },
        };
        let head_tree = BlockTree {
            blocks: if in_head {
                vec![make_para("blk", "head_text")]
            } else {
                vec![make_para("other_h", "h")]
            },
        };

        let pred = move |_: &Hash| allowed;
        let rendered = render_transclusion(
            &note_hash,
            pinned_rev,
            target_opt,
            Some(&pinned_tree),
            Some(&head_tree),
            &note_hash,
            &pred,
        );

        if !allowed || !has_block_id {
            prop_assert_eq!(rendered, TransclusionRender::Unresolved);
        } else if use_pin {
            if in_pinned {
                match rendered {
                    TransclusionRender::Content { block, pinned } => {
                        prop_assert!(pinned);
                        prop_assert_eq!(block.text.as_str(), "pinned_text");
                    }
                    TransclusionRender::Unresolved => {
                        prop_assert!(false, "expected pinned content");
                    }
                }
            } else {
                prop_assert_eq!(rendered, TransclusionRender::Unresolved);
            }
        } else if in_head {
            match rendered {
                TransclusionRender::Content { block, pinned } => {
                    prop_assert!(!pinned);
                    prop_assert_eq!(block.text.as_str(), "head_text");
                }
                TransclusionRender::Unresolved => {
                    prop_assert!(false, "expected head content");
                }
            }
        } else {
            prop_assert_eq!(rendered, TransclusionRender::Unresolved);
        }
    }
}
