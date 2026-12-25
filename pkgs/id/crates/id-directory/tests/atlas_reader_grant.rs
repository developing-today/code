//! Composition proof for Atlas reader access through ID sessions and grants.
//!
//! Oracle: B's current ID session resolves to reader B; the existing grant
//! authorizes exactly note-a@r2; reader-scoped search returns and opens that
//! revision while the same query never returns A's unshared note-b@r1.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use id_core::discovery_search::{
    ReaderScope, SearchDocument, SearchRequest, SourceRevision, open_exact_revision,
    search_local_exact,
};
use id_directory::directory_auth::{DirectoryAuth, Principal};
use id_grants::{
    AccessRequest, Decision, Duration, Grant, GrantId, GrantSet, Operation, Requester, Scope,
    Subject,
};

const NOW: u64 = 1_000;

fn revision(source_id: &str, revision_id: &str) -> SourceRevision {
    SourceRevision {
        source_id: source_id.to_owned(),
        revision_id: revision_id.to_owned(),
    }
}

fn document(source_id: &str, revision_id: &str, text: &str, current: bool) -> SearchDocument {
    SearchDocument {
        source: revision(source_id, revision_id),
        text: text.to_owned(),
        current,
        provenance_id: format!("pub-{source_id}-{revision_id}"),
        links: Vec::new(),
    }
}

#[test]
fn reader_session_searches_and_opens_only_the_revision_granted_to_it() {
    let mut sessions = DirectoryAuth::default();
    let owner_session = sessions
        .open_session(Principal::Account("reader-a".to_owned()), NOW)
        .unwrap();
    let reader_session = sessions
        .open_session(Principal::Account("reader-b".to_owned()), NOW)
        .unwrap();
    let Some(Principal::Account(owner_id)) = sessions.principal(&owner_session, NOW) else {
        panic!("the current ID session must resolve to its account");
    };
    let Some(Principal::Account(reader_id)) = sessions.principal(&reader_session, NOW) else {
        panic!("the current ID session must resolve to its account");
    };

    let mut grants = GrantSet::new();
    let grant_id = GrantId("reader-a-note-a-r2-to-reader-b".to_owned());
    grants
        .insert_root(Grant {
            id: grant_id.clone(),
            issuer: owner_id.clone(),
            subject: Subject::Identity(reader_id.clone()),
            scopes: BTreeSet::from([Scope::Object("note-a@r2".to_owned())]),
            operations: BTreeSet::from([Operation::Read]),
            duration: Duration::Standing,
            delegation: Default::default(),
            parent: None,
        })
        .unwrap();

    let documents = vec![
        document(
            "note-b",
            "r1",
            "The orchard ledger has an unshared draft.",
            true,
        ),
        document(
            "note-a",
            "r2",
            "The orchard ledger records spring grafts.",
            true,
        ),
    ];
    let owner_scope = ReaderScope {
        reader_id: owner_id.clone(),
        policy_epoch: 1,
        allowed_revisions: BTreeSet::from([revision("note-a", "r2"), revision("note-b", "r1")]),
        allowed_edges: BTreeSet::new(),
    };
    let owner_request = SearchRequest {
        query: "orchard".to_owned(),
        reader: owner_scope.clone(),
        generation: "atlas-notes-test-v1".to_owned(),
        limit: 10,
    };
    let owner_response = search_local_exact(&documents, &owner_request);
    assert_eq!(owner_response.hits.len(), 2);
    let requester = Requester {
        identity: reader_id.clone(),
        groups: BTreeSet::new(),
    };
    let shared = revision("note-a", "r2");
    assert_eq!(
        grants.authorize_rooted_in(
            &AccessRequest {
                requester: Some(&requester),
                object: "note-a@r2",
                collection: None,
                operation: Operation::Read,
                now: NOW,
            },
            &owner_id,
        ),
        Decision::Allow(grant_id)
    );
    let allowed_revisions: BTreeSet<_> = documents
        .iter()
        .filter_map(|document| {
            let object = format!(
                "{}@{}",
                document.source.source_id, document.source.revision_id
            );
            matches!(
                grants.authorize_rooted_in(
                    &AccessRequest {
                        requester: Some(&requester),
                        object: &object,
                        collection: None,
                        operation: Operation::Read,
                        now: NOW,
                    },
                    &owner_id,
                ),
                Decision::Allow(_)
            )
            .then(|| document.source.clone())
        })
        .collect();
    assert_eq!(allowed_revisions, BTreeSet::from([shared.clone()]));
    let reader_scope = ReaderScope {
        reader_id,
        policy_epoch: 1,
        allowed_revisions,
        allowed_edges: BTreeSet::new(),
    };
    let request = SearchRequest {
        query: "orchard".to_owned(),
        reader: reader_scope.clone(),
        generation: "atlas-notes-test-v1".to_owned(),
        limit: 10,
    };
    let response = search_local_exact(&documents, &request);

    assert_eq!(response.hits.len(), 1);
    assert_eq!(response.hits[0].source, shared);
    assert!(
        !response
            .hits
            .iter()
            .any(|hit| hit.source == revision("note-b", "r1"))
    );
    let opened = open_exact_revision(
        &response,
        &response.hits[0],
        &reader_scope,
        "atlas-notes-test-v1",
        &documents,
    )
    .unwrap();
    assert_eq!(opened.source, revision("note-a", "r2"));
    assert_eq!(opened.text, "The orchard ledger records spring grafts.");
}
