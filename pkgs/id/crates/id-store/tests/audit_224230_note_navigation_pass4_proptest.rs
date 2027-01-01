//! Pass-4 property-based audit tests for `id_store::note_navigation`
//! (Refs #7612, #5834, #5833).
//!
//! Validates:
//! - Deterministic `project_note_subgraph` output independent of input note
//!   ordering, fail-closed `NoteGraphError::MissingReceiptTime` when any
//!   readable event lacks a first-receipt timestamp, and strict visibility
//!   filtering when `can_read` hides a note.
//! - `project_navigation_subgraph` talk-page projection: top-level posts
//!   appear in `threads_for_object`, replies attach to their root thread,
//!   and orphan replies (missing parent) promote to independent root posts
//!   rather than being dropped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bounds, NodeId, NodeKind, Request, history_for_object, threads_for_object,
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

fn hash_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn content_id(b: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [b; 32])
}

fn doc_ref(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

fn create_note(id: u8, signer: u8) -> AppliedNote {
    AppliedNote {
        id: hash_u8(id),
        author: author_u8(signer),
        op: NoteOp::Create {
            content: doc_ref(b"note"),
        },
    }
}

fn revise_note(id: u8, note: u8, signer: u8, parent: u8) -> AppliedNote {
    AppliedNote {
        id: hash_u8(id),
        author: author_u8(signer),
        op: NoteOp::Revise {
            note: hash_u8(note),
            content: doc_ref(b"rev"),
            parents: vec![hash_u8(parent)],
            proposal: None,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `project_note_subgraph` must be invariant to note ordering, exclude
    /// unreadable notes, and fail closed with `MissingReceiptTime` if any
    /// readable event lacks a first-receipt timestamp.
    #[test]
    fn prop_note_subgraph_order_invariance_missing_receipt_and_visibility(
        receipt_ts in 1u64..=100_000u64,
        hide_second in any::<bool>(),
    ) {
        let notes = fold_notes(&[
            create_note(10, 1),
            revise_note(11, 10, 2, 10),
            create_note(20, 3),
        ])
        .unwrap();
        let mut reversed_notes = notes.clone();
        reversed_notes.reverse();

        let links = project_links(
            &notes,
            &[AppliedLink {
                id: hash_u8(30),
                author: author_u8(1),
                op: NoteLinkOp::Assert {
                    source: hash_u8(10),
                    revision: hash_u8(11),
                    target: hash_u8(20),
                    surface: "see-20".to_owned(),
                    pin: None,
                },
            }],
        )
        .unwrap();

        let can_read = |n: &Hash| !(hide_second && *n == hash_u8(20));
        let receipt_at = |_ev: &Hash| Some(receipt_ts);

        let g_fwd = project_note_subgraph(&notes, &links, &receipt_at, &can_read).unwrap();
        let g_rev = project_note_subgraph(&reversed_notes, &links, &receipt_at, &can_read).unwrap();

        // Production builds note nodes with note_id() = the BARE hex digest
        // (note_navigation.rs:441, used for every note node at :160) — no
        // "note:" prefix exists in the projected graph.
        let n10 = NodeId::new(hash_u8(10).to_hex());
        let n20 = NodeId::new(hash_u8(20).to_hex());

        assert_eq!(g_fwd.node(&n10), g_rev.node(&n10));
        assert_eq!(g_fwd.node(&n20), g_rev.node(&n20));
        assert!(g_fwd.node(&n10).is_some());
        assert_eq!(g_fwd.node(&n20).is_some(), !hide_second);

        // History of note 10 has 2 versions (10 and 11).
        let hist = history_for_object(
            &g_fwd,
            &Request::new(n10, 10),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        assert_eq!(hist.items.len(), 2);

        // Missing receipt time for rev 11 must fail closed.
        let missing = project_note_subgraph(
            &notes,
            &links,
            &|ev| (*ev != hash_u8(11)).then_some(receipt_ts),
            &|_| true,
        );
        assert_eq!(missing.unwrap_err(), NoteGraphError::MissingReceiptTime(hash_u8(11)));
    }

    /// `project_navigation_subgraph` must project top-level talk posts as
    /// thread roots, attach replies under their root, and promote orphan
    /// replies (whose parent is absent) to their own root thread.
    #[test]
    fn prop_navigation_subgraph_talk_posts_and_orphan_reply_promotion(
        base_ts in 10u64..=10_000u64,
        include_orphan in any::<bool>(),
    ) {
        let notes = fold_notes(&[create_note(10, 1)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();

        let root_post = content_id(50);
        let child_reply = content_id(51);
        let orphan_reply = content_id(52);
        let missing_parent = content_id(99);

        let mut talk = vec![
            TalkPostRef {
                event: hash_u8(60),
                note: hash_u8(10),
                post_id: root_post,
                parent: None,
                author: author_u8(2),
            },
            TalkPostRef {
                event: hash_u8(61),
                note: hash_u8(10),
                post_id: child_reply,
                parent: Some(root_post),
                author: author_u8(3),
            },
        ];
        if include_orphan {
            talk.push(TalkPostRef {
                event: hash_u8(62),
                note: hash_u8(10),
                post_id: orphan_reply,
                parent: Some(missing_parent),
                author: author_u8(4),
            });
        }

        let graph =
            project_navigation_subgraph(&notes, &links, &talk, &|_| Some(base_ts), &|_| true)
                .unwrap();

        // threads_for_object addresses the note node by the same bare-hex
        // note_id() form (production's own call at note_navigation.rs:943).
        let threads = threads_for_object(
            &graph,
            &Request::new(NodeId::new(hash_u8(10).to_hex()), 10),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();

        let expected_roots = if include_orphan { 2 } else { 1 };
        assert_eq!(threads.items.len(), expected_roots);
        assert!(threads.items.iter().all(|s| s.kind == NodeKind::Post));
    }
}
