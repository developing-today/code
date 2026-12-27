#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::navigation::{
    Bounds, NodeId, NodeKind, Request, threads_for_object,
};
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

fn cid(byte: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [byte; 32])
}

fn note_node_id(byte: u8) -> NodeId {
    NodeId::new(hash(byte).to_hex())
}

fn talk_node_id(post_id: &ContentId) -> NodeId {
    NodeId::new(format!("talk:{post_id}"))
}

fn create_note(id: u8, signer: u8) -> AppliedNote {
    AppliedNote {
        id: hash(id),
        author: author(signer),
        op: NoteOp::Create {
            content: DocumentRef::for_bytes("text/markdown", &[id, signer]).unwrap(),
        },
    }
}

proptest! {
    #[test]
    fn prop_unreadable_notes_and_their_talk_posts_never_enter_graph(
        mask in prop::collection::vec(any::<bool>(), 2..=6),
        base_time in 1u64..10_000,
    ) {
        let mut events = Vec::new();
        let mut posts = Vec::new();
        let mut times = BTreeMap::new();
        let mut readable = BTreeMap::new();

        for (idx, &can_see) in mask.iter().enumerate() {
            let note_byte = u8::try_from(idx + 1).unwrap();
            let post_event_byte = u8::try_from(idx + 100).unwrap();
            let post_cid = cid(u8::try_from(idx + 50).unwrap());

            events.push(create_note(note_byte, 1));
            times.insert(hash(note_byte), base_time + u64::from(note_byte));
            times.insert(hash(post_event_byte), base_time + u64::from(post_event_byte));
            readable.insert(hash(note_byte), can_see);

            posts.push(TalkPostRef {
                event: hash(post_event_byte),
                note: hash(note_byte),
                post_id: post_cid,
                parent: None,
                author: author(2),
            });
        }

        let notes = fold_notes(&events).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &posts,
            &|h| times.get(h).copied(),
            &|h| readable.get(h).copied().unwrap_or(false),
        )
        .unwrap();

        for (idx, &can_see) in mask.iter().enumerate() {
            let note_byte = u8::try_from(idx + 1).unwrap();
            let post_cid = cid(u8::try_from(idx + 50).unwrap());
            let note_node = graph.node(&note_node_id(note_byte));
            let post_node = graph.node(&talk_node_id(&post_cid));
            if can_see {
                let n = note_node.unwrap();
                prop_assert_eq!(n.kind, NodeKind::Note);
                prop_assert_eq!(n.created_at, base_time + u64::from(note_byte));
                let p = post_node.unwrap();
                prop_assert_eq!(p.kind, NodeKind::Post);
            } else {
                prop_assert!(note_node.is_none());
                prop_assert!(post_node.is_none());
            }
        }
    }

    #[test]
    fn prop_missing_receipt_time_for_visible_note_fails_closed(
        visible_id in 1u8..=100,
        hidden_id in 101u8..=200,
        ts in 1u64..10_000,
    ) {
        let notes = fold_notes(&[create_note(visible_id, 1), create_note(hidden_id, 2)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();

        let ok = project_note_subgraph(
            &notes,
            &links,
            &|h| (*h == hash(visible_id)).then_some(ts),
            &|h| *h == hash(visible_id),
        );
        prop_assert!(ok.is_ok());

        let err = project_note_subgraph(
            &notes,
            &links,
            &|h| (*h == hash(hidden_id)).then_some(ts),
            &|h| *h == hash(visible_id),
        )
        .unwrap_err();
        prop_assert_eq!(err, NoteGraphError::MissingReceiptTime(hash(visible_id)));
    }

    #[test]
    fn prop_duplicate_talk_posts_coalesce_to_earliest_event_id_independent_of_order(
        ev_a in 10u8..=100,
        ev_b in 101u8..=200,
        t_a in 1u64..1000,
        t_b in 1001u64..2000,
    ) {
        let notes = fold_notes(&[create_note(1, 1)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let post_id = cid(77);

        let p_a = TalkPostRef {
            event: hash(ev_a),
            note: hash(1),
            post_id,
            parent: None,
            author: author(3),
        };
        let p_b = TalkPostRef {
            event: hash(ev_b),
            note: hash(1),
            post_id,
            parent: None,
            author: author(3),
        };

        let mut times = BTreeMap::new();
        times.insert(hash(1), 5);
        times.insert(hash(ev_a), t_a);
        times.insert(hash(ev_b), t_b);

        let g1 = project_navigation_subgraph(
            &notes,
            &links,
            &[p_a.clone(), p_b.clone()],
            &|h| times.get(h).copied(),
            &|_| true,
        )
        .unwrap();
        let g2 = project_navigation_subgraph(
            &notes,
            &links,
            &[p_b, p_a],
            &|h| times.get(h).copied(),
            &|_| true,
        )
        .unwrap();

        let expected_event = hash(ev_a).min(hash(ev_b));
        let expected_time = times[&expected_event];
        let n1 = g1.node(&talk_node_id(&post_id)).unwrap();
        let n2 = g2.node(&talk_node_id(&post_id)).unwrap();
        prop_assert_eq!(n1.created_at, expected_time);
        prop_assert_eq!(n2.created_at, expected_time);

        let threads = threads_for_object(
            &g1,
            &Request::new(note_node_id(1), 10),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        prop_assert_eq!(threads.items.len(), 1);
        prop_assert_eq!(threads.items[0].node.id.clone(), talk_node_id(&post_id));
    }

    #[test]
    fn prop_orphan_and_self_loop_replies_promote_to_root_posts(
        self_loop in any::<bool>(),
        post_byte in 20u8..=80,
        missing_byte in 81u8..=140,
    ) {
        let notes = fold_notes(&[create_note(1, 1)]).unwrap();
        let links = project_links(&notes, &[]).unwrap();
        let post_id = cid(post_byte);
        let parent_id = if self_loop { post_id } else { cid(missing_byte) };

        let post = TalkPostRef {
            event: hash(99),
            note: hash(1),
            post_id,
            parent: Some(parent_id),
            author: author(4),
        };

        let graph = project_navigation_subgraph(
            &notes,
            &links,
            &[post],
            &|_| Some(42),
            &|_| true,
        )
        .unwrap();

        let node = graph.node(&talk_node_id(&post_id)).unwrap();
        prop_assert_eq!(node.kind, NodeKind::Post);

        let threads = threads_for_object(
            &graph,
            &Request::new(note_node_id(1), 10),
            &|_| true,
            &Bounds::default(),
        )
        .unwrap();
        prop_assert_eq!(threads.items.len(), 1);
        prop_assert_eq!(threads.items[0].node.id.clone(), talk_node_id(&post_id));
    }
}
