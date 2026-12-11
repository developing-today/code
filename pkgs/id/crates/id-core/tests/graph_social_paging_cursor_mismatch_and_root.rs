//! Integration tests pinning `PagingError::{MissingRoot, CursorMismatch}` and
//! `Display` strings in `id_core::graph::social_paging`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind, TraversalProfile};
use id_core::graph::social_envelope::SOCIAL_SCHEMA_VERSION;
use id_core::graph::social_paging::{PagingError, traverse_page};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn oid(n: u32) -> ObjectRef {
    let mut d = [0u8; 32];
    d[..4].copy_from_slice(&n.to_be_bytes());
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        d,
    )))
}

fn obj(id: u32, parent: Option<u32>) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: if parent.is_some() {
            SocialObjectKind::Comment
        } else {
            SocialObjectKind::Topic
        },
        author: "a".to_owned(),
        created_claim: 0,
        parent_ref: parent.map(oid),
        content_ref: oid(10_000 + id),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn missing_root_cursor_mismatch_and_display_messages_are_pinned() {
    let objects = vec![obj(0, None), obj(1, Some(0)), obj(2, Some(0))];
    let p_two = TraversalProfile {
        max_visited: 2,
        ..TraversalProfile::default()
    };

    // Absent root and unauthorized root both yield MissingRoot.
    assert_eq!(
        traverse_page(&objects, &oid(99), &p_two, |_| true, None),
        Err(PagingError::MissingRoot)
    );
    assert_eq!(
        traverse_page(&objects, &oid(0), &p_two, |o| o.object_id != oid(0), None),
        Err(PagingError::MissingRoot)
    );

    let cursor = traverse_page(&objects, &oid(0), &p_two, |_| true, None)
        .unwrap()
        .cursor
        .unwrap();

    // Different root or different profile yields CursorMismatch.
    assert_eq!(
        traverse_page(&objects, &oid(1), &p_two, |_| true, Some(cursor.clone())),
        Err(PagingError::CursorMismatch)
    );
    let p_three = TraversalProfile {
        max_visited: 3,
        ..p_two
    };
    assert_eq!(
        traverse_page(&objects, &oid(0), &p_three, |_| true, Some(cursor)),
        Err(PagingError::CursorMismatch)
    );

    assert_eq!(
        PagingError::MissingRoot.to_string(),
        "traversal root is missing or not authorized"
    );
    assert_eq!(
        PagingError::CursorMismatch.to_string(),
        "traversal cursor does not belong to this walk"
    );
    assert_eq!(
        PagingError::ItemExceedsBudget.to_string(),
        "one object exceeds the page byte budget"
    );
}
