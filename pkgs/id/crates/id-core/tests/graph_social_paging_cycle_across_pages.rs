//! Integration tests pinning lossless visited tracking across page boundaries
//! for cycles in `id_core::graph::social_paging::traverse_page`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind, TraversalMark, TraversalProfile};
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

#[test]
fn cycle_across_one_item_pages_terminates_with_back_reference() {
    let objects = vec![
        SocialObject {
            object_id: oid(0),
            kind: SocialObjectKind::Topic,
            author: "a".to_owned(),
            created_claim: 0,
            parent_ref: Some(oid(2)),
            content_ref: oid(100),
            schema_version: SOCIAL_SCHEMA_VERSION,
            succeeds_ref: None,
            target_ref: None,
        },
        SocialObject {
            object_id: oid(1),
            kind: SocialObjectKind::Comment,
            author: "a".to_owned(),
            created_claim: 1,
            parent_ref: Some(oid(0)),
            content_ref: oid(101),
            schema_version: SOCIAL_SCHEMA_VERSION,
            succeeds_ref: None,
            target_ref: None,
        },
        SocialObject {
            object_id: oid(2),
            kind: SocialObjectKind::Comment,
            author: "a".to_owned(),
            created_claim: 2,
            parent_ref: Some(oid(1)),
            content_ref: oid(102),
            schema_version: SOCIAL_SCHEMA_VERSION,
            succeeds_ref: None,
            target_ref: None,
        },
    ];
    let profile = TraversalProfile {
        max_visited: 1,
        ..TraversalProfile::default()
    };

    let mut cursor = None;
    let mut all = Vec::new();
    for _ in 0..10 {
        let page = traverse_page(&objects, &oid(0), &profile, |_| true, cursor).unwrap();
        all.extend(page.entries);
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert!(cursor.is_none());
    let marks: Vec<_> = all.iter().map(|e| (e.object_id, e.mark)).collect();
    assert_eq!(
        marks,
        vec![
            (oid(0), TraversalMark::Expanded),
            (oid(1), TraversalMark::Expanded),
            (oid(2), TraversalMark::Expanded),
            (oid(0), TraversalMark::BackReference),
        ]
    );
}
