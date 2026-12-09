#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::content_id::ContentId;
use id_store::note_links::LinkProjection;
use id_store::note_navigation::{
    TalkPostRef, project_navigation_subgraph, project_note_subgraph,
};
use p2panda_core::Hash;

#[test]
fn empty_note_and_navigation_subgraphs_project_cleanly() {
    let links = LinkProjection::default();
    let receipt_at = |_h: &Hash| Some(1_700_000_000u64);
    let can_read = |_h: &Hash| true;

    let note_graph = project_note_subgraph(&[], &links, &receipt_at, &can_read).unwrap();
    let nav_graph = project_navigation_subgraph(&[], &links, &[], &receipt_at, &can_read).unwrap();
    assert_eq!(note_graph, nav_graph);

    let post = TalkPostRef {
        event: Hash::new(b"talk-event"),
        note: Hash::new(b"note-1"),
        post_id: ContentId::from_bytes(b"hello talk"),
        parent: None,
        author: [5u8; 32],
    };
    assert_eq!(post.author, [5u8; 32]);
    assert!(post.parent.is_none());
}
