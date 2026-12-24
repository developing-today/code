#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_projections::{
    CalendarDate, CaptureTarget, DatabaseDefinition, DateError, NoteProperty, OutlineMode,
    ProjectedNote, PropertyFilter, PropertyValue, SortDirection, capture_target, database_view,
    describe_cell_edit, folded_entries, hoisted_entries, journal_view, outline_entries,
    readable_outline,
};
use p2panda_core::Hash;

fn sample_tree() -> BlockTree {
    BlockTree {
        blocks: vec![Block {
            id: BlockId("root".to_owned()),
            kind: BlockKind::Paragraph,
            text: "Root".to_owned(),
            children: vec![Block {
                id: BlockId("child".to_owned()),
                kind: BlockKind::ListItem,
                text: "Child".to_owned(),
                children: vec![],
            }],
        }],
    }
}

#[test]
fn calendar_date_validation_checks_month_and_leap_year_days() {
    CalendarDate {
        year: 2024,
        month: 2,
        day: 29,
    }
    .check()
    .unwrap();
    assert!(matches!(
        CalendarDate {
            year: 2025,
            month: 2,
            day: 29,
        }
        .check(),
        Err(DateError::Day(29, 2025, 2))
    ));
    assert!(matches!(
        CalendarDate {
            year: 2025,
            month: 13,
            day: 1,
        }
        .check(),
        Err(DateError::Month(13))
    ));
}

#[test]
fn outline_folded_hoisted_and_readable_modes() {
    let tree = sample_tree();
    let full = outline_entries(&tree);
    assert_eq!(full.len(), 2);
    assert_eq!(full[0].depth, 0);
    assert_eq!(full[1].depth, 1);

    let collapsed: BTreeSet<BlockId> = [BlockId("root".to_owned())].into_iter().collect();
    assert_eq!(folded_entries(&tree, &collapsed).len(), 1);

    let hoisted = hoisted_entries(&tree, &BlockId("child".to_owned())).unwrap();
    assert_eq!(hoisted.len(), 1);
    assert_eq!(hoisted[0].depth, 0);

    let note_id = Hash::digest(b"n-outline");
    assert!(readable_outline(&note_id, &tree, OutlineMode::Full, &|_| false).is_none());
    assert_eq!(
        readable_outline(&note_id, &tree, OutlineMode::Full, &|_| true)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn journal_capture_and_database_views_respect_filters_and_readability() {
    let d1 = CalendarDate {
        year: 2026,
        month: 12,
        day: 9,
    };
    let d2 = CalendarDate {
        year: 2026,
        month: 12,
        day: 10,
    };
    let note = ProjectedNote {
        note: Hash::digest(b"n-proj"),
        revision: Hash::digest(b"r-proj"),
        tree: sample_tree(),
        dates: vec![d1],
        properties: vec![
            NoteProperty {
                name: "status".to_owned(),
                value: PropertyValue::Text("active".to_owned()),
            },
            NoteProperty {
                name: "priority".to_owned(),
                value: PropertyValue::Integer(5),
            },
        ],
    };

    let notes = [note];
    assert_eq!(journal_view(&notes, &|_| true).len(), 1);
    assert!(matches!(
        capture_target(&notes, d1, &|_| true),
        CaptureTarget::Existing { .. }
    ));
    assert_eq!(
        capture_target(&notes, d2, &|_| true),
        CaptureTarget::Create { date: d2 }
    );

    let mut filters = BTreeMap::new();
    filters.insert("priority".to_owned(), PropertyFilter::GreaterThan(3));
    let def = DatabaseDefinition {
        name: "Tasks".to_owned(),
        filters,
        columns: vec!["status".to_owned(), "priority".to_owned()],
        sort: Some(("priority".to_owned(), SortDirection::Descending)),
    };
    let rows = database_view(&def, &notes, &|_| true);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cells.len(), 2);

    let edit = describe_cell_edit(
        &notes[0],
        "status",
        PropertyValue::Text("done".to_owned()),
        &|_| true,
    );
    assert!(edit.is_some());
    assert!(
        describe_cell_edit(
            &notes[0],
            "status",
            PropertyValue::Text("done".to_owned()),
            &|_| false,
        )
        .is_none()
    );
}
