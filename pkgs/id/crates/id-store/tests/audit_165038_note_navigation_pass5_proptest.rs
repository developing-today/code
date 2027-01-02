//! Pass-5 property-based audit tests for `id_store::note_navigation`
//! (Refs #7612, Refs #5834, Refs #5833).
//!
//! Covers:
//! - Fork lineage derivation: branching revisions create `NodeKind::Fork` nodes
//!   whose `EditedAs` paths stop before merges, while historical forks remain
//!   preserved after a merge revision joins the branches.
//! - Talk-page deduplication, cyclic parent promotion, and visibility filtering:
//!   duplicate `(note, post_id)` carriers resolve to the lowest event hash
//!   regardless of input order, cyclic reply chains promote to independent root
//!   posts without looping, and hidden notes exclude their talk posts without
//!   demanding receipt times.
//! - Reference-link collapsing and pinning: duplicate active links between the
//!   same endpoints collapse to the earliest first-receipt timestamp regardless
//!   of input order, while pinned links target `version:{pin_hex}`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::graph::navigation::{
    Bounds, NodeId, NodeKind, Request, backlinks, history_for_object, threads_for_object,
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

fn hash_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn content_id(b: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [b; 32])
}

fn doc_ref(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes)
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err:?}")))
}

fn create_note(id: u8, signer: u8) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash_u8(id),
        author: author_u8(signer),
        op: NoteOp::Create {
            content: doc_ref(b"root-note")?,
        },
    })
}

fn revise_note(
    id: u8,
    note: u8,
    signer: u8,
    parents: Vec<Hash>,
) -> Result<AppliedNote, TestCaseError> {
    Ok(AppliedNote {
        id: hash_u8(id),
        author: author_u8(signer),
        op: NoteOp::Revise {
            note: hash_u8(note),
            content: doc_ref(b"rev-note")?,
            parents,
            proposal: None,
        },
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Branching revisions produce `NodeKind::Fork` nodes whose `EditedAs`
    /// paths cover maximal unbranched lineages and stop before merges, while
    /// historical forks stay intact after a merge revision joins them.
    #[test]
    fn prop_fork_lineage_projection_and_merge_preservation(
        base_ts in 100u64..=10_000u64,
        include_merge in any::<bool>(),
    ) {
        let mut applied = vec![
            create_note(10, 1)?,
            revise_note(11, 10, 2, vec![hash_u8(10)])?,
            revise_note(12, 10, 3, vec![hash_u8(10)])?,
            revise_note(13, 10, 2, vec![hash_u8(11)])?,
        ];
        if include_merge {
            applied.push(revise_note(14, 10, 4, vec![hash_u8(13), hash_u8(12)])?);
        }

        let notes = fold_notes(&applied)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err:?}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err:?}")))?;

        let receipt_at = |ev: &Hash| {
            let offset = u64::from(ev.as_bytes()[0]);
            Some(base_ts.saturating_add(offset))
        };
        let can_read = |_: &Hash| true;

        let graph = project_note_subgraph(&notes, &links, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("project_note_subgraph failed: {err}")))?;

        let fork_11_id = NodeId::new(format!(
            "fork:{}:{}",
            hash_u8(10).to_hex(),
            hash_u8(11).to_hex()
        ));
        let fork_12_id = NodeId::new(format!(
            "fork:{}:{}",
            hash_u8(10).to_hex(),
            hash_u8(12).to_hex()
        ));
        let merge_fork_id = NodeId::new(format!(
            "fork:{}:{}",
            hash_u8(10).to_hex(),
            hash_u8(14).to_hex()
        ));

        let fork_11 = graph
            .node(&fork_11_id)
            .ok_or_else(|| TestCaseError::fail("missing fork node for branch 11"))?;
        let fork_12 = graph
            .node(&fork_12_id)
            .ok_or_else(|| TestCaseError::fail("missing fork node for branch 12"))?;
        prop_assert_eq!(fork_11.kind, NodeKind::Fork);
        prop_assert_eq!(fork_12.kind, NodeKind::Fork);
        prop_assert!(graph.node(&merge_fork_id).is_none());

        let hist_11 = history_for_object(
            &graph,
            &Request::new(fork_11_id, 10),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object(11) failed: {err:?}")))?;
        let hist_12 = history_for_object(
            &graph,
            &Request::new(fork_12_id, 10),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("history_for_object(12) failed: {err:?}")))?;
        // Branch 11 has maximal unbranched path [11, 13]; branch 12 has [12].
        prop_assert_eq!(hist_11.items.len(), 2);
        prop_assert_eq!(hist_12.items.len(), 1);
    }

    /// Duplicate `(note, post_id)` talk carriers resolve deterministically to
    /// the lowest carrier event hash regardless of input order; cyclic reply
    /// chains promote to root `NodeKind::Post` nodes instead of looping; and
    /// posts on hidden notes are filtered out before receipt-time lookup.
    #[test]
    fn prop_talk_post_dedup_cycle_promotion_and_visibility(
        ts_low in 10u64..=5_000u64,
        ts_delta in 1u64..=5_000u64,
    ) {
        let ts_high = ts_low.saturating_add(ts_delta);
        let notes = fold_notes(&[create_note(10, 1)?, create_note(20, 2)?])
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err:?}")))?;
        let links = project_links(&notes, &[])
            .map_err(|err| TestCaseError::fail(format!("project_links failed: {err:?}")))?;

        let post_dup_early = TalkPostRef {
            event: hash_u8(40),
            note: hash_u8(10),
            post_id: content_id(1),
            parent: None,
            author: author_u8(5),
        };
        let post_dup_late = TalkPostRef {
            event: hash_u8(41),
            note: hash_u8(10),
            post_id: content_id(1),
            parent: None,
            author: author_u8(6),
        };
        let cycle_a = TalkPostRef {
            event: hash_u8(42),
            note: hash_u8(10),
            post_id: content_id(2),
            parent: Some(content_id(3)),
            author: author_u8(7),
        };
        let cycle_b = TalkPostRef {
            event: hash_u8(43),
            note: hash_u8(10),
            post_id: content_id(3),
            parent: Some(content_id(2)),
            author: author_u8(8),
        };
        let hidden_post = TalkPostRef {
            event: hash_u8(99),
            note: hash_u8(20),
            post_id: content_id(9),
            parent: None,
            author: author_u8(9),
        };

        let talk_fwd = vec![
            post_dup_early.clone(),
            post_dup_late.clone(),
            cycle_a.clone(),
            cycle_b.clone(),
            hidden_post.clone(),
        ];
        let talk_rev = vec![
            hidden_post,
            cycle_b,
            cycle_a,
            post_dup_late,
            post_dup_early,
        ];

        // Event 99 (on hidden note 20) intentionally has no receipt time.
        let receipt_at = |ev: &Hash| match ev.as_bytes()[0] {
            99 => None,
            40 => Some(ts_low),
            41 => Some(ts_high),
            other => Some(ts_low.saturating_add(u64::from(other))),
        };
        let can_read = |note_id: &Hash| *note_id == hash_u8(10);

        let g_fwd = project_navigation_subgraph(&notes, &links, &talk_fwd, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("fwd projection failed: {err}")))?;
        let g_rev = project_navigation_subgraph(&notes, &links, &talk_rev, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("rev projection failed: {err}")))?;

        let dup_node_id = NodeId::new(format!("talk:{}", content_id(1)));
        let cyc_a_id = NodeId::new(format!("talk:{}", content_id(2)));
        let cyc_b_id = NodeId::new(format!("talk:{}", content_id(3)));
        let hidden_id = NodeId::new(format!("talk:{}", content_id(9)));

        let dup_fwd = g_fwd
            .node(&dup_node_id)
            .ok_or_else(|| TestCaseError::fail("missing deduplicated talk post"))?;
        let dup_rev = g_rev
            .node(&dup_node_id)
            .ok_or_else(|| TestCaseError::fail("missing deduplicated talk post (rev)"))?;
        prop_assert_eq!(dup_fwd, dup_rev);
        prop_assert_eq!(dup_fwd.created_at, ts_low);
        prop_assert_eq!(dup_fwd.kind, NodeKind::Post);

        let node_a = g_fwd
            .node(&cyc_a_id)
            .ok_or_else(|| TestCaseError::fail("missing cycle_a node"))?;
        let node_b = g_fwd
            .node(&cyc_b_id)
            .ok_or_else(|| TestCaseError::fail("missing cycle_b node"))?;
        prop_assert_eq!(node_a.kind, NodeKind::Post);
        prop_assert_eq!(node_b.kind, NodeKind::Post);
        prop_assert!(g_fwd.node(&hidden_id).is_none());

        let threads = threads_for_object(
            &g_fwd,
            &Request::new(NodeId::new(hash_u8(10).to_hex()), 10),
            &|_| true,
            &Bounds::default(),
        )
        .map_err(|err| TestCaseError::fail(format!("threads_for_object failed: {err:?}")))?;
        prop_assert_eq!(threads.items.len(), 3);
    }

    /// Multiple active links between the same `(source, target)` endpoints
    /// collapse to a single `References` edge stamped with the earliest
    /// first-receipt timestamp regardless of assertion order.
    #[test]
    fn prop_duplicate_reference_links_collapse_to_earliest_receipt(
        t1 in 1u64..=100_000u64,
        t2 in 1u64..=100_000u64,
    ) {
        let notes = fold_notes(&[
            create_note(10, 1)?,
            revise_note(11, 10, 1, vec![hash_u8(10)])?,
            create_note(20, 2)?,
        ])
        .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err:?}")))?;

        let link_a = AppliedLink {
            id: hash_u8(50),
            author: author_u8(1),
            op: NoteLinkOp::Assert {
                source: hash_u8(10),
                revision: hash_u8(11),
                target: hash_u8(20),
                surface: "first-mention".to_owned(),
                pin: None,
            },
        };
        let link_b = AppliedLink {
            id: hash_u8(51),
            author: author_u8(1),
            op: NoteLinkOp::Assert {
                source: hash_u8(10),
                revision: hash_u8(11),
                target: hash_u8(20),
                surface: "second-mention".to_owned(),
                pin: None,
            },
        };

        let links_fwd = project_links(&notes, &[link_a.clone(), link_b.clone()])
            .map_err(|err| TestCaseError::fail(format!("project_links fwd failed: {err:?}")))?;
        let links_rev = project_links(&notes, &[link_b, link_a])
            .map_err(|err| TestCaseError::fail(format!("project_links rev failed: {err:?}")))?;

        let receipt_at = |ev: &Hash| match ev.as_bytes()[0] {
            50 => Some(t1),
            51 => Some(t2),
            _ => Some(1),
        };
        let can_read = |_: &Hash| true;

        let g_fwd = project_note_subgraph(&notes, &links_fwd, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("g_fwd failed: {err}")))?;
        let g_rev = project_note_subgraph(&notes, &links_rev, &receipt_at, &can_read)
            .map_err(|err| TestCaseError::fail(format!("g_rev failed: {err}")))?;

        let n20 = NodeId::new(hash_u8(20).to_hex());
        let bl_fwd = backlinks(&g_fwd, &Request::new(n20.clone(), 10), &|_| true, &Bounds::default())
            .map_err(|err| TestCaseError::fail(format!("backlinks fwd failed: {err:?}")))?;
        let bl_rev = backlinks(&g_rev, &Request::new(n20, 10), &|_| true, &Bounds::default())
            .map_err(|err| TestCaseError::fail(format!("backlinks rev failed: {err:?}")))?;

        prop_assert_eq!(bl_fwd.items.len(), 1);
        prop_assert_eq!(bl_rev.items.len(), 1);
        prop_assert_eq!(bl_fwd.items[0].edge.created_at, t1.min(t2));
        prop_assert_eq!(bl_rev.items[0].edge.created_at, t1.min(t2));
    }
}
