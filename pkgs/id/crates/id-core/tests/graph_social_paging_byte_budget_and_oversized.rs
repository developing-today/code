//! Integration tests pinning byte-budget paging and `PagingError::ItemExceedsBudget`
//! in `id_core::graph::social_paging::traverse_page`.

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

fn obj(id: u32, parent: Option<u32>, author_len: usize) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: if parent.is_some() {
            SocialObjectKind::Comment
        } else {
            SocialObjectKind::Topic
        },
        author: "a".repeat(author_len),
        created_claim: 0,
        parent_ref: parent.map(oid),
        content_ref: oid(10_000 + id),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn byte_budget_splits_cleanly_and_oversized_item_errors() {
    // Each object with author_len = 36 costs 64 + 36 = 100 bytes.
    let objects = vec![obj(0, None, 36), obj(1, Some(0), 36), obj(2, Some(0), 36)];
    let tight = TraversalProfile {
        max_bytes: 200,
        ..TraversalProfile::default()
    };

    let p1 = traverse_page(&objects, &oid(0), &tight, |_| true, None).unwrap();
    assert_eq!(p1.entries.len(), 2);
    assert!(p1.cursor.is_some());

    let p2 = traverse_page(&objects, &oid(0), &tight, |_| true, p1.cursor).unwrap();
    assert_eq!(p2.entries.len(), 1);
    assert!(p2.cursor.is_none());

    // Single object exceeding max_bytes returns ItemExceedsBudget.
    let too_small = TraversalProfile {
        max_bytes: 99,
        ..TraversalProfile::default()
    };
    assert_eq!(
        traverse_page(&objects, &oid(0), &too_small, |_| true, None),
        Err(PagingError::ItemExceedsBudget)
    );
}
