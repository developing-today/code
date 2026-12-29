//! Property-based audit suite for `id_store::note_navigation` (run 115408).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T11:54:08Z
//! - Local timestamp: 2026-12-28T05:54:08-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T11:54:08Z|2026-12-28T05:54:08-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/note_navigation.rs`
//!
//! Non-redundant invariants covered:
//! 1. Orphan talk-page replies (missing parent) and cyclic reply parent chains
//!    (`p1 -> p2 -> p1`) terminate cleanly and promote to root `NodeKind::Post`
//!    nodes surfaced by `threads_for_object` without grafting onto another thread.
//! 2. Multiple active `NoteLinkOp::Assert` events between the same visible
//!    `(source, target)` notes collapse into one `EdgeKind::References` edge
//!    carrying the minimum receipt timestamp, independent of link order.
//! 3. A shared `AuthorKey` across note revisions and talk-page posts yields a
//!    single `NodeKind::Actor` node whose `created_at` is the minimum receipt
//!    timestamp across all authored events.
//! 4. Missing receipt timestamps on a visible note link or visible talk post
//!    return `NoteGraphError::MissingReceiptTime(event_id)`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::navigation::{
    Bounds, Direction, EdgeKind, NodeId, NodeKind, Request, neighbors, threads_for_object,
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

fn doc(label: u8) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", format!("audit-note-{label}").as_bytes()).unwrap()
}

fn note_node_id(id: Hash) -> NodeId {
    NodeId::new(id.to_hex())
}

fn actor_node_id(key: &AuthorKey) -> NodeId {
    NodeId::new(format!("actor:{}", hex::encode(key)))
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn orphan_and_cyclic_talk_replies_promote_to_root_posts_without_looping(
        note_byte in 1u8..=40,
        orphan_seed in 41u8..=70,
        cyc_a_seed in 71u8..=100,
        cyc_b_seed in 101u8..=130,
        missing_parent_seed in 131u8..=160,
    ) {
        let notes = fold_notes(&[make_create(note_byte, 1)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();

        let orphan_cid = ContentId::new(HashProfile::RawBlake3_256, [orphan_seed; 32]);
        let missing_cid = ContentId::new(HashProfile::RawBlake3_256, [missing_parent_seed; 32]);
        let cyc_a_cid = ContentId::new(HashProfile::RawBlake3_256, [cyc_a_seed; 32]);
        let cyc_b_cid = ContentId::new(HashProfile::RawBlake3_256, [cyc_b_seed; 32]);

        let talk = vec![
            TalkPostRef {
                event: hash(170),
                note: hash(note_byte),
                post_id: orphan_cid,
                parent: Some(missing_cid),
                author: author(2),
            },
            TalkPostRef {
                event: hash(171),
                note: hash(note_byte),
                post_id: cyc_a_cid,
                parent: Some(cyc_b_cid),
                author: author(3),
            },
            TalkPostRef {
                event: hash(172),
                note: hash(note_byte),
                post_id: cyc_b_cid,
                parent: Some(cyc_a_cid),
                author: author(4),
            },
        ];

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &talk,
            &|id| Some(1_000 + u64::from(id.as_bytes()[0])),
            &|_| true,
        )
        .unwrap();

        for cid in [orphan_cid, cyc_a_cid, cyc_b_cid] {
            let node = graph.node(&talk_node_id(&cid)).unwrap();
            prop_assert_eq!(node.kind, NodeKind::Post);
        }

        let threads = threads_for_object(
            &graph,
            &Request::new(note_node_id(hash(note_byte)), 16),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        prop_assert_eq!(threads.items.len(), 3);
    }

    #[test]
    fn duplicate_active_note_links_collapse_to_earliest_receipt_timestamp(
        src_byte in 1u8..=30,
        dst_byte in 31u8..=60,
        ts_a in 100u64..=5_000,
        ts_b in 100u64..=5_000,
    ) {
        let notes = fold_notes(&[make_create(src_byte, 1), make_create(dst_byte, 2)]).unwrap();
        let link_1 = AppliedLink {
            id: hash(180),
            author: author(1),
            op: NoteLinkOp::Assert {
                source: hash(src_byte),
                revision: hash(src_byte),
                target: hash(dst_byte),
                surface: "first".to_owned(),
                pin: None,
            },
        };
        let link_2 = AppliedLink {
            id: hash(181),
            author: author(1),
            op: NoteLinkOp::Assert {
                source: hash(src_byte),
                revision: hash(src_byte),
                target: hash(dst_byte),
                surface: "second".to_owned(),
                pin: None,
            },
        };

        let links_ab = project_links(&notes, &[link_1.clone(), link_2.clone()]).unwrap();
        let links_ba = project_links(&notes, &[link_2, link_1]).unwrap();

        let receipt_at = |id: &Hash| match id.as_bytes()[0] {
            180 => Some(ts_a),
            181 => Some(ts_b),
            b => Some(10_000 + u64::from(b)),
        };

        let g_ab = project_note_subgraph(&notes, &links_ab, &receipt_at, &|_| true).unwrap();
        let g_ba = project_note_subgraph(&notes, &links_ba, &receipt_at, &|_| true).unwrap();

        let req = Request::new(note_node_id(hash(src_byte)), 16)
            .with_edge_kinds([EdgeKind::References])
            .with_direction(Direction::Out);
        let out_ab = neighbors(&g_ab, &req, &|_| true, &Bounds::default()).unwrap();
        let out_ba = neighbors(&g_ba, &req, &|_| true, &Bounds::default()).unwrap();

        prop_assert_eq!(out_ab.items.len(), 1);
        prop_assert_eq!(out_ba.items.len(), 1);
        prop_assert_eq!(out_ab.items[0].edge.created_at, ts_a.min(ts_b));
        prop_assert_eq!(out_ba.items[0].edge.created_at, ts_a.min(ts_b));
    }

    #[test]
    fn actor_node_created_at_is_minimum_across_revision_and_talk_post(
        note_byte in 1u8..=40,
        signer_byte in 1u8..=40,
        note_ts in 10u64..=10_000,
        post_ts in 10u64..=10_000,
    ) {
        let notes = fold_notes(&[make_create(note_byte, signer_byte)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let talk_event = hash(200);
        let talk = vec![TalkPostRef {
            event: talk_event,
            note: hash(note_byte),
            post_id: ContentId::new(HashProfile::RawBlake3_256, [200; 32]),
            parent: None,
            author: author(signer_byte),
        }];

        let receipt_at = |id: &Hash| {
            if *id == hash(note_byte) {
                Some(note_ts)
            } else if *id == talk_event {
                Some(post_ts)
            } else {
                None
            }
        };

        let graph = project_navigation_subgraph(&notes, &links, &talk, &receipt_at, &|_| true).unwrap();
        let actor_node = graph.node(&actor_node_id(&author(signer_byte))).unwrap();
        prop_assert_eq!(actor_node.kind, NodeKind::Actor);
        prop_assert_eq!(actor_node.created_at, note_ts.min(post_ts));
    }

    #[test]
    fn missing_receipt_time_on_visible_link_or_talk_post_returns_exact_error(
        src_byte in 1u8..=30,
        dst_byte in 31u8..=60,
        link_event_byte in 190u8..=210,
        talk_event_byte in 211u8..=230,
    ) {
        let notes = fold_notes(&[make_create(src_byte, 1), make_create(dst_byte, 2)]).unwrap();
        let link_ev = hash(link_event_byte);
        let links = project_links(
            &notes,
            &[AppliedLink {
                id: link_ev,
                author: author(1),
                op: NoteLinkOp::Assert {
                    source: hash(src_byte),
                    revision: hash(src_byte),
                    target: hash(dst_byte),
                    surface: "ref".to_owned(),
                    pin: None,
                },
            }],
        )
        .unwrap();

        let missing_link_err = project_note_subgraph(
            &notes,
            &links,
            &|id| (*id != link_ev).then_some(500),
            &|_| true,
        )
        .unwrap_err();
        prop_assert_eq!(missing_link_err, NoteGraphError::MissingReceiptTime(link_ev));

        let talk_ev = hash(talk_event_byte);
        let talk = vec![TalkPostRef {
            event: talk_ev,
            note: hash(src_byte),
            post_id: ContentId::new(HashProfile::RawBlake3_256, [talk_event_byte; 32]),
            parent: None,
            author: author(3),
        }];
        let empty_links = project_links(&notes, &[]).unwrap();
        let missing_talk_err = project_navigation_subgraph(
            &notes,
            &empty_links,
            &talk,
            &|id| (*id != talk_ev).then_some(500),
            &|_| true,
        )
        .unwrap_err();
        prop_assert_eq!(missing_talk_err, NoteGraphError::MissingReceiptTime(talk_ev));
    }
}
