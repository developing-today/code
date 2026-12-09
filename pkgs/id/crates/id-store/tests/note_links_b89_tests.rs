#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_links::{
    AppliedLink, LINK_KIND, LinkProjectionError, NoteLinkError, NoteLinkOp, check_note_link_op,
    is_note_link_kind, project_links,
};
use p2panda_core::Hash;

#[test]
fn note_link_op_validation_and_kind_check() {
    assert!(is_note_link_kind(LINK_KIND));
    let op = NoteLinkOp::Assert {
        source: Hash::new(b"src"),
        revision: Hash::new(b"rev"),
        target: Hash::new(b"dst"),
        surface: "See target".to_owned(),
        pin: None,
    };
    check_note_link_op(LINK_KIND, &op).unwrap();
    assert!(matches!(
        check_note_link_op("wrong.kind", &op),
        Err(NoteLinkError::KindMismatch { .. })
    ));
}

#[test]
fn project_links_indexes_outgoing_backlinks_and_visibility() {
    let owner = [10u8; 32];
    let src = Hash::new(b"note-src");
    let dst = Hash::new(b"note-dst");
    let link_id = Hash::new(b"link-1");
    let doc = DocumentRef::for_bytes("text/plain", b"body").unwrap();

    let mut store = NoteCheckpoints::new();
    store.create(src, owner, doc.clone()).unwrap();
    store.create(dst, owner, doc).unwrap();
    let notes = store.notes().unwrap();

    let applied = vec![AppliedLink {
        id: link_id,
        author: owner,
        op: NoteLinkOp::Assert {
            source: src,
            revision: src,
            target: dst,
            surface: "ref".to_owned(),
            pin: Some(dst),
        },
    }];

    let proj = project_links(&notes, &applied).unwrap();
    assert_eq!(proj.edges().len(), 1);
    assert_eq!(proj.links_from(src).len(), 1);
    assert_eq!(proj.backlinks_to(dst).len(), 1);

    let only_src: HashSet<Hash> = [src].into_iter().collect();
    assert!(proj.links_from_visible(src, &only_src).is_empty());

    let both: HashSet<Hash> = [src, dst].into_iter().collect();
    let page = proj.links_from_visible_page(src, &both, 10, None);
    assert_eq!(page.edges.len(), 1);
    assert!(!page.has_next);
}

#[test]
fn project_links_rejects_unknown_source_or_target() {
    let link = AppliedLink {
        id: Hash::new(b"bad-link"),
        author: [11u8; 32],
        op: NoteLinkOp::Assert {
            source: Hash::new(b"missing-src"),
            revision: Hash::new(b"missing-src"),
            target: Hash::new(b"missing-dst"),
            surface: "broken".to_owned(),
            pin: None,
        },
    };
    assert!(matches!(
        project_links(&[], &[link]),
        Err(LinkProjectionError::UnknownSource { .. })
    ));
}
