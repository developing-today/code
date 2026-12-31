//! Spec-derived table tests for `id_core::discovery_search`.
//!
//! Covers `search_local_exact`, `unavailable_response`, `open_exact_revision`,
//! and `hosted_model_context` fail-closed grant and budget enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::discovery_search::{
    EgressError, HostedModelGrant, OpenError, ReaderScope, SearchDocument, SearchRequest,
    SearchStatus, SourceLink, SourceRevision, hosted_model_context, open_exact_revision,
    search_local_exact, unavailable_response,
};

fn rev(source_id: &str, revision_id: &str) -> SourceRevision {
    SourceRevision {
        source_id: source_id.to_owned(),
        revision_id: revision_id.to_owned(),
    }
}

fn scope(reader_id: &str, epoch: u64, revs: &[SourceRevision], edges: &[&str]) -> ReaderScope {
    ReaderScope {
        reader_id: reader_id.to_owned(),
        policy_epoch: epoch,
        allowed_revisions: revs.iter().cloned().collect::<BTreeSet<_>>(),
        allowed_edges: edges.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn sample_corpus() -> Vec<SearchDocument> {
    vec![
        SearchDocument {
            source: rev("doc-b", "r1"),
            text: "rust deterministic search".to_owned(),
            current: true,
            provenance_id: "prov-b1".to_owned(),
            links: vec![
                SourceLink {
                    edge_id: "edge-allowed".to_owned(),
                    target: rev("doc-secret", "r1"),
                    provenance_id: "prov-edge-1".to_owned(),
                },
                SourceLink {
                    edge_id: "edge-denied".to_owned(),
                    target: rev("doc-a", "r1"),
                    provenance_id: "prov-edge-2".to_owned(),
                },
            ],
        },
        SearchDocument {
            source: rev("doc-a", "r1"),
            text: "rust deterministic search".to_owned(),
            current: true,
            provenance_id: "prov-a1".to_owned(),
            links: Vec::new(),
        },
        SearchDocument {
            source: rev("doc-secret", "r1"),
            text: "rust deterministic search secret".to_owned(),
            current: true,
            provenance_id: "prov-s1".to_owned(),
            links: Vec::new(),
        },
    ]
}

#[test]
fn search_local_exact_filters_before_ranking_and_orders_deterministically() {
    let corpus = sample_corpus();
    let reader = scope(
        "reader-1",
        7,
        &[rev("doc-b", "r1"), rev("doc-a", "r1")],
        &["edge-allowed"],
    );
    let req = SearchRequest {
        query: "rust search".to_owned(),
        reader,
        generation: "gen-1".to_owned(),
        limit: 10,
    };

    let resp = search_local_exact(&corpus, &req);
    assert_eq!(resp.status, SearchStatus::Ready);
    assert_eq!(resp.hits.len(), 2);
    // Equal score ties break by SourceRevision order: doc-a before doc-b.
    assert_eq!(resp.hits[0].source, rev("doc-a", "r1"));
    assert_eq!(resp.hits[1].source, rev("doc-b", "r1"));
    // Permitted edges require both allowed_edges and readable target; doc-secret is unreadable.
    assert!(resp.hits[1].permitted_links.is_empty());
}

#[test]
fn open_exact_revision_error_matrix() {
    let corpus = sample_corpus();
    let reader = scope("reader-1", 7, &[rev("doc-a", "r1")], &[]);
    let req = SearchRequest {
        query: "rust".to_owned(),
        reader: reader.clone(),
        generation: "gen-1".to_owned(),
        limit: 5,
    };
    let resp = search_local_exact(&corpus, &req);
    let hit = resp.hits[0].clone();

    let opened = open_exact_revision(&resp, &hit, &reader, "gen-1", &corpus)
        .expect("exact revision opens cleanly");
    assert_eq!(opened.source, rev("doc-a", "r1"));
    assert_eq!(opened.provenance_id, "prov-a1");

    // Policy epoch change invalidates prior hit.
    let newer_epoch = scope("reader-1", 8, &[rev("doc-a", "r1")], &[]);
    assert_eq!(
        open_exact_revision(&resp, &hit, &newer_epoch, "gen-1", &corpus),
        Err(OpenError::PolicyChanged)
    );

    // Corpus generation change invalidates prior hit.
    assert_eq!(
        open_exact_revision(&resp, &hit, &reader, "gen-2", &corpus),
        Err(OpenError::GenerationChanged)
    );

    // Unavailable response cannot open any hit.
    let unavail = unavailable_response(&req, "atlas", "offline");
    assert_eq!(
        unavail.status,
        SearchStatus::Unavailable {
            provider: "atlas".to_owned(),
            reason: "offline".to_owned(),
        }
    );
    assert_eq!(
        open_exact_revision(&unavail, &hit, &reader, "gen-1", &corpus),
        Err(OpenError::ProviderUnavailable {
            provider: "atlas".to_owned(),
            reason: "offline".to_owned(),
        })
    );

    // Retired revision fails closed.
    let mut retired_corpus = corpus.clone();
    retired_corpus[1].current = false;
    assert_eq!(
        open_exact_revision(&resp, &hit, &reader, "gen-1", &retired_corpus),
        Err(OpenError::Retired)
    );
}

#[test]
fn hosted_model_context_enforces_grant_and_budget_fail_closed() {
    let corpus = sample_corpus();
    let reader = scope("reader-1", 7, &[rev("doc-a", "r1")], &[]);
    let req = SearchRequest {
        query: "rust".to_owned(),
        reader: reader.clone(),
        generation: "gen-1".to_owned(),
        limit: 5,
    };
    let resp = search_local_exact(&corpus, &req);
    let selected = resp.hits.clone();

    let valid_grant = HostedModelGrant {
        reader_id: "reader-1".to_owned(),
        policy_epoch: 7,
        provider: "gemini".to_owned(),
        revisions: [rev("doc-a", "r1")].into_iter().collect(),
        max_text_bytes: 128,
    };

    let ctx = hosted_model_context(
        &resp,
        &selected,
        &reader,
        "gen-1",
        "gemini",
        &valid_grant,
        &corpus,
    )
    .expect("valid grant succeeds");
    assert_eq!(ctx.entries.len(), 1);
    assert_eq!(ctx.entries[0].source, rev("doc-a", "r1"));
    assert_eq!(ctx.entries[0].provenance_id, "prov-a1");

    // Empty selection fails closed.
    assert_eq!(
        hosted_model_context(
            &resp,
            &[],
            &reader,
            "gen-1",
            "gemini",
            &valid_grant,
            &corpus
        ),
        Err(EgressError::Empty)
    );

    // Wrong reader, epoch, provider, missing grant, and tight budget all fail closed.
    let mut wrong_reader = valid_grant.clone();
    wrong_reader.reader_id = "reader-2".to_owned();
    assert_eq!(
        hosted_model_context(
            &resp,
            &selected,
            &reader,
            "gen-1",
            "gemini",
            &wrong_reader,
            &corpus
        ),
        Err(EgressError::WrongReader)
    );

    let mut wrong_epoch = valid_grant.clone();
    wrong_epoch.policy_epoch = 6;
    assert_eq!(
        hosted_model_context(
            &resp,
            &selected,
            &reader,
            "gen-1",
            "gemini",
            &wrong_epoch,
            &corpus
        ),
        Err(EgressError::WrongEpoch)
    );

    let mut wrong_provider = valid_grant.clone();
    wrong_provider.provider = "other-provider".to_owned();
    assert_eq!(
        hosted_model_context(
            &resp,
            &selected,
            &reader,
            "gen-1",
            "gemini",
            &wrong_provider,
            &corpus
        ),
        Err(EgressError::WrongProvider)
    );

    let mut ungranted = valid_grant.clone();
    ungranted.revisions.clear();
    assert_eq!(
        hosted_model_context(
            &resp, &selected, &reader, "gen-1", "gemini", &ungranted, &corpus
        ),
        Err(EgressError::NotGranted)
    );

    let mut over_budget = valid_grant.clone();
    over_budget.max_text_bytes = 4;
    assert_eq!(
        hosted_model_context(
            &resp,
            &selected,
            &reader,
            "gen-1",
            "gemini",
            &over_budget,
            &corpus
        ),
        Err(EgressError::OverBudget {
            needed: "rust deterministic search".len(),
            limit: 4,
        })
    );
}
