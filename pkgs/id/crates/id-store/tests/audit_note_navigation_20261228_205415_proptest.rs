//! Property-based audit suite for `id_store::note_navigation`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime exposes only the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T20:54:15Z
//! - Local timestamp: 2026-12-28T14:54:15-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T20:54:15Z|2026-12-28T14:54:15-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/note_navigation.rs` (Rank #02, `01fd848553c3`)
//!
//! Invariants covered:
//! 1. `project_note_subgraph` produces the same node count, node metadata,
//!    history pages, and backlinks as `project_navigation_subgraph` with an
//!    empty talk slice.
//! 2. `receipt_at` is cached once per visible event (even for stateful
//!    closures) and is never invoked for hidden notes, hidden-endpoint links,
//!    or talk posts attached to hidden notes.
//! 3. Linear non-branching revision chains produce zero `NodeKind::Fork` nodes
//!    and retain every revision in `history_for_object`.
//! 4. `backlinks` distinguishes unpinned note targets from pinned version
//!    targets and omits all reference edges when either endpoint is hidden.
//! 5. `threads_for_object` orders root talk posts by `(created_at, id)` on the
//!    note, resolves nested replies back to their thread root, and omits all
//!    talk nodes when the parent note is hidden.
//! 6. Duplicate talk carriers for the same `(note, post_id)` deterministically
//!    select the lowest event ID regardless of slice order and never query
//!    `receipt_at` for the discarded duplicate carrier.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::navigation::{
    Bounds, Direction, EdgeKind, NodeId, NodeKind, Request, backlinks, history_for_object,
    neighbors, threads_for_object,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::{AppliedLink, NoteLinkOp, project_links};
use id_store::note_navigation::{
    TalkPostRef, project_navigation_subgraph, project_note_subgraph,
};
use id_store::notes::{AppliedNote, NoteOp, fold_notes};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn post_cid(byte: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [byte; 32])
}

fn note_node_id(id: Hash) -> NodeId {
    NodeId::new(id.to_hex())
}

fn version_node_id(id: Hash) -> NodeId {
    NodeId::new(format!("version:{}", id.to_hex()))
}

fn fork_node_id(note: Hash, start: Hash) -> NodeId {
    NodeId::new(format!("fork:{}:{}", note.to_hex(), start.to_hex()))
}

fn actor_node_id(key: &AuthorKey) -> NodeId {
    NodeId::new(format!("actor:{}", hex::encode(key)))
}

fn talk_node_id(id: &ContentId) -> NodeId {
    NodeId::new(format!("talk:{id}"))
}

fn make_doc(label: u8) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", format!("nav-audit-{label}").as_bytes())
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err}")))
}

fn make_create(id: u8, signer: u8) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash(id),
        author: author(signer),
        op: NoteOp::Create {
            content: make_doc(id)?,
        },
    })
}

fn make_revise(
    id: u8,
    note: u8,
    signer: u8,
    parents: Vec<u8>,
) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash(id),
        author: author(signer),
        op: NoteOp::Revise {
            note: hash(note),
            content: make_doc(id)?,
            parents: parents.into_iter().map(hash).collect(),
            proposal: None,
        },
    })
}

fn make_link(id: u8, source: u8, revision: u8, target: u8, pin: Option<u8>) -> AppliedLink {
    AppliedLink {
        id: hash(id),
        author: author(1),
        op: NoteLinkOp::Assert {
            source: hash(source),
            revision: hash(revision),
            target: hash(target),
            surface: "link-target".to_owned(),
            pin: pin.map(hash),
        },
    }
}

proptest! {
    #[test]
    fn project_note_subgraph_matches_empty_talk_navigation_subgraph(
        t_note_a in 1u64..=1_000,
        t_rev_a in 1u64..=1_000,
        t_note_b in 1u64..=1_000,
        t_link_unpinned in 1u64..=1_000,
        t_link_pinned in 1u64..=1_000,
        allow_b in any::<bool>(),
    ) {
        let notes = fold_notes(&[
            make_create(1, 10)?,
            make_revise(2, 1, 11, vec![1])?,
            make_create(10, 12)?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(
            &notes,
            &[
                make_link(20, 1, 2, 10, None),
                make_link(21, 1, 2, 10, Some(10)),
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let times = BTreeMap::from([
            (hash(1), t_note_a),
            (hash(2), t_rev_a),
            (hash(10), t_note_b),
            (hash(20), t_link_unpinned),
            (hash(21), t_link_pinned),
        ]);
        let receipt_at = |id: &Hash| times.get(id).copied();
        let can_read = |id: &Hash| *id == hash(1) || (allow_b && *id == hash(10));

        let note_only = project_note_subgraph(&notes, &links, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;
        let nav_empty = project_navigation_subgraph(&notes, &links, &[], &receipt_at, &can_read)
            .map_err(|err| {
                TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
            })?;

        prop_assert_eq!(note_only.node_count(), nav_empty.node_count());

        for check_id in [
            note_node_id(hash(1)),
            version_node_id(hash(1)),
            version_node_id(hash(2)),
            note_node_id(hash(10)),
            version_node_id(hash(10)),
            actor_node_id(&author(10)),
            actor_node_id(&author(11)),
            actor_node_id(&author(12)),
        ] {
            prop_assert_eq!(note_only.node(&check_id), nav_empty.node(&check_id));
        }

        let hist_a = history_for_object(
            &note_only,
            &Request::new(note_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object failed: {err:?}")))?;
        let hist_b = history_for_object(
            &nav_empty,
            &Request::new(note_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object failed: {err:?}")))?;
        prop_assert_eq!(hist_a, hist_b);

        if allow_b {
            let bl_a = backlinks(
                &note_only,
                &Request::new(note_node_id(hash(10)), 16),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("backlinks failed: {err:?}")))?;
            let bl_b = backlinks(
                &nav_empty,
                &Request::new(note_node_id(hash(10)), 16),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("backlinks failed: {err:?}")))?;
            prop_assert_eq!(bl_a, bl_b);
        }
    }

    #[test]
    fn receipt_at_is_cached_once_per_visible_event_and_skips_hidden_events(
        t_vis_note in 1u64..=500,
        t_vis_rev in 1u64..=500,
        t_vis_talk in 1u64..=500,
        t_hid_note in 1u64..=500,
        t_hid_link in 1u64..=500,
        t_hid_talk in 1u64..=500,
    ) {
        let notes = fold_notes(&[
            make_create(1, 10)?,
            make_revise(2, 1, 11, vec![1])?,
            make_create(10, 12)?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[make_link(20, 1, 2, 10, None)])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        let talk = vec![
            TalkPostRef {
                event: hash(30),
                note: hash(1),
                post_id: post_cid(30),
                parent: None,
                author: author(13),
            },
            TalkPostRef {
                event: hash(31),
                note: hash(10),
                post_id: post_cid(31),
                parent: None,
                author: author(14),
            },
        ];

        let times = BTreeMap::from([
            (hash(1), t_vis_note),
            (hash(2), t_vis_rev),
            (hash(10), t_hid_note),
            (hash(20), t_hid_link),
            (hash(30), t_vis_talk),
            (hash(31), t_hid_talk),
        ]);
        let calls = RefCell::new(BTreeMap::<Hash, u64>::new());
        let receipt_at = |id: &Hash| {
            let mut counts = calls.borrow_mut();
            let entry = counts.entry(*id).or_insert(0);
            *entry = entry.saturating_add(1);
            let call_index = entry.saturating_sub(1);
            times
                .get(id)
                .copied()
                .map(|base| base.saturating_add(call_index.saturating_mul(10_000)))
        };

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &receipt_at,
            &|id| *id == hash(1),
        )
        .map_err(|err| {
            TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
        })?;

        let counts = calls.borrow();
        // Each visible event is queried exactly once.
        prop_assert_eq!(counts.get(&hash(1)).copied(), Some(1));
        prop_assert_eq!(counts.get(&hash(2)).copied(), Some(1));
        prop_assert_eq!(counts.get(&hash(30)).copied(), Some(1));

        // Hidden note, link touching hidden note, and talk post on hidden note are never queried.
        prop_assert!(!counts.contains_key(&hash(10)));
        prop_assert!(!counts.contains_key(&hash(20)));
        prop_assert!(!counts.contains_key(&hash(31)));

        // Note and initial version share the cached first-call timestamp.
        let Some(note_node) = graph.node(&note_node_id(hash(1))) else {
            return Err(TestCaseError::fail("missing visible note node"));
        };
        let Some(ver_node) = graph.node(&version_node_id(hash(1))) else {
            return Err(TestCaseError::fail("missing visible initial version node"));
        };
        prop_assert_eq!(note_node.created_at, t_vis_note);
        prop_assert_eq!(ver_node.created_at, t_vis_note);
        prop_assert!(graph.node(&note_node_id(hash(10))).is_none());
        prop_assert!(graph.node(&talk_node_id(&post_cid(31))).is_none());
    }

    #[test]
    fn linear_revision_chain_produces_no_fork_nodes_and_preserves_history(
        extra_revisions in 0usize..=5usize,
        base_ts in 10u64..=5_000,
    ) {
        let mut ops = vec![make_create(1, 10)?];
        let mut times = BTreeMap::from([(hash(1), base_ts)]);
        let mut expected_versions = BTreeSet::from([version_node_id(hash(1))]);

        for step in 1..=extra_revisions {
            let rev_byte = u8::try_from(1 + step)
                .map_err(|err| TestCaseError::fail(format!("rev_byte overflow: {err}")))?;
            let parent_byte = u8::try_from(step)
                .map_err(|err| TestCaseError::fail(format!("parent_byte overflow: {err}")))?;
            ops.push(make_revise(rev_byte, 1, 10, vec![parent_byte])?);
            times.insert(hash(rev_byte), base_ts.saturating_add(u64::from(rev_byte)));
            expected_versions.insert(version_node_id(hash(rev_byte)));
        }

        let notes = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let graph = project_note_subgraph(
            &notes,
            &links,
            &|id| times.get(id).copied(),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        // 1 Note + (1 + extra_revisions) Versions + 1 Actor = 3 + extra_revisions.
        prop_assert_eq!(graph.node_count(), 3 + extra_revisions);

        for step in 0..=extra_revisions {
            let rev_byte = u8::try_from(1 + step)
                .map_err(|err| TestCaseError::fail(format!("fork check overflow: {err}")))?;
            prop_assert!(graph.node(&fork_node_id(hash(1), hash(rev_byte))).is_none());
        }

        let history = history_for_object(
            &graph,
            &Request::new(note_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object failed: {err:?}")))?;
        let actual_versions: BTreeSet<NodeId> = history
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        prop_assert_eq!(actual_versions, expected_versions);
    }

    #[test]
    fn backlinks_distinguish_unpinned_note_and_pinned_version_targets(
        t_unpinned in 1u64..=1_000,
        t_pinned in 1u64..=1_000,
        can_read_source in any::<bool>(),
        can_read_target in any::<bool>(),
    ) {
        let notes = fold_notes(&[
            make_create(1, 10)?,
            make_revise(2, 1, 10, vec![1])?,
            make_create(10, 11)?,
            make_revise(11, 10, 11, vec![10])?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(
            &notes,
            &[
                make_link(20, 1, 2, 10, None),
                make_link(21, 1, 2, 10, Some(11)),
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let times = BTreeMap::from([
            (hash(1), 10),
            (hash(2), 20),
            (hash(10), 15),
            (hash(11), 25),
            (hash(20), t_unpinned),
            (hash(21), t_pinned),
        ]);
        let can_read = |id: &Hash| {
            (*id == hash(1) && can_read_source) || (*id == hash(10) && can_read_target)
        };

        let graph = project_note_subgraph(
            &notes,
            &links,
            &|id| times.get(id).copied(),
            &can_read,
        )
        .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        if can_read_source && can_read_target {
            let note_bl = backlinks(
                &graph,
                &Request::new(note_node_id(hash(10)), 10),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("note backlinks failed: {err:?}")))?;
            prop_assert_eq!(note_bl.items.len(), 1);
            prop_assert_eq!(note_bl.items[0].edge.kind, EdgeKind::References);
            prop_assert_eq!(note_bl.items[0].edge.created_at, t_unpinned);
            prop_assert_eq!(&note_bl.items[0].node.id, &note_node_id(hash(1)));

            let pin_bl = backlinks(
                &graph,
                &Request::new(version_node_id(hash(11)), 10),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("pinned backlinks failed: {err:?}")))?;
            prop_assert_eq!(pin_bl.items.len(), 1);
            prop_assert_eq!(pin_bl.items[0].edge.kind, EdgeKind::References);
            prop_assert_eq!(pin_bl.items[0].edge.created_at, t_pinned);
            prop_assert_eq!(&pin_bl.items[0].node.id, &note_node_id(hash(1)));

            // Unpinned revision 10 receives zero backlinks.
            let other_ver_bl = backlinks(
                &graph,
                &Request::new(version_node_id(hash(10)), 10),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("other ver backlinks failed: {err:?}")))?;
            prop_assert!(other_ver_bl.items.is_empty());
        } else if can_read_target {
            let note_bl = backlinks(
                &graph,
                &Request::new(note_node_id(hash(10)), 10),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("hidden-src backlinks failed: {err:?}")))?;
            prop_assert!(note_bl.items.is_empty());
        } else {
            prop_assert!(graph.node(&note_node_id(hash(10))).is_none());
        }
    }

    #[test]
    fn threads_for_object_orders_root_posts_and_resolves_reply_roots(
        t1 in 1u64..=1_000,
        t2 in 1u64..=1_000,
        t3 in 1u64..=1_000,
        t_reply in 1u64..=1_000,
        readable in any::<bool>(),
    ) {
        let notes = fold_notes(&[make_create(1, 10)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let r1 = post_cid(41);
        let r2 = post_cid(42);
        let r3 = post_cid(43);
        let rep = post_cid(44);

        let talk = vec![
            TalkPostRef {
                event: hash(41),
                note: hash(1),
                post_id: r1,
                parent: None,
                author: author(21),
            },
            TalkPostRef {
                event: hash(42),
                note: hash(1),
                post_id: r2,
                parent: None,
                author: author(22),
            },
            TalkPostRef {
                event: hash(43),
                note: hash(1),
                post_id: r3,
                parent: None,
                author: author(23),
            },
            TalkPostRef {
                event: hash(44),
                note: hash(1),
                post_id: rep,
                parent: Some(r1),
                author: author(24),
            },
        ];

        let times = BTreeMap::from([
            (hash(1), 5),
            (hash(41), t1),
            (hash(42), t2),
            (hash(43), t3),
            (hash(44), t_reply),
        ]);

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| times.get(id).copied(),
            &|_| readable,
        )
        .map_err(|err| {
            TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
        })?;

        if !readable {
            prop_assert_eq!(graph.node_count(), 0);
            return Ok(());
        }

        let note_threads = threads_for_object(
            &graph,
            &Request::new(note_node_id(hash(1)), 10),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("note threads failed: {err:?}")))?;

        let mut expected = vec![
            (t1, talk_node_id(&r1)),
            (t2, talk_node_id(&r2)),
            (t3, talk_node_id(&r3)),
        ];
        expected.sort();
        let expected_ids: Vec<NodeId> = expected.into_iter().map(|(_, id)| id).collect();
        let actual_ids: Vec<NodeId> = note_threads
            .items
            .iter()
            .map(|node| node.id.clone())
            .collect();
        prop_assert_eq!(actual_ids, expected_ids);

        let reply_threads = threads_for_object(
            &graph,
            &Request::new(talk_node_id(&rep), 10),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("reply threads failed: {err:?}")))?;
        prop_assert_eq!(reply_threads.items.len(), 1);
        prop_assert_eq!(&reply_threads.items[0].id, &talk_node_id(&r1));
    }

    #[test]
    fn duplicate_talk_carrier_picks_lowest_event_id_regardless_of_order(
        lo_byte in 10u8..=80u8,
        delta in 1u8..=80u8,
        t_lo in 1u64..=1_000,
        t_hi in 1_001u64..=2_000,
        reverse_input in any::<bool>(),
    ) {
        let hi_byte = lo_byte.saturating_add(delta);
        prop_assume!(lo_byte < hi_byte);

        let notes = fold_notes(&[make_create(1, 10)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let shared_cid = post_cid(90);
        let lo_post = TalkPostRef {
            event: hash(lo_byte),
            note: hash(1),
            post_id: shared_cid,
            parent: None,
            author: author(31),
        };
        let hi_post = TalkPostRef {
            event: hash(hi_byte),
            note: hash(1),
            post_id: shared_cid,
            parent: None,
            author: author(32),
        };
        let talk = if reverse_input {
            vec![hi_post, lo_post]
        } else {
            vec![lo_post, hi_post]
        };

        let times = BTreeMap::from([
            (hash(1), 5),
            (hash(lo_byte), t_lo),
            (hash(hi_byte), t_hi),
        ]);
        let queried = RefCell::new(BTreeSet::<Hash>::new());
        let receipt_at = |id: &Hash| {
            queried.borrow_mut().insert(*id);
            times.get(id).copied()
        };

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &receipt_at,
            &|_| true,
        )
        .map_err(|err| {
            TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
        })?;

        let tid = talk_node_id(&shared_cid);
        let Some(node) = graph.node(&tid) else {
            return Err(TestCaseError::fail("missing deduplicated talk node"));
        };
        prop_assert_eq!(node.kind, NodeKind::Post);
        prop_assert_eq!(node.created_at, t_lo);

        // Only the winning carrier's author is attached to the post.
        let authors = neighbors(
            &graph,
            &Request::new(tid, 8)
                .with_edge_kinds([EdgeKind::AuthoredBy])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("authors neighbors failed: {err:?}")))?;
        prop_assert_eq!(authors.items.len(), 1);
        prop_assert_eq!(&authors.items[0].node.id, &actor_node_id(&author(31)));
        prop_assert!(graph.node(&actor_node_id(&author(32))).is_none());

        // Discarded higher event ID is never resolved via receipt_at.
        let seen = queried.borrow();
        prop_assert!(seen.contains(&hash(lo_byte)));
        prop_assert!(!seen.contains(&hash(hi_byte)));
    }
}
