//! Additive property-based tests for `id_store::note_links`
//! (audit batch `id-store-audit-note-links-20261228-122858-v1`, Refs #2048, #3816, #4405, #13583).

use std::collections::HashSet;

use id_store::documents::DocumentRef;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp,
    check_note_link_op, is_note_link_kind, project_links,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn tagged_hash(tag: u8, n: u16) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[1..3].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn make_doc_ref(seed: u8) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", &[b'n', seed])
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err}")))
}

fn arb_surface() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 _-]{1,40}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_concurrent_heads_and_pinned_non_head_revisions_project_cleanly(
        surf_r0 in arb_surface(),
        surf_r1 in arb_surface(),
        surf_r2 in arb_surface(),
        surf_r3 in arb_surface(),
    ) {
        let src_id = tagged_hash(10, 1);
        let r1_id = tagged_hash(10, 2);
        let r2_id = tagged_hash(10, 3);
        let r3_id = tagged_hash(10, 4);

        let tgt_id = tagged_hash(20, 1);
        let t1_id = tagged_hash(20, 2);

        let missing_target = tagged_hash(99, 1);
        let invalid_pin = tagged_hash(99, 2);

        let forked_events = vec![
            AppliedNote {
                id: src_id,
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(1)?,
                },
            },
            AppliedNote {
                id: r1_id,
                author: [1u8; 32],
                op: NoteOp::Revise {
                    note: src_id,
                    content: make_doc_ref(2)?,
                    parents: vec![src_id],
                    proposal: None,
                },
            },
            AppliedNote {
                id: r2_id,
                author: [2u8; 32],
                op: NoteOp::Revise {
                    note: src_id,
                    content: make_doc_ref(3)?,
                    parents: vec![src_id],
                    proposal: None,
                },
            },
            AppliedNote {
                id: tgt_id,
                author: [3u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(4)?,
                },
            },
            AppliedNote {
                id: t1_id,
                author: [3u8; 32],
                op: NoteOp::Revise {
                    note: tgt_id,
                    content: make_doc_ref(5)?,
                    parents: vec![tgt_id],
                    proposal: None,
                },
            },
        ];

        let notes_forked = fold_notes(&forked_events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;

        let link_superseded = AppliedLink {
            id: tagged_hash(30, 1),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: src_id,
                target: missing_target,
                surface: surf_r0,
                pin: Some(invalid_pin),
            },
        };
        let link_r1_pinned_old_target = AppliedLink {
            id: tagged_hash(30, 2),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: r1_id,
                target: tgt_id,
                surface: surf_r1,
                pin: Some(tgt_id),
            },
        };
        let link_r2_pinned_head_target = AppliedLink {
            id: tagged_hash(30, 3),
            author: [2u8; 32],
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: r2_id,
                target: tgt_id,
                surface: surf_r2,
                pin: Some(t1_id),
            },
        };

        let proj_forked = project_links(
            &notes_forked,
            &[
                link_superseded.clone(),
                link_r1_pinned_old_target.clone(),
                link_r2_pinned_head_target.clone(),
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("project_links forked failed: {err}")))?;

        let projected_ids: HashSet<Hash> = proj_forked.edges().iter().map(|e| e.id).collect();
        prop_assert_eq!(projected_ids.len(), 2);
        prop_assert!(projected_ids.contains(&link_r1_pinned_old_target.id));
        prop_assert!(projected_ids.contains(&link_r2_pinned_head_target.id));
        prop_assert!(!projected_ids.contains(&link_superseded.id));

        let mut merged_events = forked_events;
        merged_events.push(AppliedNote {
            id: r3_id,
            author: [1u8; 32],
            op: NoteOp::Revise {
                note: src_id,
                content: make_doc_ref(6)?,
                parents: vec![r1_id, r2_id],
                proposal: None,
            },
        });
        let notes_merged = fold_notes(&merged_events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes merged failed: {err}")))?;

        let link_r3 = AppliedLink {
            id: tagged_hash(30, 4),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: r3_id,
                target: tgt_id,
                surface: surf_r3,
                pin: None,
            },
        };

        let proj_merged = project_links(
            &notes_merged,
            &[
                link_superseded,
                link_r1_pinned_old_target,
                link_r2_pinned_head_target,
                link_r3.clone(),
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("project_links merged failed: {err}")))?;

        prop_assert_eq!(proj_merged.edges().len(), 1);
        prop_assert_eq!(proj_merged.edges().first().map(|e| e.id), Some(link_r3.id));
    }

    #[test]
    fn prop_revision_and_pin_ownership_errors_enforced(
        surf in arb_surface(),
        bad_tag in 40u8..=80u8,
    ) {
        let note_a = tagged_hash(11, 1);
        let note_b = tagged_hash(11, 2);
        let events = vec![
            AppliedNote {
                id: note_a,
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(11)?,
                },
            },
            AppliedNote {
                id: note_b,
                author: [2u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(12)?,
                },
            },
        ];
        let notes = fold_notes(&events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;

        let wrong_rev_link = AppliedLink {
            id: tagged_hash(31, 1),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: note_a,
                revision: note_b,
                target: note_b,
                surface: surf.clone(),
                pin: None,
            },
        };
        let rev_res = project_links(&notes, &[wrong_rev_link]);
        prop_assert!(matches!(
            rev_res,
            Err(LinkProjectionError::RevisionNotOfSource {
                revision,
                note,
                ..
            }) if revision == note_b && note == note_a
        ), "expected Err");

        let wrong_pin_from_source = AppliedLink {
            id: tagged_hash(31, 2),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: note_a,
                revision: note_a,
                target: note_b,
                surface: surf.clone(),
                pin: Some(note_a),
            },
        };
        let pin_res_other = project_links(&notes, &[wrong_pin_from_source]);
        prop_assert!(matches!(
            pin_res_other,
            Err(LinkProjectionError::PinNotOfTarget {
                pin,
                target,
                ..
            }) if pin == note_a && target == note_b
        ), "expected Err");

        let stray_pin = tagged_hash(bad_tag, 7);
        let wrong_pin_stray = AppliedLink {
            id: tagged_hash(31, 3),
            author: [1u8; 32],
            op: NoteLinkOp::Assert {
                source: note_a,
                revision: note_a,
                target: note_b,
                surface: surf,
                pin: Some(stray_pin),
            },
        };
        let pin_res_stray = project_links(&notes, &[wrong_pin_stray]);
        prop_assert!(matches!(
            pin_res_stray,
            Err(LinkProjectionError::PinNotOfTarget {
                pin,
                target,
                ..
            }) if pin == stray_pin && target == note_b
        ), "expected Err");
    }

    #[test]
    fn prop_self_links_and_can_read_predicate_monotonicity_and_inversion(
        note_count in 2usize..=5,
        specs in prop::collection::vec((0usize..5, 0usize..5, arb_surface()), 1..=14),
        small_mask in 0u8..32u8,
        extra_mask in 0u8..32u8,
    ) {
        let mut note_events = Vec::with_capacity(note_count);
        for i in 0..note_count {
            let idx = u16::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            let seed = u8::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u8 conversion failed: {err}")))?;
            note_events.push(AppliedNote {
                id: tagged_hash(12, idx),
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(seed)?,
                },
            });
        }
        let notes = fold_notes(&note_events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;

        let mut links = Vec::with_capacity(specs.len() + note_count);
        let mut next_link_idx: u16 = 0;

        for i in 0..note_count {
            let note_id = tagged_hash(
                12,
                u16::try_from(i)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?,
            );
            links.push(AppliedLink {
                id: tagged_hash(32, next_link_idx),
                author: [1u8; 32],
                op: NoteLinkOp::Assert {
                    source: note_id,
                    revision: note_id,
                    target: note_id,
                    surface: "self-ref".to_owned(),
                    pin: Some(note_id),
                },
            });
            next_link_idx = next_link_idx.saturating_add(1);
        }

        for (s, t, surface) in specs {
            let src = tagged_hash(
                12,
                u16::try_from(s % note_count)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?,
            );
            let tgt = tagged_hash(
                12,
                u16::try_from(t % note_count)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?,
            );
            links.push(AppliedLink {
                id: tagged_hash(32, next_link_idx),
                author: [2u8; 32],
                op: NoteLinkOp::Assert {
                    source: src,
                    revision: src,
                    target: tgt,
                    surface,
                    pin: None,
                },
            });
            next_link_idx = next_link_idx.saturating_add(1);
        }

        let proj = project_links(&notes, &links)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let mut small_set = HashSet::new();
        let mut large_set = HashSet::new();
        for i in 0..note_count {
            let note_id = tagged_hash(
                12,
                u16::try_from(i)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?,
            );
            let bit = 1u8 << i;
            if (small_mask & bit) != 0 {
                small_set.insert(note_id);
                large_set.insert(note_id);
            } else if (extra_mask & bit) != 0 {
                large_set.insert(note_id);
            }
        }

        let pred_small = |note: &Hash| small_set.contains(note);
        let pred_large = |note: &Hash| large_set.contains(note);

        for i in 0..note_count {
            let note_id = tagged_hash(
                12,
                u16::try_from(i)
                    .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?,
            );
            let out_small = proj.links_from_readable(note_id, &pred_small);
            let out_large = proj.links_from_readable(note_id, &pred_large);
            let out_vis = proj.links_from_visible(note_id, &small_set);
            prop_assert_eq!(out_small.clone(), out_vis);

            let back_small = proj.backlinks_to_readable(note_id, &pred_small);
            let back_large = proj.backlinks_to_readable(note_id, &pred_large);
            let back_vis = proj.backlinks_to_visible(note_id, &small_set);
            prop_assert_eq!(back_small.clone(), back_vis);

            let out_large_ids: HashSet<Hash> = out_large.iter().map(|e| e.id).collect();
            for edge in &out_small {
                prop_assert!(out_large_ids.contains(&edge.id));
                let target_back = proj.backlinks_to_readable(edge.target, &pred_small);
                prop_assert!(target_back.iter().any(|b| b.id == edge.id));
            }

            let back_large_ids: HashSet<Hash> = back_large.iter().map(|e| e.id).collect();
            for edge in &back_small {
                prop_assert!(back_large_ids.contains(&edge.id));
                let source_out = proj.links_from_readable(edge.source, &pred_small);
                prop_assert!(source_out.iter().any(|o| o.id == edge.id));
            }

            let has_self_out = out_small.iter().any(|e| e.source == note_id && e.target == note_id);
            let has_self_back = back_small.iter().any(|e| e.source == note_id && e.target == note_id);
            prop_assert_eq!(has_self_out, small_set.contains(&note_id));
            prop_assert_eq!(has_self_back, small_set.contains(&note_id));
        }
    }

    #[test]
    fn prop_readable_pagination_zero_limit_and_backlink_cursor_non_leakage(
        source_count in 2usize..=6,
        visible_mask in 0u8..64u8,
        limit in 1usize..=4,
    ) {
        let target_id = tagged_hash(13, 0);
        let mut note_events = vec![AppliedNote {
            id: target_id,
            author: [1u8; 32],
            op: NoteOp::Create {
                content: make_doc_ref(0)?,
            },
        }];
        let mut links = Vec::with_capacity(source_count);
        for i in 1..=source_count {
            let idx = u16::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            let seed = u8::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u8 conversion failed: {err}")))?;
            let src_id = tagged_hash(13, idx);
            note_events.push(AppliedNote {
                id: src_id,
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(seed)?,
                },
            });
            links.push(AppliedLink {
                id: tagged_hash(33, idx),
                author: [2u8; 32],
                op: NoteLinkOp::Assert {
                    source: src_id,
                    revision: src_id,
                    target: target_id,
                    surface: format!("ref-{i}"),
                    pin: None,
                },
            });
        }
        let notes = fold_notes(&note_events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let proj = project_links(&notes, &links)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let mut readable = HashSet::new();
        readable.insert(target_id);
        let mut hidden_link_ids = Vec::new();
        for i in 1..=source_count {
            let idx = u16::try_from(i)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            let src_id = tagged_hash(13, idx);
            if (visible_mask & (1u8 << (i - 1))) != 0 {
                readable.insert(src_id);
            } else {
                hidden_link_ids.push(tagged_hash(33, idx));
            }
        }

        let pred = |note: &Hash| readable.contains(note);
        let full_backlinks = proj.backlinks_to_readable(target_id, &pred);

        let zero_page = proj.backlinks_to_readable_page(target_id, &pred, 0, None);
        prop_assert!(zero_page.edges.is_empty());
        prop_assert_eq!(zero_page.has_next, !full_backlinks.is_empty());

        let mut walked = Vec::new();
        let mut cursor = None;
        let mut steps = 0usize;
        loop {
            let page = proj.backlinks_to_readable_page(target_id, &pred, limit, cursor);
            prop_assert!(page.edges.len() <= limit);
            walked.extend(page.edges.iter().copied());
            if !page.has_next {
                break;
            }
            cursor = page.edges.last().map(|e| e.id);
            prop_assert!(cursor.is_some());
            steps = steps.saturating_add(1);
            prop_assert!(steps <= source_count + 1);
        }
        prop_assert_eq!(walked, full_backlinks);

        for hidden_id in hidden_link_ids {
            let probe = proj.backlinks_to_readable_page(target_id, &pred, limit, Some(hidden_id));
            prop_assert!(probe.edges.is_empty());
            prop_assert!(!probe.has_next);
        }
    }

    #[test]
    fn prop_canonical_sort_tiebreakers_and_serde_roundtrip(
        surfaces in prop::collection::vec(arb_surface(), 2..=8),
        pin_present in any::<bool>(),
    ) {
        let src = tagged_hash(14, 1);
        let tgt = tagged_hash(14, 2);
        let events = vec![
            AppliedNote {
                id: src,
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(21)?,
                },
            },
            AppliedNote {
                id: tgt,
                author: [1u8; 32],
                op: NoteOp::Create {
                    content: make_doc_ref(22)?,
                },
            },
        ];
        let notes = fold_notes(&events)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;

        let mut links = Vec::with_capacity(surfaces.len() * 2);
        let mut id_counter: u16 = 100;
        for surface in &surfaces {
            for _ in 0..2 {
                let op = NoteLinkOp::Assert {
                    source: src,
                    revision: src,
                    target: tgt,
                    surface: surface.clone(),
                    pin: pin_present.then_some(tgt),
                };
                let encoded = serde_json::to_vec(&op)
                    .map_err(|err| TestCaseError::fail(format!("serde_json::to_vec failed: {err}")))?;
                let decoded: NoteLinkOp = serde_json::from_slice(&encoded)
                    .map_err(|err| TestCaseError::fail(format!("serde_json::from_slice failed: {err}")))?;
                prop_assert_eq!(&decoded, &op);

                links.push(AppliedLink {
                    id: tagged_hash(34, id_counter),
                    author: [3u8; 32],
                    op,
                });
                id_counter = id_counter.saturating_sub(1);
            }
        }

        let proj = project_links(&notes, &links)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        let edges = proj.edges();
        for pair in edges.windows(2) {
            if let [a, b] = pair {
                let ka = (*a.source.as_bytes(), *a.target.as_bytes(), &a.surface, *a.id.as_bytes());
                let kb = (*b.source.as_bytes(), *b.target.as_bytes(), &b.surface, *b.id.as_bytes());
                prop_assert!(ka < kb);
            }
        }

        // Exact UTF-8 multibyte MAX_SURFACE_BYTES boundary (256 * 2-byte NFC 'é' = 512 bytes).
        let exact_max_nfc = "\u{00E9}".repeat(MAX_SURFACE_BYTES / 2);
        prop_assert_eq!(exact_max_nfc.len(), MAX_SURFACE_BYTES);
        let op_exact = NoteLinkOp::Assert {
            source: src,
            revision: src,
            target: tgt,
            surface: exact_max_nfc.clone(),
            pin: None,
        };
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(check_note_link_op(LINK_KIND, &op_exact).is_ok());

        let mut over_max = exact_max_nfc;
        over_max.push('a');
        prop_assert_eq!(over_max.len(), MAX_SURFACE_BYTES + 1);
        let op_over = NoteLinkOp::Assert {
            source: src,
            revision: src,
            target: tgt,
            surface: over_max,
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &op_over),
            Err(NoteLinkError::Field(_))
        ));
    }
}
