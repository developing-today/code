//! Property-based audit suite for `id_store::note_navigation`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-25T21:27:21Z
//! - Local timestamp: 2026-12-25T15:27:21-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-25T21:27:21Z|2026-12-25T15:27:21-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/note_navigation.rs` (Rank #01, `0f15e9a90fc8`)
//!
//! Invariants covered:
//! 1. Fork lineages create `NodeKind::Fork` nodes for each branching child,
//!    expose maximal unbranched `EditedAs` paths, and persist across merges
//!    while merge revisions themselves never become fork nodes.
//! 2. Orphan replies and cyclic reply chains on a talk page terminate and
//!    promote to root `NodeKind::Post` nodes mentioning the note rather than
//!    dropping or looping.
//! 3. Valid multi-hop talk reply chains attach every descendant reply as
//!    `NodeKind::Reply` via `EdgeKind::Contains` from the thread root,
//!    invariant to input slice ordering.
//! 4. Each `NodeKind::Actor` node's `created_at` equals the minimum receipt
//!    timestamp across all visible revisions and talk posts signed by that
//!    author.
//! 5. Duplicate active note links between the same typed endpoints (unpinned
//!    or pinned) collapse to one `EdgeKind::References` edge at the earliest
//!    receipt timestamp, while links touching hidden notes are omitted.
//! 6. Missing receipt timestamps on any visible revision, active link, or talk
//!    post return `NoteGraphError::MissingReceiptTime` with that exact event
//!    hash.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::navigation::{
    Bounds, Direction, EdgeKind, NodeId, NodeKind, Request, history_for_object, neighbors,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::{AppliedLink, NoteLinkOp, project_links};
use id_store::note_navigation::{
    NoteGraphError, TalkPostRef, project_navigation_subgraph, project_note_subgraph,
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
    DocumentRef::for_bytes("text/markdown", format!("audit-note-{label}").as_bytes())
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

proptest! {
    #[test]
    fn fork_lineages_persist_across_merge_and_partition_unbranched_paths(
        create_ts in 1u64..=1_000,
        branch_a_ts in 1u64..=1_000,
        branch_a_ext_ts in 1u64..=1_000,
        branch_b_ts in 1u64..=1_000,
        merge_ts in 1u64..=1_000,
        include_merge in any::<bool>(),
    ) {
        let mut ops = vec![
            make_create(1, 10)?,
            make_revise(2, 1, 11, vec![1])?,
            make_revise(3, 1, 11, vec![2])?,
            make_revise(4, 1, 12, vec![1])?,
        ];
        if include_merge {
            ops.push(make_revise(5, 1, 13, vec![3, 4])?);
        }

        let notes = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let mut times = BTreeMap::new();
        times.insert(hash(1), create_ts);
        times.insert(hash(2), branch_a_ts);
        times.insert(hash(3), branch_a_ext_ts);
        times.insert(hash(4), branch_b_ts);
        times.insert(hash(5), merge_ts);

        let graph = project_note_subgraph(&notes, &links, &|id| times.get(id).copied(), &|_| true)
            .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        // Both branch starts must produce Fork nodes regardless of merge presence.
        let fork_a_id = fork_node_id(hash(1), hash(2));
        let fork_b_id = fork_node_id(hash(1), hash(4));
        let Some(fork_a) = graph.node(&fork_a_id) else {
            return Err(TestCaseError::fail("missing fork A node"));
        };
        let Some(fork_b) = graph.node(&fork_b_id) else {
            return Err(TestCaseError::fail("missing fork B node"));
        };
        prop_assert_eq!(fork_a.kind, NodeKind::Fork);
        prop_assert_eq!(fork_a.created_at, branch_a_ts);
        prop_assert_eq!(fork_b.kind, NodeKind::Fork);
        prop_assert_eq!(fork_b.created_at, branch_b_ts);

        // Non-branching continuation and merge revision must NOT become fork nodes.
        prop_assert!(graph.node(&fork_node_id(hash(1), hash(3))).is_none());
        prop_assert!(graph.node(&fork_node_id(hash(1), hash(5))).is_none());

        // Fork A's EditedAs lineage contains exactly versions 2 and 3 (stops before merge 5).
        let fork_a_history = history_for_object(
            &graph,
            &Request::new(fork_a_id, 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object failed: {err:?}")))?;
        let fork_a_versions: BTreeSet<NodeId> = fork_a_history
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        prop_assert_eq!(
            fork_a_versions,
            BTreeSet::from([version_node_id(hash(2)), version_node_id(hash(3))])
        );

        // Stable note history retains every version (4 without merge, 5 with merge).
        let note_history = history_for_object(
            &graph,
            &Request::new(note_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("note history failed: {err:?}")))?;
        let expected_len = if include_merge { 5 } else { 4 };
        prop_assert_eq!(note_history.items.len(), expected_len);
    }

    #[test]
    fn orphan_self_and_cyclic_talk_replies_promote_to_root_posts(
        note_byte in 1u8..=40u8,
        base_ts in 10u64..=10_000,
    ) {
        let notes = fold_notes(&[make_create(note_byte, 1)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let note_h = hash(note_byte);
        let orphan_cid = post_cid(50);
        let missing_parent_cid = post_cid(51);
        let self_cycle_cid = post_cid(52);
        let cycle_a_cid = post_cid(53);
        let cycle_b_cid = post_cid(54);

        let talk = vec![
            TalkPostRef {
                event: hash(101),
                note: note_h,
                post_id: orphan_cid,
                parent: Some(missing_parent_cid),
                author: author(2),
            },
            TalkPostRef {
                event: hash(102),
                note: note_h,
                post_id: self_cycle_cid,
                parent: Some(self_cycle_cid),
                author: author(3),
            },
            TalkPostRef {
                event: hash(103),
                note: note_h,
                post_id: cycle_a_cid,
                parent: Some(cycle_b_cid),
                author: author(4),
            },
            TalkPostRef {
                event: hash(104),
                note: note_h,
                post_id: cycle_b_cid,
                parent: Some(cycle_a_cid),
                author: author(5),
            },
        ];

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| Some(base_ts.saturating_add(u64::from(id.as_bytes()[0]))),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_navigation_subgraph failed: {err}")))?;

        for cid in [orphan_cid, self_cycle_cid, cycle_a_cid, cycle_b_cid] {
            let tid = talk_node_id(&cid);
            let Some(node) = graph.node(&tid) else {
                return Err(TestCaseError::fail(format!("missing promoted post node {cid}")));
            };
            prop_assert_eq!(node.kind, NodeKind::Post);

            let out = neighbors(
                &graph,
                &Request::new(tid, 8)
                    .with_edge_kinds([EdgeKind::Mentions])
                    .with_direction(Direction::Out),
                &|_| true,
                &Bounds::default(),
            )
            .map_err(|err| TestCaseError::fail(format!("neighbors failed: {err:?}")))?;
            prop_assert_eq!(out.items.len(), 1);
            prop_assert_eq!(&out.items[0].node.id, &note_node_id(note_h));
        }
    }

    #[test]
    fn valid_talk_reply_chain_attaches_all_replies_to_root_regardless_of_order(
        depth in 1usize..=5usize,
        reverse_input in any::<bool>(),
        base_ts in 100u64..=5_000,
    ) {
        let notes = fold_notes(&[make_create(1, 1)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let root_cid = post_cid(20);
        let mut talk = vec![TalkPostRef {
            event: hash(20),
            note: hash(1),
            post_id: root_cid,
            parent: None,
            author: author(2),
        }];

        let mut prev_cid = root_cid;
        let mut reply_cids = Vec::new();
        for step in 1..=depth {
            let step_byte = u8::try_from(20 + step)
                .map_err(|err| TestCaseError::fail(format!("step overflow: {err}")))?;
            let cid = post_cid(step_byte);
            talk.push(TalkPostRef {
                event: hash(step_byte),
                note: hash(1),
                post_id: cid,
                parent: Some(prev_cid),
                author: author(3),
            });
            reply_cids.push(cid);
            prev_cid = cid;
        }
        if reverse_input {
            talk.reverse();
        }

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| Some(base_ts.saturating_add(u64::from(id.as_bytes()[0]))),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_navigation_subgraph failed: {err}")))?;

        let Some(root_node) = graph.node(&talk_node_id(&root_cid)) else {
            return Err(TestCaseError::fail("missing root post node"));
        };
        prop_assert_eq!(root_node.kind, NodeKind::Post);

        for cid in &reply_cids {
            let Some(reply_node) = graph.node(&talk_node_id(cid)) else {
                return Err(TestCaseError::fail("missing reply node"));
            };
            prop_assert_eq!(reply_node.kind, NodeKind::Reply);
        }

        let contained = neighbors(
            &graph,
            &Request::new(talk_node_id(&root_cid), 16)
                .with_edge_kinds([EdgeKind::Contains])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("neighbors Contains failed: {err:?}")))?;
        let contained_ids: BTreeSet<NodeId> = contained
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        let expected_ids: BTreeSet<NodeId> = reply_cids.iter().map(talk_node_id).collect();
        prop_assert_eq!(contained_ids, expected_ids);
    }

    #[test]
    fn actor_created_at_is_minimum_receipt_time_across_revisions_and_talk(
        create_ts in 1u64..=50_000,
        rev_ts in 1u64..=50_000,
        talk_ts in 1u64..=50_000,
        signer_byte in 1u8..=50u8,
    ) {
        let ops = vec![
            make_create(1, signer_byte)?,
            make_revise(2, 1, signer_byte, vec![1])?,
        ];
        let notes = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        let talk = vec![TalkPostRef {
            event: hash(3),
            note: hash(1),
            post_id: post_cid(30),
            parent: None,
            author: author(signer_byte),
        }];

        let mut times = BTreeMap::new();
        times.insert(hash(1), create_ts);
        times.insert(hash(2), rev_ts);
        times.insert(hash(3), talk_ts);

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| times.get(id).copied(),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_navigation_subgraph failed: {err}")))?;

        let expected_min = create_ts.min(rev_ts).min(talk_ts);
        let Some(actor_node) = graph.node(&actor_node_id(&author(signer_byte))) else {
            return Err(TestCaseError::fail("missing actor node"));
        };
        prop_assert_eq!(actor_node.kind, NodeKind::Actor);
        prop_assert_eq!(actor_node.created_at, expected_min);
    }

    #[test]
    fn duplicate_active_links_collapse_to_earliest_receipt_and_respect_visibility(
        ts_a in 1u64..=10_000,
        ts_b in 1u64..=10_000,
        pinned in any::<bool>(),
        target_visible in any::<bool>(),
    ) {
        let ops = vec![
            make_create(1, 1)?,
            make_create(2, 2)?,
            make_revise(3, 2, 2, vec![2])?,
        ];
        let notes = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let pin = if pinned { Some(hash(3)) } else { None };
        let link_events = vec![
            AppliedLink {
                id: hash(10),
                author: author(1),
                op: NoteLinkOp::Assert {
                    source: hash(1),
                    revision: hash(1),
                    target: hash(2),
                    surface: "first surface".to_owned(),
                    pin,
                },
            },
            AppliedLink {
                id: hash(11),
                author: author(1),
                op: NoteLinkOp::Assert {
                    source: hash(1),
                    revision: hash(1),
                    target: hash(2),
                    surface: "second surface".to_owned(),
                    pin,
                },
            },
        ];
        let links = project_links(&notes, &link_events)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let mut times = BTreeMap::new();
        times.insert(hash(1), 100);
        if target_visible {
            times.insert(hash(2), 200);
            times.insert(hash(3), 300);
            times.insert(hash(10), ts_a);
            times.insert(hash(11), ts_b);
        }

        let can_read = |id: &Hash| *id == hash(1) || (target_visible && *id == hash(2));
        let graph = project_note_subgraph(
            &notes,
            &links,
            &|id| times.get(id).copied(),
            &can_read,
        )
        .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        let refs = neighbors(
            &graph,
            &Request::new(note_node_id(hash(1)), 8)
                .with_edge_kinds([EdgeKind::References])
                .with_direction(Direction::Out),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("neighbors References failed: {err:?}")))?;

        if target_visible {
            prop_assert_eq!(refs.items.len(), 1);
            let expected_target = if pinned {
                version_node_id(hash(3))
            } else {
                note_node_id(hash(2))
            };
            prop_assert_eq!(&refs.items[0].node.id, &expected_target);
            prop_assert_eq!(refs.items[0].edge.created_at, ts_a.min(ts_b));
        } else {
            prop_assert!(refs.items.is_empty());
        }
    }

    #[test]
    fn missing_receipt_time_on_revision_link_or_talk_returns_exact_event_hash(
        missing_kind in 0u8..=2u8,
    ) {
        let ops = vec![
            make_create(1, 1)?,
            make_revise(2, 1, 1, vec![1])?,
            make_create(3, 2)?,
        ];
        let notes = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let link_events = vec![AppliedLink {
            id: hash(10),
            author: author(1),
            op: NoteLinkOp::Assert {
                source: hash(1),
                revision: hash(2),
                target: hash(3),
                surface: "ref".to_owned(),
                pin: None,
            },
        }];
        let links = project_links(&notes, &link_events)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        let talk = vec![TalkPostRef {
            event: hash(20),
            note: hash(1),
            post_id: post_cid(20),
            parent: None,
            author: author(1),
        }];

        let missing_hash = match missing_kind {
            0 => hash(2),
            1 => hash(10),
            _ => hash(20),
        };

        let result = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| if *id == missing_hash { None } else { Some(500) },
            &|_| true,
        );
        prop_assert!(matches!(&result, Err(NoteGraphError::MissingReceiptTime(h)) if *h == missing_hash), "expected MissingReceiptTime");
    }
}
