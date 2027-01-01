//! Additive property-based tests for `id_store::note_links` covering multi-byte
//! NFC surface boundaries, `NoteLinkOp` serde round-trips, superseded-revision
//! dropping, concurrent branch heads, `RevisionNotOfSource` / `PinNotOfTarget`
//! error paths, pinned superseded target revisions, hidden-cursor non-leakage on
//! backlink and outgoing pagination, and `limit == 0` / default projection
//! boundaries (Refs #2048, #3816, #13583, #4405, #20785).

use std::collections::HashSet;

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjection, LinkProjectionError, MAX_SURFACE_BYTES, NoteLinkError,
    NoteLinkOp, check_note_link_op, is_note_link_kind, project_links,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_label(tag: &str, seed: u64, idx: usize) -> Hash {
    Hash::digest(format!("{tag}:{seed}:{idx}").as_bytes())
}

fn make_doc(seed: u64) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/plain", format!("note-body-{seed}").as_bytes())
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Verifies exact `MAX_SURFACE_BYTES` (512) acceptance and 513-byte rejection
    /// with multi-byte NFC UTF-8 characters (`é` = 2 bytes, `中` = 3 bytes,
    /// `😀` = 4 bytes), NFD rejection, and `NoteLinkOp` JSON serde round-trip.
    #[test]
    fn prop_multibyte_nfc_surface_boundaries_and_serde_roundtrip(
        unit_idx in 0usize..3,
        seed in any::<u64>(),
        has_pin in any::<bool>(),
    ) {
        let (ch, ch_bytes) = match unit_idx {
            0 => ('\u{00E9}', 2usize), // NFC 'é'
            1 => ('\u{4E2D}', 3usize), // '中'
            _ => ('\u{1F600}', 4usize), // '😀'
        };
        let max_reps = MAX_SURFACE_BYTES / ch_bytes;
        let pad_bytes = MAX_SURFACE_BYTES % ch_bytes;
        let mut exact = String::with_capacity(MAX_SURFACE_BYTES);
        for _ in 0..max_reps {
            exact.push(ch);
        }
        for _ in 0..pad_bytes {
            exact.push('a');
        }
        prop_assert_eq!(exact.len(), MAX_SURFACE_BYTES);

        let src = hash_label("src", seed, 0);
        let rev = hash_label("rev", seed, 1);
        let dst = hash_label("dst", seed, 2);
        let pin = if has_pin {
            Some(hash_label("pin", seed, 3))
        } else {
            None
        };

        let op_exact = NoteLinkOp::Assert {
            source: src,
            revision: rev,
            target: dst,
            surface: exact.clone(),
            pin,
        };
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(check_note_link_op(LINK_KIND, &op_exact).is_ok());

        let json = serde_json::to_string(&op_exact)
            .map_err(|err| TestCaseError::fail(format!("serialize NoteLinkOp: {err}")))?;
        let decoded: NoteLinkOp = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize NoteLinkOp: {err}")))?;
        prop_assert_eq!(decoded, op_exact);

        // One ASCII byte over MAX_SURFACE_BYTES must fail with NoteLinkError::Field.
        let mut over = exact;
        over.push('x');
        prop_assert_eq!(over.len(), MAX_SURFACE_BYTES + 1);
        let op_over = NoteLinkOp::Assert {
            source: src,
            revision: rev,
            target: dst,
            surface: over,
            pin,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &op_over),
            Err(NoteLinkError::Field(_))
        ));

        // Decomposed NFD combining mark sequence must be rejected even when short.
        let op_nfd = NoteLinkOp::Assert {
            source: src,
            revision: rev,
            target: dst,
            surface: format!("e\u{0301}-{seed}"),
            pin,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &op_nfd),
            Err(NoteLinkError::Field(_))
        ));
    }

    /// Superseded revisions' links are dropped before target/pin validation, while
    /// concurrent branch heads contribute their links side-by-side until merged.
    #[test]
    fn prop_superseded_links_dropped_and_concurrent_heads_projected(
        seed in any::<u64>(),
        branch_count in 2usize..=4,
    ) {
        let owner = [11u8; 32];
        let doc = make_doc(seed)?;
        let mut store = NoteCheckpoints::new();

        let src_id = hash_label("src-note", seed, 0);
        let dst_id = hash_label("dst-note", seed, 1);
        store
            .create(src_id, owner, doc.clone())
            .map_err(|err| TestCaseError::fail(format!("create src: {err}")))?;
        store
            .create(dst_id, owner, doc.clone())
            .map_err(|err| TestCaseError::fail(format!("create dst: {err}")))?;

        // Create concurrent child revisions branching off `src_id`, superseding `src_id`.
        let mut head_revs = Vec::with_capacity(branch_count);
        for b in 0..branch_count {
            let rev_id = hash_label("branch-rev", seed, b);
            store
                .checkpoint(src_id, rev_id, owner, doc.clone(), vec![src_id])
                .map_err(|err| TestCaseError::fail(format!("checkpoint branch {b}: {err}")))?;
            head_revs.push(rev_id);
        }

        let notes = store
            .notes()
            .map_err(|err| TestCaseError::fail(format!("store.notes: {err}")))?;

        // Link from superseded root `src_id` pointing to a nonexistent target & bogus pin
        // must be dropped before target/pin validation rather than failing projection.
        let mut links = vec![AppliedLink {
            id: hash_label("superseded-link", seed, 0),
            author: owner,
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: src_id,
                target: hash_label("nonexistent-target", seed, 99),
                surface: "stale-link".to_owned(),
                pin: Some(hash_label("nonexistent-pin", seed, 100)),
            },
        }];

        // Each concurrent head asserts one valid link to `dst_id`.
        for (b, &rev_id) in head_revs.iter().enumerate() {
            links.push(AppliedLink {
                id: hash_label("head-link", seed, b),
                author: owner,
                op: NoteLinkOp::Assert {
                    source: src_id,
                    revision: rev_id,
                    target: dst_id,
                    surface: format!("branch-{b}"),
                    pin: Some(dst_id),
                },
            });
        }

        let proj = project_links(&notes, &links)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        prop_assert_eq!(proj.edges().len(), branch_count);
        let projected_revs: HashSet<Hash> = proj.edges().iter().map(|e| e.revision).collect();
        for rev_id in &head_revs {
            prop_assert!(projected_revs.contains(rev_id));
        }
        prop_assert!(!projected_revs.contains(&src_id));
    }

    /// Verifies `RevisionNotOfSource`, `PinNotOfTarget`, and that pinning a valid
    /// superseded revision of the target note continues to project cleanly.
    #[test]
    fn prop_revision_and_pin_membership_and_pinned_superseded_target(
        seed in any::<u64>(),
    ) {
        let owner = [19u8; 32];
        let doc = make_doc(seed)?;
        let mut store = NoteCheckpoints::new();

        let src_id = hash_label("src", seed, 0);
        let dst_id = hash_label("dst", seed, 1);
        let dst_rev2 = hash_label("dst-rev2", seed, 2);

        store
            .create(src_id, owner, doc.clone())
            .map_err(|err| TestCaseError::fail(format!("create src: {err}")))?;
        store
            .create(dst_id, owner, doc.clone())
            .map_err(|err| TestCaseError::fail(format!("create dst: {err}")))?;
        // Advance target note so `dst_id` is now a superseded revision of target.
        store
            .checkpoint(dst_id, dst_rev2, owner, doc, vec![dst_id])
            .map_err(|err| TestCaseError::fail(format!("checkpoint dst: {err}")))?;
        let notes = store
            .notes()
            .map_err(|err| TestCaseError::fail(format!("store.notes: {err}")))?;

        // 1. Pinning the superseded target revision `dst_id` must succeed.
        let pinned_old = AppliedLink {
            id: hash_label("link-pinned-old", seed, 0),
            author: owner,
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: src_id,
                target: dst_id,
                surface: "pinned-v1".to_owned(),
                pin: Some(dst_id),
            },
        };
        let proj = project_links(&notes, &[pinned_old])
            .map_err(|err| TestCaseError::fail(format!("pinned superseded target: {err}")))?;
        prop_assert_eq!(proj.edges().len(), 1);
        prop_assert_eq!(proj.edges()[0].pin, Some(dst_id));

        // 2. Asserting revision belonging to `dst_id` (not `src_id`) -> RevisionNotOfSource.
        let bad_rev_link_id = hash_label("link-bad-rev", seed, 1);
        let bad_rev = AppliedLink {
            id: bad_rev_link_id,
            author: owner,
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: dst_rev2,
                target: dst_id,
                surface: "bad-rev".to_owned(),
                pin: None,
            },
        };
        prop_assert_eq!(
            project_links(&notes, &[bad_rev]),
            Err(LinkProjectionError::RevisionNotOfSource {
                link: bad_rev_link_id,
                revision: dst_rev2,
                note: src_id,
            })
        );

        // 3. Pinning a revision belonging to `src_id` (not `dst_id`) -> PinNotOfTarget.
        let bad_pin_link_id = hash_label("link-bad-pin", seed, 2);
        let bad_pin = AppliedLink {
            id: bad_pin_link_id,
            author: owner,
            op: NoteLinkOp::Assert {
                source: src_id,
                revision: src_id,
                target: dst_id,
                surface: "bad-pin".to_owned(),
                pin: Some(src_id),
            },
        };
        prop_assert_eq!(
            project_links(&notes, &[bad_pin]),
            Err(LinkProjectionError::PinNotOfTarget {
                link: bad_pin_link_id,
                pin: src_id,
                target: dst_id,
            })
        );
    }

    /// Verifies that hidden-edge cursors yield empty pages with `has_next == false`
    /// on both outgoing and backlink walks, that `backlinks_to_readable_page` walks
    /// all visible backlinks in exact projection order, and that `links_from_readable`
    /// and `backlinks_to_readable` are exact inverses.
    #[test]
    fn prop_backlink_pagination_hidden_cursor_non_leakage_and_inversion(
        seed in any::<u64>(),
        note_count in 3usize..=6,
        edge_specs in prop::collection::vec((0usize..6, 0usize..6, "[a-z]{1,6}"), 2..=18),
        visible_mask in 1u8..=254u8,
        page_limit in 1usize..=4,
    ) {
        let owner = [23u8; 32];
        let doc = make_doc(seed)?;
        let mut store = NoteCheckpoints::new();
        let mut note_ids = Vec::with_capacity(note_count);
        for i in 0..note_count {
            let nid = hash_label("vis-note", seed, i);
            store
                .create(nid, owner, doc.clone())
                .map_err(|err| TestCaseError::fail(format!("create note {i}: {err}")))?;
            note_ids.push(nid);
        }
        let notes = store
            .notes()
            .map_err(|err| TestCaseError::fail(format!("store.notes: {err}")))?;

        let mut links = Vec::with_capacity(edge_specs.len());
        for (idx, (s_i, t_i, surface)) in edge_specs.into_iter().enumerate() {
            let src = note_ids[s_i % note_count];
            let dst = note_ids[t_i % note_count];
            links.push(AppliedLink {
                id: hash_label("vis-link", seed, idx),
                author: owner,
                op: NoteLinkOp::Assert {
                    source: src,
                    revision: src,
                    target: dst,
                    surface,
                    pin: None,
                },
            });
        }

        let proj = project_links(&notes, &links)
            .map_err(|err| TestCaseError::fail(format!("project_links: {err}")))?;

        let visible: HashSet<Hash> = note_ids
            .iter()
            .enumerate()
            .filter(|(i, _)| ((visible_mask >> (i % 8)) & 1) == 1)
            .map(|(_, id)| *id)
            .collect();
        let can_read = |note: &Hash| visible.contains(note);

        // Collect all hidden edge IDs (either endpoint is not visible).
        let hidden_edge_ids: Vec<Hash> = proj
            .edges()
            .iter()
            .filter(|e| !visible.contains(&e.source) || !visible.contains(&e.target))
            .map(|e| e.id)
            .collect();

        // Exact inversion between readable outgoing links and readable backlinks.
        let mut out_pairs: HashSet<(Hash, Hash, Hash)> = HashSet::new();
        let mut back_pairs: HashSet<(Hash, Hash, Hash)> = HashSet::new();

        for &nid in &note_ids {
            let out_r = proj.links_from_readable(nid, &can_read);
            let out_v = proj.links_from_visible(nid, &visible);
            prop_assert_eq!(&out_r, &out_v);
            for e in &out_r {
                out_pairs.insert((e.source, e.target, e.id));
            }

            let back_r = proj.backlinks_to_readable(nid, &can_read);
            let back_v = proj.backlinks_to_visible(nid, &visible);
            prop_assert_eq!(&back_r, &back_v);
            for e in &back_r {
                back_pairs.insert((e.source, e.target, e.id));
            }

            // Walk all visible backlinks via `backlinks_to_readable_page`.
            let mut walked = Vec::new();
            let mut cursor = None;
            loop {
                let page = proj.backlinks_to_readable_page(nid, &can_read, page_limit, cursor);
                prop_assert!(page.edges.len() <= page_limit);
                for e in &page.edges {
                    walked.push(e.id);
                }
                if !page.has_next {
                    break;
                }
                cursor = page.edges.last().map(|e| e.id);
            }
            let expected: Vec<Hash> = back_r.iter().map(|e| e.id).collect();
            prop_assert_eq!(walked, expected);

            // Passing any real hidden edge ID as cursor must never leak or advance.
            for &hidden_id in hidden_edge_ids.iter().take(4) {
                let leak_out =
                    proj.links_from_visible_page(nid, &visible, page_limit, Some(hidden_id));
                prop_assert!(leak_out.edges.is_empty());
                prop_assert!(!leak_out.has_next);

                let leak_back =
                    proj.backlinks_to_visible_page(nid, &visible, page_limit, Some(hidden_id));
                prop_assert!(leak_back.edges.is_empty());
                prop_assert!(!leak_back.has_next);
            }
        }
        prop_assert_eq!(out_pairs, back_pairs);
    }

    /// Verifies `LinkProjection::default()` emptiness and `limit == 0` pagination
    /// safety without panicking.
    #[test]
    fn prop_default_projection_and_zero_limit_pagination_never_panic(
        seed in any::<u64>(),
    ) {
        let empty = LinkProjection::default();
        let probe = hash_label("probe", seed, 0);
        let vis: HashSet<Hash> = [probe].into_iter().collect();

        prop_assert!(empty.edges().is_empty());
        prop_assert!(empty.links_from(probe).is_empty());
        prop_assert!(empty.backlinks_to(probe).is_empty());

        let page_empty = empty.links_from_visible_page(probe, &vis, 0, None);
        prop_assert!(page_empty.edges.is_empty());
        prop_assert!(!page_empty.has_next);

        // Non-empty projection queried with limit == 0 returns empty edges safely.
        let owner = [31u8; 32];
        let doc = make_doc(seed)?;
        let mut store = NoteCheckpoints::new();
        store
            .create(probe, owner, doc)
            .map_err(|err| TestCaseError::fail(format!("create probe: {err}")))?;
        let notes = store
            .notes()
            .map_err(|err| TestCaseError::fail(format!("store.notes: {err}")))?;
        let link = AppliedLink {
            id: hash_label("self-link", seed, 1),
            author: owner,
            op: NoteLinkOp::Assert {
                source: probe,
                revision: probe,
                target: probe,
                surface: "self-ref".to_owned(),
                pin: Some(probe),
            },
        };
        let proj = project_links(&notes, &[link])
            .map_err(|err| TestCaseError::fail(format!("project_links: {err}")))?;
        let zero_page = proj.links_from_visible_page(probe, &vis, 0, None);
        prop_assert!(zero_page.edges.is_empty());
    }
}
