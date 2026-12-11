//! Integration tests pinning `id_core::graph::social_paging::traverse_page`
//! node-budget paging, cursor accessors, and equivalence to unbounded `traverse`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind, TraversalProfile, traverse};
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
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: parent.map(oid),
        content_ref: oid(10_000 + id),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn multi_page_walk_matches_unbounded_traverse_and_exposes_cursor_state() {
    let objects: Vec<SocialObject> = std::iter::once(obj(0, None))
        .chain((1..=6).map(|i| obj(i, Some(0))))
        .collect();
    let profile = TraversalProfile {
        max_visited: 3,
        ..TraversalProfile::default()
    };

    let p1 = traverse_page(&objects, &oid(0), &profile, |_| true, None).unwrap();
    assert_eq!(p1.entries.len(), 3);
    let c1 = p1.cursor.as_ref().unwrap();
    assert_eq!(c1.root(), &oid(0));
    assert_eq!(c1.visited_count(), 3);
    assert_eq!(c1.pending(), 4);

    let p2 = traverse_page(&objects, &oid(0), &profile, |_| true, p1.cursor).unwrap();
    assert_eq!(p2.entries.len(), 3);
    assert_eq!(p2.cursor.as_ref().unwrap().visited_count(), 6);
    assert_eq!(p2.cursor.as_ref().unwrap().pending(), 1);

    let p3 = traverse_page(&objects, &oid(0), &profile, |_| true, p2.cursor).unwrap();
    assert_eq!(p3.entries.len(), 1);
    assert!(p3.cursor.is_none());

    let combined: Vec<_> = p1
        .entries
        .into_iter()
        .chain(p2.entries)
        .chain(p3.entries)
        .collect();
    let full = traverse(&objects, &oid(0), &TraversalProfile::default(), |_| true);
    assert_eq!(combined, full.entries);
}
