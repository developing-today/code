//! Integration tests pinning depth-bound folding (`TraversalMark::TruncatedDepth`)
//! without cursor minting in `id_core::graph::social_paging::traverse_page`.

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
fn depth_past_max_depth_folds_as_truncated_depth_with_no_cursor() {
    let objects: Vec<SocialObject> = (0..=4u32)
        .map(|i| SocialObject {
            object_id: oid(i),
            kind: if i == 0 {
                SocialObjectKind::Topic
            } else {
                SocialObjectKind::Comment
            },
            author: "a".to_owned(),
            created_claim: u64::from(i),
            parent_ref: i.checked_sub(1).map(oid),
            content_ref: oid(10_000 + i),
            schema_version: SOCIAL_SCHEMA_VERSION,
            succeeds_ref: None,
            target_ref: None,
        })
        .collect();

    let profile = TraversalProfile {
        max_depth: 2,
        ..TraversalProfile::default()
    };
    let page = traverse_page(&objects, &oid(0), &profile, |_| true, None).unwrap();
    assert!(page.cursor.is_none());
    assert_eq!(page.entries.len(), 4);
    assert_eq!(page.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(page.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(page.entries[2].mark, TraversalMark::Expanded);
    assert_eq!(page.entries[2].depth, 2);
    assert_eq!(page.entries[3].mark, TraversalMark::TruncatedDepth);
    assert_eq!(page.entries[3].depth, 3);
}
