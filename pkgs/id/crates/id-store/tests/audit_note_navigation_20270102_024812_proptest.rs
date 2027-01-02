//! Property-based audit suite for `id_store::note_navigation`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime exposes only the generic name `Gemini`)
//! - UTC timestamp: 2027-01-02T02:48:12Z
//! - Local timestamp: 2027-01-01T20:48:12-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2027-01-02T02:48:12Z|2027-01-01T20:48:12-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/note_navigation.rs` (Rank #01, `50c6ece16d76`)
//!
//! Invariants covered:
//! 1. Branching revisions produce `NodeKind::Fork` nodes for each branch start
//!    with `EdgeKind::ForkedFrom` targeting the source version, `EditedAs`
//!    stopping before a merge revision, no fork node on the merge revision
//!    itself, and historical forks preserved after a merge (#5833 §3.3–4).
//! 2. Orphan and cyclic `TalkPostRef` parent chains promote cleanly to root
//!    `NodeKind::Post` threads on the note without dropping posts or looping
//!    infinitely (#5834).
//! 3. `project_navigation_subgraph` fails closed with
//!    `NoteGraphError::MissingReceiptTime(event)` when any visible note,
//!    revision, visible-endpoint link, or visible talk post lacks a durable
//!    first-receipt timestamp (#7612).
//! 4. Multiple active `NoteLinkOp::Assert` links between the same typed
//!    endpoints collapse to a single `EdgeKind::References` edge carrying the
//!    earliest receipt timestamp regardless of input link order.
//! 5. Every projected `NodeKind::Actor` node carries `created_at` equal to the
//!    minimum receipt timestamp across all visible revisions and talk posts
//!    signed by that author, ignoring hidden notes and hidden talk posts.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::navigation::{
    Bounds, EdgeKind, NodeId, NodeKind, Request, backlinks, history_for_object, threads_for_object,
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
    DocumentRef::for_bytes(
        "text/markdown",
        format!("nav-audit-024812-{label}").as_bytes(),
    )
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

fn make_link_with_surface(
    id: u8,
    source: u8,
    revision: u8,
    target: u8,
    surface: &str,
    pin: Option<u8>,
) -> AppliedLink {
    AppliedLink {
        id: hash(id),
        author: author(1),
        op: NoteLinkOp::Assert {
            source: hash(source),
            revision: hash(revision),
            target: hash(target),
            surface: surface.to_owned(),
            pin: pin.map(hash),
        },
    }
}

proptest! {
    #[test]
    fn fork_and_merge_lineages_preserve_fork_nodes_and_stop_before_merge(
        t_root in 1u64..=1_000,
        t_a1 in 1u64..=1_000,
        t_a2 in 1u64..=1_000,
        t_b1 in 1u64..=1_000,
        t_merge in 1u64..=1_000,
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

        let times = BTreeMap::from([
            (hash(1), t_root),
            (hash(2), t_a1),
            (hash(3), t_a2),
            (hash(4), t_b1),
            (hash(5), t_merge),
        ]);

        let graph = project_note_subgraph(
            &notes,
            &links,
            &|id| times.get(id).copied(),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        let fork_a = fork_node_id(hash(1), hash(2));
        let fork_b = fork_node_id(hash(1), hash(4));

        let Some(fork_a_node) = graph.node(&fork_a) else {
            return Err(TestCaseError::fail("missing fork node for branch A"));
        };
        let Some(fork_b_node) = graph.node(&fork_b) else {
            return Err(TestCaseError::fail("missing fork node for branch B"));
        };
        prop_assert_eq!(fork_a_node.kind, NodeKind::Fork);
        prop_assert_eq!(fork_a_node.created_at, t_a1);
        prop_assert_eq!(fork_b_node.kind, NodeKind::Fork);
        prop_assert_eq!(fork_b_node.created_at, t_b1);

        // Root, linear continuation, and merge revisions are never fork nodes.
        prop_assert!(graph.node(&fork_node_id(hash(1), hash(1))).is_none());
        prop_assert!(graph.node(&fork_node_id(hash(1), hash(3))).is_none());
        prop_assert!(graph.node(&fork_node_id(hash(1), hash(5))).is_none());

        // Each fork's history covers only its unbranched path, stopping before merge.
        let hist_a = history_for_object(
            &graph,
            &Request::new(fork_a.clone(), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("fork A history failed: {err:?}")))?;
        let hist_a_ids: BTreeSet<NodeId> = hist_a
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        prop_assert_eq!(
            hist_a_ids,
            BTreeSet::from([version_node_id(hash(2)), version_node_id(hash(3))])
        );

        let hist_b = history_for_object(
            &graph,
            &Request::new(fork_b.clone(), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("fork B history failed: {err:?}")))?;
        let hist_b_ids: BTreeSet<NodeId> = hist_b
            .items
            .iter()
            .map(|step| step.node.id.clone())
            .collect();
        prop_assert_eq!(hist_b_ids, BTreeSet::from([version_node_id(hash(4))]));

        // Walking the source version's history discovers both historical forks.
        let src_hist = history_for_object(
            &graph,
            &Request::new(version_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("source version history failed: {err:?}")))?;
        let src_fork_ids: BTreeSet<NodeId> = src_hist
            .items
            .iter()
            .filter(|step| step.edge.kind == EdgeKind::ForkedFrom)
            .map(|step| step.node.id.clone())
            .collect();
        prop_assert_eq!(src_fork_ids, BTreeSet::from([fork_a, fork_b]));
    }

    #[test]
    fn orphan_and_cyclic_talk_posts_promote_to_root_posts_without_dropping(
        t_orphan in 1u64..=1_000,
        t_cyc_a in 1u64..=1_000,
        t_cyc_b in 1u64..=1_000,
    ) {
        let notes = fold_notes(&[make_create(1, 10)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let missing_parent = post_cid(99);
        let orphan_cid = post_cid(51);
        let cyc_a = post_cid(52);
        let cyc_b = post_cid(53);

        let talk = vec![
            TalkPostRef {
                event: hash(51),
                note: hash(1),
                post_id: orphan_cid,
                parent: Some(missing_parent),
                author: author(21),
            },
            TalkPostRef {
                event: hash(52),
                note: hash(1),
                post_id: cyc_a,
                parent: Some(cyc_b),
                author: author(22),
            },
            TalkPostRef {
                event: hash(53),
                note: hash(1),
                post_id: cyc_b,
                parent: Some(cyc_a),
                author: author(23),
            },
        ];

        let times = BTreeMap::from([
            (hash(1), 5),
            (hash(51), t_orphan),
            (hash(52), t_cyc_a),
            (hash(53), t_cyc_b),
        ]);

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| times.get(id).copied(),
            &|_| true,
        )
        .map_err(|err| {
            TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
        })?;

        for cid in [orphan_cid, cyc_a, cyc_b] {
            let Some(node) = graph.node(&talk_node_id(&cid)) else {
                return Err(TestCaseError::fail("promoted talk post missing from graph"));
            };
            prop_assert_eq!(node.kind, NodeKind::Post);
        }

        let threads = threads_for_object(
            &graph,
            &Request::new(note_node_id(hash(1)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("threads_for_object failed: {err:?}")))?;

        let mut expected = vec![
            (t_orphan, talk_node_id(&orphan_cid)),
            (t_cyc_a, talk_node_id(&cyc_a)),
            (t_cyc_b, talk_node_id(&cyc_b)),
        ];
        expected.sort();
        let expected_ids: Vec<NodeId> = expected.into_iter().map(|(_, id)| id).collect();
        let actual_ids: Vec<NodeId> = threads.items.iter().map(|node| node.id.clone()).collect();
        prop_assert_eq!(actual_ids, expected_ids);
    }

    #[test]
    fn missing_receipt_time_fails_closed_for_each_visible_event_kind(
        missing_kind in 0u8..4u8,
        base_ts in 10u64..=1_000,
    ) {
        let notes = fold_notes(&[
            make_create(1, 10)?,
            make_revise(2, 1, 11, vec![1])?,
            make_create(10, 12)?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(
            &notes,
            &[make_link_with_surface(20, 1, 2, 10, "ref-target", None)],
        )
        .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;
        let talk = vec![TalkPostRef {
            event: hash(30),
            note: hash(1),
            post_id: post_cid(30),
            parent: None,
            author: author(13),
        }];

        let missing_hash = match missing_kind {
            0 => hash(1),
            1 => hash(2),
            2 => hash(20),
            _ => hash(30),
        };

        let mut times = BTreeMap::from([
            (hash(1), base_ts),
            (hash(2), base_ts.saturating_add(1)),
            (hash(10), base_ts.saturating_add(2)),
            (hash(20), base_ts.saturating_add(3)),
            (hash(30), base_ts.saturating_add(4)),
        ]);
        times.remove(&missing_hash);

        let result = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| times.get(id).copied(),
            &|_| true,
        );
        // `NavGraph` has no `PartialEq`, so compare the error side only;
        // `Some(..)` still proves the projection failed closed.
        prop_assert_eq!(
            result.err(),
            Some(NoteGraphError::MissingReceiptTime(missing_hash))
        );
    }

    #[test]
    fn duplicate_active_links_collapse_to_single_edge_with_earliest_receipt_time(
        t_first in 1u64..=1_000,
        t_second in 1u64..=1_000,
        reverse_order in any::<bool>(),
    ) {
        let notes = fold_notes(&[make_create(1, 10)?, make_create(10, 11)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;

        let link_a = make_link_with_surface(20, 1, 1, 10, "ref-alpha", None);
        let link_b = make_link_with_surface(21, 1, 1, 10, "ref-beta", None);
        let link_ops = if reverse_order {
            vec![link_b, link_a]
        } else {
            vec![link_a, link_b]
        };

        let links = project_links(&notes, &link_ops)
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let times = BTreeMap::from([
            (hash(1), 5),
            (hash(10), 6),
            (hash(20), t_first),
            (hash(21), t_second),
        ]);

        let graph = project_note_subgraph(
            &notes,
            &links,
            &|id| times.get(id).copied(),
            &|_| true,
        )
        .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        let bl = backlinks(
            &graph,
            &Request::new(note_node_id(hash(10)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("backlinks failed: {err:?}")))?;

        prop_assert_eq!(bl.items.len(), 1);
        prop_assert_eq!(bl.items[0].edge.kind, EdgeKind::References);
        prop_assert_eq!(bl.items[0].edge.created_at, t_first.min(t_second));
        prop_assert_eq!(&bl.items[0].node.id, &note_node_id(hash(1)));
    }

    #[test]
    fn actor_created_at_equals_min_visible_revision_and_talk_timestamp(
        t_vis_create in 10u64..=1_000,
        t_vis_rev in 10u64..=1_000,
        t_vis_talk in 10u64..=1_000,
        t_hidden_create in 1u64..=9,
        t_hidden_talk in 1u64..=9,
    ) {
        let notes = fold_notes(&[
            make_create(1, 77)?,
            make_revise(2, 1, 77, vec![1])?,
            make_create(10, 77)?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err}")))?;

        let talk = vec![
            TalkPostRef {
                event: hash(30),
                note: hash(1),
                post_id: post_cid(30),
                parent: None,
                author: author(77),
            },
            TalkPostRef {
                event: hash(31),
                note: hash(10),
                post_id: post_cid(31),
                parent: None,
                author: author(77),
            },
        ];

        let times = BTreeMap::from([
            (hash(1), t_vis_create),
            (hash(2), t_vis_rev),
            (hash(10), t_hidden_create),
            (hash(30), t_vis_talk),
            (hash(31), t_hidden_talk),
        ]);

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| times.get(id).copied(),
            &|id| *id == hash(1),
        )
        .map_err(|err| {
            TestCaseError::fail(format!("project_navigation_subgraph failed: {err}"))
        })?;

        let Some(actor_node) = graph.node(&actor_node_id(&author(77))) else {
            return Err(TestCaseError::fail("missing actor node for visible signer"));
        };
        prop_assert_eq!(actor_node.kind, NodeKind::Actor);
        prop_assert_eq!(
            actor_node.created_at,
            t_vis_create.min(t_vis_rev).min(t_vis_talk)
        );
    }
}
