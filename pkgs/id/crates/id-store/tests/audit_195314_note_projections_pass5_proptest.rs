//! Pass 5 Batch 18 property-based audit tests for `id_store::note_projections`.
//!
//! Covers `CalendarDate::check`, outline/folded/hoisted/readable projections,
//! `journal_view` / `capture_target` permutation invariance and read-authority
//! isolation, `database_view` / `PropertyFilter::matches` / `describe_cell_edit`,
//! and `render_transclusion` fail-closed degradation.
//!
//! Refs #12751, Refs #2048, Refs #5678, Refs #5839, Refs #8218.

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

fn max_day_for_month(year: u16, month: u8) -> u8 {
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

fn make_block(id: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
}

fn build_sample_tree(root_count: usize, children_per_root: usize) -> BlockTree {
    let mut blocks = Vec::with_capacity(root_count);
    for r in 0..root_count {
        let mut children = Vec::with_capacity(children_per_root);
        for c in 0..children_per_root {
            let grandchild = make_block(
                &format!("b-{r}-{c}-0"),
                &format!("grandchild {r}-{c}"),
                Vec::new(),
            );
            children.push(make_block(
                &format!("b-{r}-{c}"),
                &format!("child {r}-{c}"),
                vec![grandchild],
            ));
        }
        blocks.push(make_block(
            &format!("b-{r}"),
            &format!("root {r}"),
            children,
        ));
    }
    BlockTree { blocks }
}

fn valid_date_strategy() -> impl Strategy<Value = CalendarDate> {
    (1970u16..=2100u16, 1u8..=12u8).prop_flat_map(|(year, month)| {
        let max_d = max_day_for_month(year, month);
        (Just(year), Just(month), 1u8..=max_d).prop_map(|(y, m, d)| CalendarDate {
            year: y,
            month: m,
            day: d,
        })
    })
}

proptest! {
    #[test]
    fn calendar_date_check_and_serde_roundtrip(
        year in 0u16..=4000u16,
        month in 0u8..=20u8,
        day in 0u8..=35u8,
    ) {
        let date = CalendarDate { year, month, day };
        let res = date.check();
        if !(1..=12).contains(&month) {
            prop_assert_eq!(res, Err(DateError::Month(month)));
        } else {
            let max_d = max_day_for_month(year, month);
            if day == 0 || day > max_d {
                prop_assert_eq!(res, Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }
        let encoded = serde_json::to_string(&date)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: CalendarDate = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, date);
    }

    #[test]
    fn outline_folded_hoisted_and_readable_invariants(
        root_count in 1usize..=4usize,
        children_per_root in 0usize..=3usize,
        collapse_mask in 0u16..=255u16,
        allow_read in any::<bool>(),
    ) {
        let tree = build_sample_tree(root_count, children_per_root);
        let full = outline_entries(&tree);
        let all_ids = tree.all_ids();
        prop_assert_eq!(full.len(), all_ids.len());
        for (entry, id) in full.iter().zip(all_ids.iter()) {
            prop_assert_eq!(&entry.block.id, id);
        }

        // Folding with empty collapsed set matches full outline identically.
        let empty_collapsed = BTreeSet::new();
        prop_assert_eq!(folded_entries(&tree, &empty_collapsed), full.clone());

        // Folding any subset of blocks never increases visible row count.
        let mut collapsed = BTreeSet::new();
        for (idx, id) in all_ids.iter().enumerate() {
            if idx < 16 && ((collapse_mask >> idx) & 1) == 1 {
                collapsed.insert(id.clone());
            }
        }
        let folded = folded_entries(&tree, &collapsed);
        prop_assert!(folded.len() <= full.len());
        for entry in &folded {
            prop_assert!(full.iter().any(|f| f.block.id == entry.block.id && f.depth == entry.depth));
        }

        // Hoisting on an existing block places it at depth 0; missing block yields None.
        let focus = all_ids[0].clone();
        let hoisted = hoisted_entries(&tree, &focus);
        prop_assert!(hoisted.is_some());
        if let Some(rows) = hoisted {
            prop_assert!(!rows.is_empty());
            prop_assert_eq!(&rows[0].block.id, &focus);
            prop_assert_eq!(rows[0].depth, 0);
        }
        let missing = BlockId("nonexistent-block-id".to_owned());
        prop_assert_eq!(hoisted_entries(&tree, &missing), None);

        // readable_outline denies all modes when can_read returns false.
        let note_id = hash_from_u8(7);
        let pred = |_: &Hash| allow_read;
        let r_full = readable_outline(&note_id, &tree, OutlineMode::Full, &pred);
        let r_folded = readable_outline(&note_id, &tree, OutlineMode::Folded(&collapsed), &pred);
        let r_hoist = readable_outline(&note_id, &tree, OutlineMode::Hoisted(&focus), &pred);
        if allow_read {
            prop_assert_eq!(r_full, Some(full));
            prop_assert_eq!(r_folded, Some(folded));
            prop_assert!(r_hoist.is_some());
        } else {
            prop_assert_eq!(r_full, None);
            prop_assert_eq!(r_folded, None);
            prop_assert_eq!(r_hoist, None);
        }
    }

    #[test]
    fn journal_view_permutation_invariance_and_capture_isolation(
        entries in prop::collection::vec((1u8..=40u8, valid_date_strategy(), any::<bool>()), 0..12),
        query_date in valid_date_strategy(),
    ) {
        let mut seen_notes = BTreeSet::new();
        let mut notes = Vec::new();
        let mut readable_set = BTreeSet::new();

        for (nid, date, readable) in entries {
            if !seen_notes.insert(nid) {
                continue;
            }
            let note_hash = hash_from_u8(nid);
            if readable {
                readable_set.insert(note_hash);
            }
            notes.push(ProjectedNote {
                note: note_hash,
                revision: hash_from_u8(nid.wrapping_add(100)),
                tree: BlockTree::default(),
                dates: vec![date],
                properties: Vec::new(),
            });
        }

        let can_read = |h: &Hash| readable_set.contains(h);
        let forward = journal_view(&notes, &can_read);
        let mut reversed_notes = notes.clone();
        reversed_notes.reverse();
        let backward = journal_view(&reversed_notes, &can_read);

        // Permutation invariance: same ordered (date, note) pairs regardless of input order.
        let fwd_keys: Vec<(CalendarDate, Hash)> = forward.iter().map(|r| (r.date, r.note.note)).collect();
        let bwd_keys: Vec<(CalendarDate, Hash)> = backward.iter().map(|r| (r.date, r.note.note)).collect();
        prop_assert_eq!(&fwd_keys, &bwd_keys);

        // Strictly sorted by (date, note) and every row is readable.
        for pair in fwd_keys.windows(2) {
            prop_assert!(pair[0] <= pair[1]);
        }
        for (_, h) in &fwd_keys {
            prop_assert!(readable_set.contains(h));
        }

        // capture_target never returns an unreadable note.
        match capture_target(&notes, query_date, &can_read) {
            CaptureTarget::Existing { note } => {
                prop_assert!(readable_set.contains(&note.note));
                prop_assert!(note.dates.contains(&query_date));
            }
            CaptureTarget::Create { date } => {
                prop_assert_eq!(date, query_date);
                let any_readable = notes
                    .iter()
                    .any(|n| readable_set.contains(&n.note) && n.dates.contains(&query_date));
                prop_assert!(!any_readable);
            }
        }
    }

    #[test]
    fn database_view_filtering_sorting_and_cell_edit_authority(
        scores in prop::collection::vec((1u8..=50u8, -100i64..=100i64, any::<bool>()), 0..15),
        threshold in -50i64..=50i64,
        descending in any::<bool>(),
    ) {
        let mut seen = BTreeSet::new();
        let mut notes = Vec::new();
        let mut readable_set = BTreeSet::new();

        for (nid, score, readable) in scores {
            if !seen.insert(nid) {
                continue;
            }
            let h = hash_from_u8(nid);
            if readable {
                readable_set.insert(h);
            }
            notes.push(ProjectedNote {
                note: h,
                revision: hash_from_u8(nid.wrapping_add(50)),
                tree: BlockTree::default(),
                dates: Vec::new(),
                properties: vec![
                    NoteProperty {
                        name: "score".to_owned(),
                        value: PropertyValue::Integer(score),
                    },
                    NoteProperty {
                        name: "label".to_owned(),
                        value: PropertyValue::Text(format!("n-{nid}")),
                    },
                ],
            });
        }

        let mut filters = BTreeMap::new();
        filters.insert("score".to_owned(), PropertyFilter::GreaterThan(threshold));
        let direction = if descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        let def = DatabaseDefinition {
            name: "audit-db".to_owned(),
            filters,
            columns: vec!["score".to_owned(), "label".to_owned(), "missing".to_owned()],
            sort: Some(("score".to_owned(), direction)),
        };

        // Definition JSON serde round-trip.
        let def_json = serde_json::to_string(&def)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let def_back: DatabaseDefinition = serde_json::from_str(&def_json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(def_back, def.clone());

        let can_read = |h: &Hash| readable_set.contains(h);
        let rows = database_view(&def, &notes, &can_read);
        let mut extracted_scores = Vec::with_capacity(rows.len());
        for row in &rows {
            prop_assert!(readable_set.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), 3);
            prop_assert_eq!(row.cells[2], None);
            if let Some(PropertyValue::Integer(s)) = row.cells[0] {
                prop_assert!(*s > threshold);
                extracted_scores.push(*s);
            } else {
                return Err(TestCaseError::fail("expected integer score cell"));
            }
        }
        for pair in extracted_scores.windows(2) {
            if descending {
                prop_assert!(pair[0] >= pair[1]);
            } else {
                prop_assert!(pair[0] <= pair[1]);
            }
        }

        // describe_cell_edit enforces read authority.
        for note in &notes {
            let edit = describe_cell_edit(note, "score", PropertyValue::Integer(0), &can_read);
            prop_assert_eq!(edit.is_some(), readable_set.contains(&note.note));
        }
    }

    #[test]
    fn render_transclusion_enforces_read_authority_and_pin_resolution(
        allow_read in any::<bool>(),
        use_pin in any::<bool>(),
        block_present in any::<bool>(),
        text in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let target_note = hash_from_u8(11);
        let source_note = hash_from_u8(22);
        let pinned_rev = hash_from_u8(33);
        let target_id = BlockId("blk-target".to_owned());
        let other_id = BlockId("blk-other".to_owned());

        let tree = BlockTree {
            blocks: vec![make_block(
                if block_present { "blk-target" } else { "blk-other" },
                &text,
                Vec::new(),
            )],
        };

        let can_read = |h: &Hash| allow_read && *h == source_note;

        // Whole-note transclusion (target_block == None) always degrades to Unresolved.
        let whole = render_transclusion(
            &target_note,
            None,
            None,
            None,
            Some(&tree),
            &source_note,
            &can_read,
        );
        prop_assert_eq!(whole, TransclusionRender::Unresolved);

        let rendered = render_transclusion(
            &target_note,
            if use_pin { Some(pinned_rev) } else { None },
            Some(&target_id),
            if use_pin { Some(&tree) } else { None },
            Some(&tree),
            &source_note,
            &can_read,
        );

        if !allow_read || !block_present {
            prop_assert_eq!(rendered, TransclusionRender::Unresolved);
        } else {
            match rendered {
                TransclusionRender::Content { block, pinned } => {
                    prop_assert_eq!(&block.id, &target_id);
                    prop_assert_eq!(&block.text, &text);
                    prop_assert_eq!(pinned, use_pin);
                }
                TransclusionRender::Unresolved => {
                    return Err(TestCaseError::fail("expected resolved transclusion content"));
                }
            }
        }

        // Cross-check unmatched block never leaks content.
        let _ = other_id;
    }
}
