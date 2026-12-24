#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::tag_claims::{Claim, TagScope};
use id_store::tag_index::TagIndex;
use p2panda_core::Hash;

#[test]
fn tag_index_queries_by_subject_name_value_and_author() {
    let subject_a = Hash::digest(b"subject-a");
    let subject_b = Hash::digest(b"subject-b");
    let author_1 = [1u8; 32];
    let author_2 = [2u8; 32];

    let claims = vec![
        Claim {
            id: Hash::digest(b"claim-1"),
            author: author_1,
            subject: subject_a,
            name: "status".to_owned(),
            value: Some("open".to_owned()),
            scope: TagScope::Shared,
        },
        Claim {
            id: Hash::digest(b"claim-2"),
            author: author_2,
            subject: subject_b,
            name: "pinned".to_owned(),
            value: None,
            scope: TagScope::Local,
        },
    ];

    let index = TagIndex::new(&claims);
    assert_eq!(index.len(), 2);
    assert!(!index.is_empty());

    assert_eq!(index.subject(&subject_a).len(), 1);
    assert_eq!(index.subject_name(&subject_a, "status").len(), 1);
    assert_eq!(
        index
            .subject_name_value(&subject_a, "status", Some("open"))
            .len(),
        1
    );
    assert!(
        index
            .subject_name_value(&subject_a, "status", Some("closed"))
            .is_empty()
    );

    assert_eq!(index.named("pinned").len(), 1);
    assert_eq!(index.value(None).len(), 1);
    assert_eq!(index.value_name(Some("open"), "status").len(), 1);
    assert_eq!(
        index
            .value_name_subject(Some("open"), "status", &subject_a)
            .len(),
        1
    );
    assert_eq!(index.author(&author_1).len(), 1);
    assert_eq!(index.author_name(&author_2, "pinned").len(), 1);
    assert_eq!(index.author_name_value(&author_2, "pinned", None).len(), 1);
}
