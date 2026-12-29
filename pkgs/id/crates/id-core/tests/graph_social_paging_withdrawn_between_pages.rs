//! Integration tests pinning `TraversalPage::missing` when a pending object
//! becomes unauthorized between pages in `id_core::graph::social_paging`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind, TraversalProfile};
use id_core::graph::social_envelope::SOCIAL_SCHEMA_VERSION;
use id_core::graph::social_paging::traverse_page;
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
fn withdrawn_child_is_listed_in_missing_and_its_subtree_is_not_followed() {
    // 0 -> 1, 0 -> 2 -> 20, 0 -> 3.
    let objects = vec![
        obj(0, None),
        obj(1, Some(0)),
        obj(2, Some(0)),
        obj(20, Some(2)),
        obj(3, Some(0)),
    ];
    let profile = TraversalProfile {
        max_visited: 2,
        ..TraversalProfile::default()
    };
    let first = traverse_page(&objects, &oid(0), &profile, |_| true, None).unwrap();
    assert_eq!(first.entries.len(), 2);
    assert_eq!(first.missing, [] as [id_core::social_object::ObjectRef; 0]);

    // Withdraw 2 before resuming: 2 appears in missing, 20 is never visited, 3 is expanded.
    let second = traverse_page(
        &objects,
        &oid(0),
        &profile,
        |o| o.object_id != oid(2),
        first.cursor,
    )
    .unwrap();
    assert_eq!(second.missing, vec![oid(2)]);
    let ids: Vec<_> = second.entries.iter().map(|e| e.object_id).collect();
    assert_eq!(ids, vec![oid(3)]);
    assert!(second.cursor.is_none());
}
