#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile};
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_links::{AppliedLink, NoteLinkOp, project_links};
use id_store::note_navigation::{
    NoteGraphError, TalkPostRef, project_navigation_subgraph, project_note_subgraph,
};
use p2panda_core::Hash;

#[test]
fn project_note_subgraph_includes_readable_notes_and_links() {
    let owner = [12u8; 32];
    let n1 = Hash::digest(b"nav-n1");
    let n2 = Hash::digest(b"nav-n2");
    let link_id = Hash::digest(b"nav-link");
    let doc = DocumentRef::for_bytes("text/plain", b"nav").unwrap();

    let mut store = NoteCheckpoints::new();
    store.create(n1, owner, doc.clone()).unwrap();
    store.create(n2, owner, doc).unwrap();
    let notes = store.notes().unwrap();
    let links = project_links(
        &notes,
        &[AppliedLink {
            id: link_id,
            author: owner,
            op: NoteLinkOp::Assert {
                source: n1,
                revision: n1,
                target: n2,
                surface: "next".to_owned(),
                pin: None,
            },
        }],
    )
    .unwrap();

    let graph = project_note_subgraph(&notes, &links, &|_| Some(1_000), &|_| true).unwrap();
    assert!(graph.node_count() > 0);

    let hidden = project_note_subgraph(&notes, &links, &|_| Some(1_000), &|_| false).unwrap();
    assert_eq!(hidden.node_count(), 0);
}

#[test]
fn project_note_subgraph_errors_on_missing_receipt_time() {
    let owner = [13u8; 32];
    let n1 = Hash::digest(b"nav-missing-ts");
    let doc = DocumentRef::for_bytes("text/plain", b"x").unwrap();
    let mut store = NoteCheckpoints::new();
    store.create(n1, owner, doc).unwrap();
    let notes = store.notes().unwrap();
    let links = project_links(&notes, &[]).unwrap();

    let err = project_note_subgraph(&notes, &links, &|_| None, &|_| true).unwrap_err();
    assert_eq!(err, NoteGraphError::MissingReceiptTime(n1));
}

#[test]
fn project_navigation_subgraph_attaches_talk_posts_for_readable_notes() {
    let owner = [14u8; 32];
    let n1 = Hash::digest(b"nav-talk-n1");
    let talk_ev = Hash::digest(b"talk-ev-1");
    let doc = DocumentRef::for_bytes("text/plain", b"talk").unwrap();
    let mut store = NoteCheckpoints::new();
    store.create(n1, owner, doc).unwrap();
    let notes = store.notes().unwrap();
    let links = project_links(&notes, &[]).unwrap();
    let talk = vec![TalkPostRef {
        event: talk_ev,
        note: n1,
        post_id: ContentId::new(HashProfile::RawBlake3_256, [0x77; 32]),
        parent: None,
        author: owner,
    }];

    let graph =
        project_navigation_subgraph(&notes, &links, &talk, &|_| Some(2_000), &|_| true).unwrap();
    assert!(graph.node_count() > 0);
}
