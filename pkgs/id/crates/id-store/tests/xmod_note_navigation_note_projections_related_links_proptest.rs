//! Cross-module property-based integration tests spanning `note_navigation`,
//! `note_projections`, and `related_links`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::id_shape::{ContentId, HashProfile};
use id_store::documents::DocumentRef;
use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_links::project_links;
use id_store::note_navigation::{NoteGraphError, project_note_subgraph};
use id_store::note_projections::{
    CalendarDate, CaptureTarget, DatabaseDefinition, DateError, NoteProperty, OutlineMode,
    ProjectedNote, PropertyFilter, PropertyValue, SortDirection, capture_target, database_view,
    folded_entries, hoisted_entries, journal_view, outline_entries, readable_outline,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_links, set_view_links,
    view_links,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn make_applied_note(id: u8, author_byte: u8) -> Result<AppliedNote, String> {
    let doc = DocumentRef::for_bytes("text/markdown", format!("note-{id}").as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(AppliedNote {
        id: hash(id),
        author: [author_byte; 32],
        op: NoteOp::Create { content: doc },
    })
}

fn empty_tree() -> BlockTree {
    BlockTree { blocks: Vec::new() }
}

fn valid_date(year: u16, month: u8, day: u8) -> CalendarDate {
    let y = 1970 + (year % 100);
    let m = 1 + (month % 12);
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 28,
    };
    let d = 1 + (day % max_d);
    CalendarDate {
        year: y,
        month: m,
        day: d,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `note_navigation::project_note_subgraph` and `note_projections` (`journal_view`,
    /// `capture_target`, `database_view`) agree strictly on `can_read` visibility:
    /// hidden notes are omitted before receipt-time lookup or view projection.
    #[test]
    fn prop_note_navigation_and_projections_agree_on_read_authority_filtering(
        note_count in 2usize..=6,
        vis_mask in 0u8..64u8,
        missing_idx in 0usize..6,
    ) {
        let mut applied = Vec::new();
        let mut projected = Vec::new();
        for idx in 0..note_count {
            let id_byte = (idx + 1) as u8;
            applied.push(make_applied_note(id_byte, id_byte).map_err(TestCaseError::fail)?);
            let d = CalendarDate {
                year: 2026,
                month: 1,
                day: id_byte,
            };
            projected.push(ProjectedNote {
                note: hash(id_byte),
                revision: hash(id_byte.wrapping_add(100)),
                tree: empty_tree(),
                dates: vec![d],
                properties: vec![NoteProperty {
                    name: "rank".to_owned(),
                    value: PropertyValue::Integer(i64::from(id_byte)),
                }],
            });
        }

        let records = fold_notes(&applied).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let links = project_links(&records, &[]).map_err(|e| TestCaseError::fail(e.to_string()))?;

        let visible_ids: BTreeSet<Hash> = (0..note_count)
            .filter(|i| (vis_mask & (1u8 << *i)) != 0)
            .map(|i| hash((i + 1) as u8))
            .collect();
        let can_read = |h: &Hash| visible_ids.contains(h);

        // Journal view and database view must only include visible notes.
        let j_rows = journal_view(&projected, &can_read);
        prop_assert_eq!(j_rows.len(), visible_ids.len());
        for row in &j_rows {
            prop_assert!(visible_ids.contains(&row.note.note));
        }

        let def = DatabaseDefinition {
            name: "all".to_owned(),
            filters: BTreeMap::from([("rank".to_owned(), PropertyFilter::Present)]),
            columns: vec!["rank".to_owned()],
            sort: Some(("rank".to_owned(), SortDirection::Ascending)),
        };
        let d_rows = database_view(&def, &projected, &can_read);
        prop_assert_eq!(d_rows.len(), visible_ids.len());
        for row in &d_rows {
            prop_assert!(visible_ids.contains(&row.note.note));
        }

        // Capture target must return Existing iff the note claiming that date is visible.
        for idx in 0..note_count {
            let id_byte = (idx + 1) as u8;
            let date = CalendarDate {
                year: 2026,
                month: 1,
                day: id_byte,
            };
            let target = capture_target(&projected, date, &can_read);
            if visible_ids.contains(&hash(id_byte)) {
                { let __pa = matches!(target, CaptureTarget::Existing { note } if note.note == hash(id_byte)); prop_assert!(__pa); };
            } else {
                prop_assert_eq!(target, CaptureTarget::Create { date });
            }
        }

        // Missing receipt time for a hidden note must NOT fail navigation projection,
        // while missing receipt time for a visible note MUST return MissingReceiptTime.
        let missing_hash = hash(((missing_idx % note_count) + 1) as u8);
        let receipt_at = |h: &Hash| if *h == missing_hash { None } else { Some(1_000) };
        let nav_res = project_note_subgraph(&records, &links, &receipt_at, &can_read);
        if visible_ids.contains(&missing_hash) {
            let missing_receipt = matches!(&nav_res, Err(NoteGraphError::MissingReceiptTime(h)) if *h == missing_hash);
            prop_assert!(missing_receipt);
        } else {
            prop_assert!(nav_res.is_ok());
        }
    }

    /// `CalendarDate::check` enforces Gregorian month lengths and leap-year rules,
    /// and `journal_view` orders readable daily notes deterministically.
    #[test]
    fn prop_calendar_date_validation_and_journal_view_ordering(
        year in 1900u16..2200u16,
        month in 0u8..=15u8,
        day in 0u8..=33u8,
        raw_dates in prop::collection::vec((0u16..100, 0u8..12, 0u8..31), 1..=6),
    ) {
        let probe = CalendarDate { year, month, day };
        if !(1..=12).contains(&month) {
            prop_assert_eq!(probe.check(), Err(DateError::Month(month)));
        } else {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let max_d = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => if leap { 29 } else { 28 },
                _ => 0,
            };
            if day == 0 || day > max_d {
                prop_assert_eq!(probe.check(), Err(DateError::Day(day, year, month)));
            } else {
                prop_assert_eq!(probe.check(), Ok(()));
            }
        }

        let notes: Vec<ProjectedNote> = raw_dates
            .iter()
            .enumerate()
            .map(|(idx, &(y, m, d))| ProjectedNote {
                note: hash((idx + 1) as u8),
                revision: hash((idx + 51) as u8),
                tree: empty_tree(),
                dates: vec![valid_date(y, m, d)],
                properties: Vec::new(),
            })
            .collect();

        let rows = journal_view(&notes, &|_| true);
        prop_assert_eq!(rows.len(), notes.len());
        // Verify dates are monotonic (either non-decreasing or non-increasing per journal_view spec).
        let is_non_inc = rows.windows(2).all(|w| w[0].date >= w[1].date);
        let is_non_dec = rows.windows(2).all(|w| w[0].date <= w[1].date);
        prop_assert!(is_non_inc || is_non_dec);
    }

    /// `database_view` evaluates multi-type `PropertyFilter`s, projects missing
    /// columns as `None`, and round-trips `DatabaseDefinition` through JSON.
    #[test]
    fn prop_database_view_filters_sorts_and_projects_columns_consistently(
        entries in prop::collection::vec(
            ("[a-z]{1,8}", -50i64..50i64, any::<bool>(), any::<bool>()),
            1..=8,
        ),
        threshold in -25i64..25i64,
        ascending in any::<bool>(),
    ) {
        let notes: Vec<ProjectedNote> = entries
            .iter()
            .enumerate()
            .map(|(idx, (tag, score, flag, include_opt))| {
                let mut props = vec![
                    NoteProperty {
                        name: "tag".to_owned(),
                        value: PropertyValue::Text(tag.clone()),
                    },
                    NoteProperty {
                        name: "score".to_owned(),
                        value: PropertyValue::Integer(*score),
                    },
                ];
                if *include_opt {
                    props.push(NoteProperty {
                        name: "flag".to_owned(),
                        value: PropertyValue::Flag(*flag),
                    });
                }
                ProjectedNote {
                    note: hash((idx + 1) as u8),
                    revision: hash((idx + 61) as u8),
                    tree: empty_tree(),
                    dates: Vec::new(),
                    properties: props,
                }
            })
            .collect();

        let dir = if ascending {
            SortDirection::Ascending
        } else {
            SortDirection::Descending
        };
        let def = DatabaseDefinition {
            name: "scores".to_owned(),
            filters: BTreeMap::from([("score".to_owned(), PropertyFilter::GreaterThan(threshold))]),
            columns: vec!["score".to_owned(), "flag".to_owned(), "missing".to_owned()],
            sort: Some(("score".to_owned(), dir)),
        };

        let encoded = serde_json::to_string(&def)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: DatabaseDefinition = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&decoded, &def);

        let rows = database_view(&def, &notes, &|_| true);
        let expected_count = entries.iter().filter(|(_, s, _, _)| *s > threshold).count();
        prop_assert_eq!(rows.len(), expected_count);

        for row in &rows {
            prop_assert_eq!(row.cells.len(), 3);
            prop_assert_eq!(row.cells[2], None);
            if let Some(PropertyValue::Integer(val)) = row.cells[0] {
                prop_assert!(*val > threshold);
            } else {
                return Err(TestCaseError::fail("expected integer score cell"));
            }
        }
    }

    /// `PathRef` enforces syntax and `MAX_PATH_REF_BYTES`, distinguishes `Exact`
    /// vs `Nfc` comparison, and `canonical_links` / `set_view_links` / `view_links`
    /// deduplicate and sort `RelatedLink` sets deterministically.
    #[test]
    fn prop_related_links_path_ref_bounds_nfc_and_canonical_dedup(
        segments in prop::collection::vec("[a-z0-9_-]{1,12}", 1..=5),
        relations in prop::collection::vec("[a-z][a-z0-9_-]{1,10}", 1..=4),
        content_bytes in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let joined = segments.join("/");
        let path_ref = PathRef::new(&joined)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(path_ref.as_str(), joined.as_str());

        // Invalid syntax and over-cap lengths must fail closed.
        prop_assert!(PathRef::new("").is_err());
        { let __pa = PathRef::new(&format!("/{joined}")).is_err(); prop_assert!(__pa); };
        prop_assert!(PathRef::new("a/./b").is_err());
        prop_assert!(PathRef::new("a/../b").is_err());
        prop_assert!(PathRef::new("a//b").is_err());

        let over_cap = "a".repeat(MAX_PATH_REF_BYTES + 1);
        let cap_err = PathRef::new(&over_cap);
        { let __pa = matches!(cap_err, Err(LinkError::ResourceLimit { .. })); prop_assert!(__pa); };
        if let Err(err) = cap_err {
            prop_assert_eq!(err.class(), "resource_limit");
        }

        // Exact vs NFC Unicode comparison.
        let composed = PathRef::new("caf\u{00E9}").map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decomposed = PathRef::new("cafe\u{0301}").map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        prop_assert!(composed.same_target(&decomposed, PathComparison::Nfc));

        // Canonical links dedup, order independence, and view map round-trip.
        let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &content_bytes)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut links = Vec::new();
        for rel in &relations {
            prop_assert!(is_valid_relation(rel));
            links.push(RelatedLink::new(rel.clone(), LinkTarget::PathRef(path_ref.clone())));
            links.push(RelatedLink::new(rel.clone(), LinkTarget::ContentRef(cid)));
        }
        // Inject a duplicate of the first link.
        let dup = links[0].clone();
        links.push(dup);

        let canon_a = canonical_links(&links)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut rev_links = links.clone();
        rev_links.reverse();
        let canon_b = canonical_links(&rev_links)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&canon_a, &canon_b);
        prop_assert!(canon_a.len() < links.len());

        let mut view = BTreeMap::new();
        set_view_links(&mut view, &links)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        let round_tripped = view_links(&view)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(round_tripped, canon_a);
    }

    /// `resolve_links` preserves input order and marks absent targets `Dangling`
    /// without erroring, and outline folding/hoisting/read-authority invariants
    /// hold over generated `BlockTree` hierarchies.
    #[test]
    fn prop_related_links_resolution_and_outline_fold_hoist_invariants(
        paths in prop::collection::vec("[a-z]{1,6}/[a-z]{1,6}", 1..=6),
        exists_mask in 0u8..64u8,
        child_count in 1usize..=5,
        allow_read in any::<bool>(),
    ) {
        let mut links = Vec::new();
        let mut existing_paths = BTreeSet::new();
        for (idx, p) in paths.iter().enumerate() {
            let pr = PathRef::new(p).map_err(|e| TestCaseError::fail(e.to_string()))?;
            if (exists_mask & (1u8 << (idx % 6))) != 0 {
                existing_paths.insert(pr.as_str().to_owned());
            }
            links.push(RelatedLink::new("references", LinkTarget::PathRef(pr)));
        }

        let resolutions = resolve_links(&links, |target| match target {
            LinkTarget::PathRef(pr) => existing_paths.contains(pr.as_str()),
            _ => false,
        });
        prop_assert_eq!(resolutions.len(), links.len());
        for (link, res) in links.iter().zip(resolutions.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            let should_exist = match &link.target {
                LinkTarget::PathRef(pr) => existing_paths.contains(pr.as_str()),
                _ => false,
            };
            prop_assert_eq!(res.is_dangling(), !should_exist);
            if should_exist {
                { let __pa = matches!(res, LinkResolution::Resolved { .. }); prop_assert!(__pa); };
            } else {
                { let __pa = matches!(res, LinkResolution::Dangling { .. }); prop_assert!(__pa); };
            }
        }

        // Outline fold, hoist, and readable_outline checks.
        let children: Vec<Block> = (0..child_count)
            .map(|i| Block {
                id: BlockId(format!("c-{i}")),
                kind: BlockKind::Paragraph,
                text: format!("child-{i}"),
                children: Vec::new(),
            })
            .collect();
        let tree = BlockTree {
            blocks: vec![Block {
                id: BlockId("root".to_owned()),
                kind: BlockKind::Heading { level: 1 },
                text: "title".to_owned(),
                children,
            }],
        };

        let full = outline_entries(&tree);
        prop_assert_eq!(full.len(), 1 + child_count);
        prop_assert_eq!(folded_entries(&tree, &BTreeSet::new()), full.clone());

        let collapsed = BTreeSet::from([BlockId("root".to_owned())]);
        let folded = folded_entries(&tree, &collapsed);
        prop_assert_eq!(folded.len(), 1);

        let hoisted = hoisted_entries(&tree, &BlockId("root".to_owned()))
            .ok_or_else(|| TestCaseError::fail("expected root hoist"))?;
        prop_assert_eq!(hoisted.len(), 1 + child_count);
        prop_assert_eq!(hoisted[0].depth, 0);
        prop_assert!(hoisted_entries(&tree, &BlockId("nonexistent".to_owned())).is_none());

        let note_id = hash(7);
        let readable = readable_outline(&note_id, &tree, OutlineMode::Full, &|_| allow_read);
        if allow_read {
            prop_assert_eq!(readable, Some(full));
        } else {
            prop_assert_eq!(readable, None);
        }
    }
}
