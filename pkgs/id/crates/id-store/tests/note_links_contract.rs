#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::note_links::{
    LINK_KIND, LinkProjection, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp, check_note_link_op,
    is_note_link_kind,
};
use p2panda_core::Hash;

#[test]
fn note_link_kind_and_op_validation() {
    assert_eq!(LINK_KIND, "note.link");
    assert_eq!(MAX_SURFACE_BYTES, 512);
    assert!(is_note_link_kind(LINK_KIND));
    assert!(!is_note_link_kind("note.other"));

    let valid = NoteLinkOp::Assert {
        source: Hash::digest(b"src"),
        revision: Hash::digest(b"rev"),
        target: Hash::digest(b"dst"),
        surface: "see related".to_owned(),
        pin: None,
    };
    assert!(check_note_link_op(LINK_KIND, &valid).is_ok());
    assert!(matches!(
        check_note_link_op("wrong.kind", &valid),
        Err(NoteLinkError::KindMismatch { .. })
    ));

    let empty_surface = NoteLinkOp::Assert {
        source: Hash::digest(b"src"),
        revision: Hash::digest(b"rev"),
        target: Hash::digest(b"dst"),
        surface: String::new(),
        pin: None,
    };
    assert!(matches!(
        check_note_link_op(LINK_KIND, &empty_surface),
        Err(NoteLinkError::Field(_))
    ));

    let long_surface = NoteLinkOp::Assert {
        source: Hash::digest(b"src"),
        revision: Hash::digest(b"rev"),
        target: Hash::digest(b"dst"),
        surface: "a".repeat(MAX_SURFACE_BYTES + 1),
        pin: None,
    };
    assert!(matches!(
        check_note_link_op(LINK_KIND, &long_surface),
        Err(NoteLinkError::Field(_))
    ));
}

#[test]
fn empty_link_projection_returns_empty_queries() {
    let proj = LinkProjection::default();
    let id = Hash::digest(b"n1");
    assert!(proj.edges().is_empty());
    assert!(proj.links_from(id).is_empty());
    assert!(proj.backlinks_to(id).is_empty());
}
