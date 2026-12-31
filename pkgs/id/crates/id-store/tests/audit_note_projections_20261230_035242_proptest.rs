//! Property-based audit tests for `id_store::note_projections`.
//!
//! Covers:
//! - `CalendarDate::check` proleptic Gregorian month/day/leap-year validation
//! - `outline_entries`, `folded_entries`, `hoisted_entries`, and `readable_outline`
//! - `journal_view` and `capture_target` ordering and read-authority isolation
//! - `PropertyFilter::matches`, `database_view`, `describe_cell_edit`, and
//!   `DatabaseDefinition` JSON round-trip
//! - `render_transclusion` read-authority gating and pinned/head resolution
//!
//! Refs #8218, #5839, #5678, #4405.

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

fn hash_from_byte(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn block_id(raw: &str) -> BlockId {
    BlockId(raw.to_owned())
}

fn make_paragraph(id_str: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: block_id(id_str),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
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

fn arb_valid_date() -> impl Strategy<Value = CalendarDate> {
    (1u16..=9999u16, 1u8..=12u8).prop_flat_map(|(year, month)| {
        let max_d = max_day_for_month(year, month);
        (Just(year), Just(month), 1u8..=max_d).prop_map(|(y, m, d)| CalendarDate {
            year: y,
            month: m,
            day: d,
        })
    })
}

fn arb_property_value() -> impl Strategy<Value = PropertyValue> {
    prop_oneof![
        "[a-zA-Z0-9 _-]{0,16}".prop_map(PropertyValue::Text),
        any::<i64>().prop_map(PropertyValue::Integer),
        any::<bool>().prop_map(PropertyValue::Flag),
        arb_valid_date().prop_map(PropertyValue::Date),
    ]
}

fn arb_property_filter() -> impl Strategy<Value = PropertyFilter> {
    prop_oneof![
        arb_property_value().prop_map(PropertyFilter::Equals),
        "[a-zA-Z0-9_-]{0,8}".prop_map(PropertyFilter::Contains),
        any::<i64>().prop_map(PropertyFilter::GreaterThan),
        Just(PropertyFilter::Present),
    ]
}

fn arb_sort_direction() -> impl Strategy<Value = SortDirection> {
    prop_oneof![
        Just(SortDirection::Ascending),
        Just(SortDirection::Descending),
    ]
}

fn build_two_level_tree(spec: &[(u8, Vec<u8>)]) -> BlockTree {
    let mut blocks = Vec::with_capacity(spec.len());
    for (root_idx, (root_tag, child_tags)) in spec.iter().enumerate() {
        let mut children = Vec::with_capacity(child_tags.len());
        for (child_idx, child_tag) in child_tags.iter().enumerate() {
            let cid = format!("r{root_idx}_c{child_idx}_{child_tag}");
            children.push(make_paragraph(
                &cid,
                &format!("child-{child_tag}"),
                Vec::new(),
            ));
        }
        let rid = format!("r{root_idx}_{root_tag}");
        blocks.push(Block {
            id: block_id(&rid),
            kind: BlockKind::Heading { level: 1 },
            text: format!("root-{root_tag}"),
            children,
        });
    }
    BlockTree { blocks }
}

proptest! {
    #[test]
    fn prop_calendar_date_check_matches_gregorian_rules(
        year in any::<u16>(),
        month in any::<u8>(),
        day in any::<u8>(),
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
    }

    #[test]
    fn prop_calendar_date_ord_is_lexicographic(
        a in arb_valid_date(),
        b in arb_valid_date(),
    ) {
        prop_assert_eq!(
            a.cmp(&b),
            (a.year, a.month, a.day).cmp(&(b.year, b.month, b.day))
        );
    }

    #[test]
    fn prop_outline_fold_hoist_and_read_authority(
        spec in prop::collection::vec(
            (any::<u8>(), prop::collection::vec(any::<u8>(), 0..4)),
            1..6,
        ),
        fold_mask in prop::collection::vec(any::<bool>(), 1..6),
        note_byte in any::<u8>(),
        allow_read in any::<bool>(),
    ) {
        let tree = build_two_level_tree(&spec);
        let full = outline_entries(&tree);

        // Empty collapsed set equals full outline.
        let empty_folded = folded_entries(&tree, &BTreeSet::new());
        prop_assert_eq!(&empty_folded, &full);

        // Folding root blocks hides their children while keeping the root rows.
        let mut collapsed = BTreeSet::new();
        for (idx, block) in tree.blocks.iter().enumerate() {
            if fold_mask.get(idx).copied().unwrap_or(false) {
                collapsed.insert(block.id.clone());
            }
        }
        let folded = folded_entries(&tree, &collapsed);
        prop_assert!(folded.len() <= full.len());
        for entry in &folded {
            prop_assert!(full.iter().any(|f| f.block.id == entry.block.id && f.depth == entry.depth));
        }

        // Hoisting an existing root produces depth 0 at index 0 and includes its children at depth 1.
        let first_root = &tree.blocks[0];
        let hoisted = hoisted_entries(&tree, &first_root.id);
        prop_assert!(hoisted.is_some());
        if let Some(entries) = &hoisted {
            prop_assert_eq!(entries.len(), 1 + first_root.children.len());
            prop_assert_eq!(&entries[0].block.id, &first_root.id);
            prop_assert_eq!(entries[0].depth, 0);
            for child_entry in entries.iter().skip(1) {
                prop_assert_eq!(child_entry.depth, 1);
            }
        }

        // Hoisting an absent block always yields None.
        let missing = block_id("nonexistent_block_id");
        prop_assert!(hoisted_entries(&tree, &missing).is_none());

        // readable_outline enforces can_read across all modes.
        let note_hash = hash_from_byte(note_byte);
        let gate = move |h: &Hash| allow_read && *h == note_hash;
        let r_full = readable_outline(&note_hash, &tree, OutlineMode::Full, &gate);
        let r_fold = readable_outline(&note_hash, &tree, OutlineMode::Folded(&collapsed), &gate);
        let r_hoist = readable_outline(&note_hash, &tree, OutlineMode::Hoisted(&first_root.id), &gate);
        if allow_read {
            prop_assert_eq!(r_full, Some(full));
            prop_assert_eq!(r_fold, Some(folded));
            prop_assert_eq!(r_hoist, hoisted);
        } else {
            prop_assert!(r_full.is_none());
            prop_assert!(r_fold.is_none());
            prop_assert!(r_hoist.is_none());
        }
    }

    #[test]
    fn prop_journal_view_and_capture_target_respect_read_authority(
        raw_notes in prop::collection::vec(
            (any::<u8>(), any::<bool>(), prop::collection::vec(arb_valid_date(), 0..4)),
            0..8,
        ),
        query_date in arb_valid_date(),
    ) {
        let mut allowed_hashes = BTreeSet::new();
        let mut notes = Vec::with_capacity(raw_notes.len());
        for (idx, (byte, readable, dates)) in raw_notes.into_iter().enumerate() {
            // Ensure distinct note hashes across entries by mixing index into byte 0..1.
            let mut bytes = [byte; 32];
            bytes[0] = u8::try_from(idx).unwrap_or(0);
            let h = Hash::from_bytes(bytes);
            if readable {
                allowed_hashes.insert(h);
            }
            notes.push(ProjectedNote {
                note: h,
                revision: hash_from_byte(byte.wrapping_add(1)),
                tree: BlockTree::default(),
                dates,
                properties: Vec::new(),
            });
        }

        let can_read = |h: &Hash| allowed_hashes.contains(h);
        let rows = journal_view(&notes, &can_read);

        // Expected total rows equals sum of dates across readable notes.
        let expected_len: usize = notes
            .iter()
            .filter(|n| allowed_hashes.contains(&n.note))
            .map(|n| n.dates.len())
            .sum();
        prop_assert_eq!(rows.len(), expected_len);

        // Every emitted row is readable and sorted by (date, note hash).
        for row in &rows {
            prop_assert!(allowed_hashes.contains(&row.note.note));
        }
        for pair in rows.windows(2) {
            let lhs = (pair[0].date, pair[0].note.note);
            let rhs = (pair[1].date, pair[1].note.note);
            prop_assert!(lhs <= rhs);
        }

        // capture_target selects the first readable note carrying query_date, else Create.
        let first_readable = notes
            .iter()
            .find(|n| allowed_hashes.contains(&n.note) && n.dates.contains(&query_date));
        match (capture_target(&notes, query_date, &can_read), first_readable) {
            (CaptureTarget::Existing { note }, Some(expected)) => {
                prop_assert_eq!(note.note, expected.note);
            }
            (CaptureTarget::Create { date }, None) => {
                prop_assert_eq!(date, query_date);
            }
            _ => prop_assert!(false, "capture_target disagreed with readable notes"),
        }
    }

    #[test]
    fn prop_property_filter_matches_semantics(
        val in arb_property_value(),
        needle in "[a-zA-Z0-9_-]{0,8}",
        bound in any::<i64>(),
    ) {
        prop_assert!(PropertyFilter::Present.matches(&val));
        prop_assert!(PropertyFilter::Equals(val.clone()).matches(&val));

        let contains_res = PropertyFilter::Contains(needle.clone()).matches(&val);
        match &val {
            PropertyValue::Text(s) => prop_assert_eq!(contains_res, s.contains(&needle)),
            _ => prop_assert!(!contains_res),
        }

        let gt_res = PropertyFilter::GreaterThan(bound).matches(&val);
        match &val {
            PropertyValue::Integer(n) => prop_assert_eq!(gt_res, *n > bound),
            _ => prop_assert!(!gt_res),
        }
    }

    #[test]
    fn prop_database_view_filtering_sorting_and_cell_edits(
        raw_notes in prop::collection::vec(
            (any::<u8>(), any::<bool>(), prop::option::of(any::<i64>()), prop::option::of("[a-z]{1,6}")),
            0..10,
        ),
        min_score in any::<i64>(),
        dir in arb_sort_direction(),
    ) {
        let mut allowed_hashes = BTreeSet::new();
        let mut notes = Vec::with_capacity(raw_notes.len());
        for (idx, (byte, readable, score, label)) in raw_notes.into_iter().enumerate() {
            let mut bytes = [byte; 32];
            bytes[0] = u8::try_from(idx).unwrap_or(0);
            let h = Hash::from_bytes(bytes);
            if readable {
                allowed_hashes.insert(h);
            }
            let mut properties = Vec::new();
            if let Some(s) = score {
                properties.push(NoteProperty {
                    name: "score".to_owned(),
                    value: PropertyValue::Integer(s),
                });
            }
            if let Some(l) = label {
                properties.push(NoteProperty {
                    name: "label".to_owned(),
                    value: PropertyValue::Text(l),
                });
            }
            notes.push(ProjectedNote {
                note: h,
                revision: hash_from_byte(byte.wrapping_add(2)),
                tree: BlockTree::default(),
                dates: Vec::new(),
                properties,
            });
        }

        let mut filters = BTreeMap::new();
        filters.insert("score".to_owned(), PropertyFilter::GreaterThan(min_score));
        let def = DatabaseDefinition {
            name: "scores".to_owned(),
            filters,
            columns: vec!["score".to_owned(), "label".to_owned()],
            sort: Some(("score".to_owned(), dir.clone())),
        };

        let can_read = |h: &Hash| allowed_hashes.contains(h);
        let rows = database_view(&def, &notes, &can_read);

        // Every returned row is readable, has 2 cells, and satisfies score > min_score.
        let mut extracted_scores = Vec::with_capacity(rows.len());
        for row in &rows {
            prop_assert!(allowed_hashes.contains(&row.note.note));
            prop_assert_eq!(row.cells.len(), 2);
            match row.cells[0] {
                Some(PropertyValue::Integer(v)) => {
                    prop_assert!(*v > min_score);
                    extracted_scores.push(*v);
                }
                _ => prop_assert!(false, "expected integer score cell matching filter"),
            }
        }

        // Verify sort order matches direction.
        for pair in extracted_scores.windows(2) {
            match dir {
                SortDirection::Ascending => prop_assert!(pair[0] <= pair[1]),
                SortDirection::Descending => prop_assert!(pair[0] >= pair[1]),
            }
        }

        // describe_cell_edit gates on can_read and preserves note/column/value.
        for note in &notes {
            let edit = describe_cell_edit(note, "score", PropertyValue::Integer(42), &can_read);
            if allowed_hashes.contains(&note.note) {
                prop_assert_eq!(
                    edit,
                    Some(PropertyEdit {
                        note: note.note,
                        name: "score".to_owned(),
                        value: PropertyValue::Integer(42),
                    })
                );
            } else {
                prop_assert!(edit.is_none());
            }
        }
    }

    #[test]
    fn prop_database_definition_json_roundtrip(
        name in "[a-zA-Z0-9 _-]{0,20}",
        filters in prop::collection::btree_map("[a-z]{1,8}", arb_property_filter(), 0..4),
        columns in prop::collection::vec("[a-z]{1,8}", 0..5),
        sort in prop::option::of(("[a-z]{1,8}", arb_sort_direction())),
    ) {
        let def = DatabaseDefinition {
            name,
            filters,
            columns,
            sort,
        };
        let encoded = serde_json::to_string(&def);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<DatabaseDefinition, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, def);
            }
        }
    }

    #[test]
    fn prop_render_transclusion_authorization_and_resolution(
        target_byte in any::<u8>(),
        source_byte in any::<u8>(),
        rev_byte in any::<u8>(),
        pinned_text in "[a-zA-Z0-9 ]{1,16}",
        head_text in "[a-zA-Z0-9 ]{1,16}",
        allow_source in any::<bool>(),
    ) {
        let target_note = hash_from_byte(target_byte);
        let source_note = hash_from_byte(source_byte);
        let rev = hash_from_byte(rev_byte);
        let bid = block_id("blk-target");

        let pinned_tree = BlockTree {
            blocks: vec![make_paragraph("blk-target", &pinned_text, Vec::new())],
        };
        let head_tree = BlockTree {
            blocks: vec![make_paragraph("blk-target", &head_text, Vec::new())],
        };

        let can_read = move |h: &Hash| allow_source && *h == source_note;

        // Whole-note transclusion (target_block = None) always yields Unresolved.
        let whole = render_transclusion(
            &target_note,
            Some(rev),
            None,
            Some(&pinned_tree),
            Some(&head_tree),
            &source_note,
            &can_read,
        );
        prop_assert_eq!(whole, TransclusionRender::Unresolved);

        // Pinned resolution respects can_read(source_note).
        let pinned_res = render_transclusion(
            &target_note,
            Some(rev),
            Some(&bid),
            Some(&pinned_tree),
            Some(&head_tree),
            &source_note,
            &can_read,
        );
        if allow_source {
            prop_assert_eq!(
                pinned_res,
                TransclusionRender::Content {
                    block: &pinned_tree.blocks[0],
                    pinned: true,
                }
            );
        } else {
            prop_assert_eq!(pinned_res, TransclusionRender::Unresolved);
        }

        // Head resolution (no pinned_revision) resolves against head_tree when readable.
        let head_res = render_transclusion(
            &target_note,
            None,
            Some(&bid),
            None,
            Some(&head_tree),
            &source_note,
            &can_read,
        );
        if allow_source {
            prop_assert_eq!(
                head_res,
                TransclusionRender::Content {
                    block: &head_tree.blocks[0],
                    pinned: false,
                }
            );
        } else {
            prop_assert_eq!(head_res, TransclusionRender::Unresolved);
        }
    }
}
