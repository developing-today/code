//! Property-based audit suite for `id_store::note_navigation`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T23:33:50Z
//! - Local timestamp: 2026-12-24T17:33:50-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/note_navigation.rs`
//!
//! Invariants covered:
//! 1. `can_read` filtering excludes hidden notes and their talk-page posts
//!    from the projected `NavGraph` without leaking nodes or requiring receipt
//!    timestamps for hidden notes.
//! 2. Missing receipt timestamps on any visible note return
//!    `NoteGraphError::MissingReceiptTime(note_id)`.
//! 3. Input permutations of `NoteRecord`s and duplicate `TalkPostRef` carriers
//!    yield identical projected node sets and earliest-carrier timestamps.
//!
//! ABI.md drift audit (20261228-042723, base `127c0a6ab131`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::navigation::{NodeId, NodeKind};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_links::project_links;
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

fn doc(label: u8) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", format!("note-{label}").as_bytes()).unwrap()
}

fn note_node_id(id: Hash) -> NodeId {
    // Production names note nodes by the bare note hash hex
    // (note_navigation::note_id); there is no "note:" prefix.
    NodeId::new(id.to_hex())
}

fn talk_node_id(post_id: &ContentId) -> NodeId {
    NodeId::new(format!("talk:{post_id}"))
}

fn make_create(id: u8, signer: u8) -> AppliedNote {
    AppliedNote {
        id: hash(id),
        author: author(signer),
        op: NoteOp::Create { content: doc(id) },
    }
}

proptest! {
    #[test]
    fn can_read_filtering_omits_hidden_notes_and_talk_posts(
        visible_ids in prop::collection::btree_set(1u8..=40u8, 1..=6),
        hidden_ids in prop::collection::btree_set(41u8..=80u8, 1..=6),
        base_ts in 100u64..=10_000,
    ) {
        let mut ops = Vec::new();
        for &id in visible_ids.iter().chain(hidden_ids.iter()) {
            ops.push(make_create(id, id));
        }
        let notes = fold_notes(&ops).unwrap();
        let links = project_links(&notes, &[]).unwrap();

        let talk: Vec<TalkPostRef> = visible_ids
            .iter()
            .chain(hidden_ids.iter())
            .map(|&id| TalkPostRef {
                event: hash(100 + id),
                note: hash(id),
                post_id: ContentId::new(HashProfile::RawBlake3_256, [id; 32]),
                parent: None,
                author: author(id),
            })
            .collect();

        let visible_hashes: BTreeSet<Hash> = visible_ids.iter().copied().map(hash).collect();
        // Deliberately return None for hidden note IDs to prove hidden notes are never queried.
        let receipt_at = |id: &Hash| {
            let b = id.as_bytes()[0];
            if hidden_ids.contains(&b) || (b > 100 && hidden_ids.contains(&(b - 100))) {
                None
            } else {
                Some(base_ts + u64::from(b))
            }
        };

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &receipt_at,
            &|id| visible_hashes.contains(id),
        )
        .unwrap();

        for &id in &visible_ids {
            let node = graph.node(&note_node_id(hash(id)));
            prop_assert!(matches!(node, Some(n) if n.kind == NodeKind::Note));
            let post_cid = ContentId::new(HashProfile::RawBlake3_256, [id; 32]);
            prop_assert!(graph.node(&talk_node_id(&post_cid)).is_some());
        }
        for &id in &hidden_ids {
            prop_assert!(graph.node(&note_node_id(hash(id))).is_none());
            let post_cid = ContentId::new(HashProfile::RawBlake3_256, [id; 32]);
            prop_assert!(graph.node(&talk_node_id(&post_cid)).is_none());
        }
    }

    #[test]
    fn missing_receipt_time_for_visible_note_returns_typed_error(
        note_byte in 1u8..=100u8,
    ) {
        let notes = fold_notes(&[make_create(note_byte, 1)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let err = project_note_subgraph(&notes, &links, &|_| None, &|_| true).unwrap_err();
        prop_assert_eq!(err, NoteGraphError::MissingReceiptTime(hash(note_byte)));
    }

    #[test]
    fn permutation_and_duplicate_talk_carrier_converge_to_earliest_event(
        ids in prop::collection::btree_set(1u8..=30u8, 2..=6),
        early_carrier in 120u8..=160u8,
        late_delta in 1u8..=40u8,
    ) {
        let id_vec: Vec<u8> = ids.into_iter().collect();
        let ops: Vec<AppliedNote> = id_vec.iter().map(|&id| make_create(id, 1)).collect();
        let notes = fold_notes(&ops).unwrap();
        let mut reversed_notes = notes.clone();
        reversed_notes.reverse();

        let links = project_links(&notes, &[]).unwrap();
        let target_note = hash(id_vec[0]);
        let post_cid = ContentId::new(HashProfile::RawBlake3_256, [77u8; 32]);
        let late_carrier = early_carrier + late_delta;

        let talk_a = vec![
            TalkPostRef {
                event: hash(late_carrier),
                note: target_note,
                post_id: post_cid,
                parent: None,
                author: author(2),
            },
            TalkPostRef {
                event: hash(early_carrier),
                note: target_note,
                post_id: post_cid,
                parent: None,
                author: author(2),
            },
        ];
        let mut talk_b = talk_a.clone();
        talk_b.reverse();

        let receipt_at = |id: &Hash| Some(1_000 + u64::from(id.as_bytes()[0]));
        let g1 = project_navigation_subgraph(&notes, &links, &talk_a, &receipt_at, &|_| true).unwrap();
        let g2 = project_navigation_subgraph(&reversed_notes, &links, &talk_b, &receipt_at, &|_| true).unwrap();

        let t1 = g1.node(&talk_node_id(&post_cid)).unwrap();
        let t2 = g2.node(&talk_node_id(&post_cid)).unwrap();
        prop_assert_eq!(t1.created_at, 1_000 + u64::from(early_carrier));
        prop_assert_eq!(t1, t2);
        for &id in &id_vec {
            prop_assert_eq!(g1.node(&note_node_id(hash(id))), g2.node(&note_node_id(hash(id))));
        }
    }
}
