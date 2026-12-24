#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::search::{Term, ValueMatch, search, search_terms};
use id_store::tag_claims::{Claim, TagScope};
use p2panda_core::Hash;

#[test]
fn search_and_search_terms_filter_claims_accurately() {
    let subj_doc = Hash::digest(b"doc-subject");
    let subj_note = Hash::digest(b"note-subject");
    let alice = [10u8; 32];
    let bob = [20u8; 32];

    let claims = vec![
        Claim {
            id: Hash::digest(b"c1"),
            author: alice,
            subject: subj_doc,
            name: "topic".to_owned(),
            value: Some("rust".to_owned()),
            scope: TagScope::Shared,
        },
        Claim {
            id: Hash::digest(b"c2"),
            author: bob,
            subject: subj_note,
            name: "topic".to_owned(),
            value: None,
            scope: TagScope::Shared,
        },
    ];

    assert_eq!(search(&claims, "topic", ValueMatch::Any).len(), 2);
    assert_eq!(search(&claims, "topic", ValueMatch::Bare).len(), 1);
    let exact = search(&claims, "topic", ValueMatch::Exact("rust"));
    assert_eq!(exact.len(), 1);
    assert_eq!(exact[0].subject, subj_doc);

    let hits = search_terms(
        &claims,
        &[
            Term::Name {
                name: "topic",
                value: ValueMatch::Exact("rust"),
            },
            Term::Author(alice),
            Term::SubjectKind("document.put"),
        ],
        |h| {
            if *h == subj_doc {
                Some("document.put".to_owned())
            } else {
                Some("note.put".to_owned())
            }
        },
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].subject, subj_doc);
}
