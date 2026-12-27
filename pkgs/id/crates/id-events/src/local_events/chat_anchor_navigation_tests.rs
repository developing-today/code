//! Oracle: independently stated #19702 amendment A1-A4 graph expectations.
//! Canonical relations, disputed maximal mutations, and the visible candidate set
//! below are the reference result; no expected value is derived from the projection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::navigation::{
    Bounds, EdgeKind, NavGraph, Node, NodeId, NodeKind, Request, neighbors, threads_for_object,
};
use id_core::membership::AuthId;
use id_core::membership::body::encode_body;
use id_store::chain::{ChainExt, sign};
use id_store::chat_anchor::{
    AnchorOp, AnchorRecord, AnchorRelation, ChatAnchor, ObjectRef, PartAnchor, PartSelector,
};
use id_store::documents::DocumentRef;
use id_store::notes::{AppliedNote, NoteOp, NoteRecord, fold_notes};
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;
use p2panda_core::SigningKey;

use super::{chat_thread_id, project_chat_navigation};

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn note(id: Hash, author: [u8; 32]) -> NoteRecord {
    fold_notes(&[AppliedNote {
        id,
        author,
        op: NoteOp::Create {
            content: DocumentRef::for_bytes("text/plain", b"oracle note").unwrap(),
        },
    }])
    .unwrap()
    .remove(0)
}

fn part(revision: Hash, start: u64, end: u64) -> PartAnchor {
    PartAnchor {
        origin_revision_id: revision,
        selector: PartSelector::TextRange {
            part_id: String::from("body"),
            start,
            end,
        },
    }
}

fn bind(
    id: u8,
    group: Hash,
    target: ObjectRef,
    relation: AnchorRelation,
    part: Option<PartAnchor>,
    after: &[u8],
) -> AnchorRecord {
    AnchorRecord {
        id: hash(id),
        author: [9; 32],
        conversation: group,
        after: after.iter().map(|byte| hash(*byte)).collect(),
        anchor: AnchorOp::Bind {
            target,
            relation,
            part,
        },
    }
}

fn relocate(id: u8, group: Hash, link: u8, part: PartAnchor) -> AnchorRecord {
    AnchorRecord {
        id: hash(id),
        author: [9; 32],
        conversation: group,
        after: vec![hash(link)],
        anchor: AnchorOp::Relocate {
            link_id: hash(link),
            part,
        },
    }
}

fn project(
    notes: &[NoteRecord],
    threads: &BTreeMap<Hash, u64>,
    anchors: &[AnchorRecord],
) -> NavGraph {
    let readable: BTreeSet<Hash> = notes.iter().map(|note| note.id).collect();
    project_with_readable(notes, &readable, threads, anchors)
}

fn project_with_readable(
    notes: &[NoteRecord],
    readable: &BTreeSet<Hash>,
    threads: &BTreeMap<Hash, u64>,
    anchors: &[AnchorRecord],
) -> NavGraph {
    let mut graph = NavGraph::new();
    for note in notes.iter().filter(|note| readable.contains(&note.id)) {
        graph
            .insert_node(Node {
                id: NodeId::new(note.id.to_hex()),
                kind: NodeKind::Note,
                created_at: 0,
                disputed: false,
            })
            .unwrap();
    }
    let can_read = |id: &Hash| readable.contains(id);
    let receipts: BTreeMap<Hash, u64> = anchors
        .iter()
        .enumerate()
        .map(|(index, record)| (record.id, 100 + index as u64))
        .collect();
    let receipt_at = |id: &Hash| receipts.get(id).copied();
    project_chat_navigation(&mut graph, notes, threads, anchors, &can_read, &receipt_at).unwrap();
    graph
}

fn group_ext() -> ChainExt {
    ChainExt {
        kind: String::from("group.op"),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn exchange(from: &super::super::LocalEvents, to: &super::super::LocalEvents) {
    let carried = from
        .read_store(|store| {
            let mut carried = Vec::new();
            for (author, _) in store.chains()? {
                for event in store.applied_events(&author, None, None, usize::MAX)? {
                    carried.push((event.clone(), store.stored_body(&event.id)?));
                }
            }
            Ok(carried)
        })
        .unwrap();
    for (event, body) in carried {
        to.store.ingest(&event.bytes, body.as_deref(), 0).unwrap();
    }
}

#[test]
fn chat_navigation_rechecks_the_current_group_roster() {
    let directory = tempfile::tempdir().unwrap();
    let alice_key = SigningKey::from_bytes(&[51; 32]);
    let bob_key = SigningKey::from_bytes(&[52; 32]);
    let stranger_key = SigningKey::from_bytes(&[53; 32]);
    let member =
        |key: &SigningKey| GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()));
    let body = encode_body(&GroupAction::Create {
        initial_members: vec![
            (member(&alice_key), p2panda_auth::Access::manage()),
            (member(&bob_key), p2panda_auth::Access::write()),
        ],
    })
    .unwrap();
    let group_event = sign(&alice_key, 0, None, Some(&body), group_ext()).unwrap();
    let group = group_event.id;
    let note_author = *alice_key.verifying_key().as_bytes();

    let mut alice =
        super::super::LocalEvents::open(&directory.path().join("alice"), alice_key).unwrap();
    alice
        .store
        .ingest(&group_event.bytes, Some(&body), 0)
        .unwrap();
    let note_id = alice.create_note("text/plain", b"visible note").unwrap();
    assert!(
        alice
            .note_navigation()
            .unwrap()
            .node(&chat_thread_id(group))
            .is_some()
    );
    alice
        .send_anchor(
            group,
            ChatAnchor::bind(
                ObjectRef::new(note_id, note_author),
                AnchorRelation::About,
                None,
            )
            .unwrap(),
        )
        .unwrap();

    let bob = super::super::LocalEvents::open(&directory.path().join("bob"), bob_key).unwrap();
    let stranger =
        super::super::LocalEvents::open(&directory.path().join("stranger"), stranger_key).unwrap();
    exchange(&alice, &bob);
    exchange(&alice, &stranger);

    assert!(
        alice
            .note_navigation()
            .unwrap()
            .node(&chat_thread_id(group))
            .is_some()
    );
    assert!(
        bob.note_navigation()
            .unwrap()
            .node(&chat_thread_id(group))
            .is_some()
    );
    assert!(
        stranger
            .note_navigation()
            .unwrap()
            .node(&chat_thread_id(group))
            .is_none()
    );
}

#[test]
fn canonical_relations_and_disputed_candidates_match_the_amendment_oracle() {
    let author = [2; 32];
    let note = note(hash(1), author);
    let target = ObjectRef::new(note.id, author);
    let group = hash(3);
    let threads = BTreeMap::from([(group, 5)]);
    let canonical = vec![
        bind(10, group, target, AnchorRelation::About, None, &[]),
        bind(
            11,
            group,
            target,
            AnchorRelation::AnchoredToPart,
            Some(part(note.id, 0, 4)),
            &[],
        ),
        bind(12, group, target, AnchorRelation::DerivedFrom, None, &[]),
        bind(13, group, target, AnchorRelation::TalkFor, None, &[]),
    ];
    let graph = project(std::slice::from_ref(&note), &threads, &canonical);
    let steps = neighbors(
        &graph,
        &Request::new(chat_thread_id(group), 20),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    assert_eq!(steps.items.len(), 4);
    assert!(
        steps
            .items
            .iter()
            .any(|step| step.edge.kind == EdgeKind::Discusses)
    );
    assert!(
        steps
            .items
            .iter()
            .any(|step| step.edge.kind == EdgeKind::DerivedFrom)
    );
    assert!(
        steps
            .items
            .iter()
            .any(|step| step.edge.kind == EdgeKind::TalkFor)
    );
    let anchored = steps
        .items
        .iter()
        .find(|step| step.edge.kind == EdgeKind::AnchoredTo)
        .unwrap();
    let anchored_part = anchored.edge.part_anchor.as_ref().unwrap();
    assert_eq!(anchored_part.revision, note.id.to_hex());
    assert_eq!(
        anchored_part.selector,
        format!("pa1~r~{}~body~0~4", note.id.to_hex())
    );

    let disputed = vec![
        bind(
            20,
            group,
            target,
            AnchorRelation::AnchoredToPart,
            Some(part(note.id, 0, 4)),
            &[],
        ),
        relocate(21, group, 20, part(note.id, 1, 2)),
        relocate(22, group, 20, part(note.id, 3, 4)),
    ];
    let graph = project(std::slice::from_ref(&note), &threads, &disputed);
    let steps = neighbors(
        &graph,
        &Request::new(chat_thread_id(group), 20),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    let disputed_parts: BTreeSet<String> = steps
        .items
        .iter()
        .filter(|step| step.edge.kind == EdgeKind::AnchoredTo)
        .map(|step| {
            assert!(step.edge.disputed);
            step.edge.part_anchor.as_ref().unwrap().selector.clone()
        })
        .collect();
    assert_eq!(disputed_parts.len(), 2);
    assert!(disputed_parts.contains(&format!("pa1~r~{}~body~1~2", note.id.to_hex())));
    assert!(disputed_parts.contains(&format!("pa1~r~{}~body~3~4", note.id.to_hex())));

    let first = hash(30);
    let second = hash(31);
    let talk_threads = BTreeMap::from([(first, 1), (second, 2)]);
    let disputed_talk = vec![
        bind(32, first, target, AnchorRelation::TalkFor, None, &[]),
        bind(33, second, target, AnchorRelation::TalkFor, None, &[]),
    ];
    let graph = project(std::slice::from_ref(&note), &talk_threads, &disputed_talk);
    let thread_steps = neighbors(
        &graph,
        &Request::new(chat_thread_id(first), 20),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    assert!(
        !thread_steps
            .items
            .iter()
            .any(|step| step.edge.kind == EdgeKind::TalkFor)
    );
    let candidates = threads_for_object(
        &graph,
        &Request::new(NodeId::new(note.id.to_hex()), 20),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    assert_eq!(candidates.items.len(), 2);
    assert!(candidates.items.iter().all(|candidate| candidate.disputed));
}

#[test]
fn nonmembers_and_revoked_cursor_pages_receive_no_thread_results() {
    let author = [2; 32];
    let note = note(hash(40), author);
    let target = ObjectRef::new(note.id, author);
    let group_a = hash(41);
    let group_b = hash(42);
    let anchors = vec![
        bind(43, group_a, target, AnchorRelation::About, None, &[]),
        bind(44, group_b, target, AnchorRelation::About, None, &[]),
    ];
    let threads = BTreeMap::from([(group_a, 1), (group_b, 2)]);
    let graph = project(std::slice::from_ref(&note), &threads, &anchors);
    let request = Request::new(NodeId::new(note.id.to_hex()), 1);
    let first_page = threads_for_object(&graph, &request, &|_| true, &Bounds::default()).unwrap();
    assert_eq!(first_page.items.len(), 1);
    let cursor = first_page.next.unwrap();

    // The group was readable when page one was created, then its roster no longer
    // contains the viewer. Rebuilding the snapshot with the current roster removes
    // every thread before the cursor resumes.
    let nonmember_graph = project(std::slice::from_ref(&note), &BTreeMap::new(), &anchors);
    assert_eq!(nonmember_graph.node_count(), 1);
    assert_eq!(nonmember_graph.edge_count(), 0);
    let resumed = threads_for_object(
        &nonmember_graph,
        &request.after(cursor),
        &|_| true,
        &Bounds::default(),
    )
    .unwrap();
    assert!(resumed.items.is_empty());
}

#[test]
fn unreadable_object_endpoints_do_not_enter_chat_anchor_edges() {
    let author = [2; 32];
    let note = note(hash(50), author);
    let group = hash(51);
    let threads = BTreeMap::from([(group, 1)]);
    let anchors = vec![bind(
        52,
        group,
        ObjectRef::new(note.id, author),
        AnchorRelation::About,
        None,
        &[],
    )];
    let graph = project_with_readable(
        std::slice::from_ref(&note),
        &BTreeSet::new(),
        &threads,
        &anchors,
    );
    assert!(graph.node(&chat_thread_id(group)).is_some());
    assert!(graph.node(&NodeId::new(note.id.to_hex())).is_none());
    assert_eq!(graph.edge_count(), 0);
    assert!(
        threads_for_object(
            &graph,
            &Request::new(NodeId::new(note.id.to_hex()), 20),
            &|_| true,
            &Bounds::default(),
        )
        .is_err()
    );
}
