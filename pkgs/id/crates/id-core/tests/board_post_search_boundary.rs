//! The search-side half of the Alice/Bea/Cy board-post proof fixture (#22922).
//!
//! One board post holds a pinned sketch and an editable note. Alice authors
//! both. Bea may edit the note and view the sketch. Cy may read the note
//! alone. A local node and an independently hosted node receive the same
//! signed inputs in different orders, and every reader must get the same
//! answers from both. The steps follow `book/research/implementation-plan.md`
//! ("One end-to-end proof"); the design record for this issue says which of
//! them this file checks and which belong to other components.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;

use id_core::discovery_search::{
    EgressError, HostedModelGrant, OpenError, ReaderScope, SearchDocument, SearchRequest,
    SearchResponse, SearchStatus, SourceLink, SourceRevision, hosted_model_context,
    open_exact_revision, search_local_exact, unavailable_response,
};

const POST: &str = "post:board-1";
const NOTE: &str = "note:board-1";
const SKETCH: &str = "sketch:board-1";

fn rev(source: &str, revision: &str) -> SourceRevision {
    SourceRevision {
        source_id: source.to_owned(),
        revision_id: revision.to_owned(),
    }
}

fn link(edge: &str, target: SourceRevision) -> SourceLink {
    SourceLink {
        edge_id: edge.to_owned(),
        target,
        provenance_id: format!("prov:{edge}"),
    }
}

fn doc(
    source: SourceRevision,
    text: &str,
    current: bool,
    links: Vec<SourceLink>,
) -> SearchDocument {
    SearchDocument {
        provenance_id: format!("prov:{}@{}", source.source_id, source.revision_id),
        source,
        text: text.to_owned(),
        current,
        links,
    }
}

/// The history after step 1: Alice published the post, the pinned sketch and
/// the first note revision.
fn published() -> Vec<SearchDocument> {
    vec![
        doc(
            rev(POST, "p1"),
            "board post launch plan",
            true,
            vec![
                link("edge:pin-sketch", rev(SKETCH, "s1")),
                link("edge:holds-note", rev(NOTE, "n1")),
            ],
        ),
        // The sketch matches more query terms than anything else, so a filter
        // applied after ranking would let it crowd out the note for Cy.
        doc(
            rev(SKETCH, "s1"),
            "launch plan sketch thumbnail launch board",
            true,
            Vec::new(),
        ),
        doc(
            rev(NOTE, "n1"),
            "launch note draft",
            true,
            vec![link("edge:note-cites-sketch", rev(SKETCH, "s1"))],
        ),
    ]
}

/// Step 2 before reconnection settles: Bea's offline edit and Alice's new
/// revision are both current heads of the note.
fn diverged() -> Vec<SearchDocument> {
    let mut corpus: Vec<SearchDocument> = published()
        .into_iter()
        .map(|mut document| {
            if document.source.source_id == NOTE {
                document.current = false;
            }
            document
        })
        .collect();
    corpus.push(doc(
        rev(NOTE, "n2-bea"),
        "launch note bea offline edit",
        true,
        Vec::new(),
    ));
    corpus.push(doc(
        rev(NOTE, "n2-alice"),
        "launch note alice revision",
        true,
        Vec::new(),
    ));
    corpus
}

/// Step 2 after the merge decision: one merged revision is current and both
/// branch heads are retired but kept.
fn merged() -> Vec<SearchDocument> {
    let mut corpus: Vec<SearchDocument> = diverged()
        .into_iter()
        .map(|mut document| {
            if document.source.source_id == NOTE {
                document.current = false;
            }
            document
        })
        .collect();
    corpus.push(doc(
        rev(NOTE, "n3"),
        "launch note merged by alice",
        true,
        Vec::new(),
    ));
    corpus
}

fn note_revisions() -> Vec<SourceRevision> {
    ["n1", "n2-bea", "n2-alice", "n3"]
        .iter()
        .map(|revision| rev(NOTE, revision))
        .collect()
}

fn scope(reader: &str, epoch: u64, revisions: Vec<SourceRevision>, edges: &[&str]) -> ReaderScope {
    ReaderScope {
        reader_id: reader.to_owned(),
        policy_epoch: epoch,
        allowed_revisions: revisions.into_iter().collect(),
        allowed_edges: edges.iter().map(|edge| (*edge).to_owned()).collect(),
    }
}

const ALL_EDGES: [&str; 3] = [
    "edge:pin-sketch",
    "edge:holds-note",
    "edge:note-cites-sketch",
];

fn alice() -> ReaderScope {
    let mut revisions = note_revisions();
    revisions.push(rev(POST, "p1"));
    revisions.push(rev(SKETCH, "s1"));
    scope("alice", 1, revisions, &ALL_EDGES)
}

fn bea(epoch: u64, sketch: bool) -> ReaderScope {
    let mut revisions = note_revisions();
    revisions.push(rev(POST, "p1"));
    if sketch {
        revisions.push(rev(SKETCH, "s1"));
    }
    scope("bea", epoch, revisions, &ALL_EDGES)
}

/// Cy reads the note alone. Cy is even handed the edge ids, to show that an
/// edge whose target is hidden still never appears.
fn cy() -> ReaderScope {
    scope("cy", 1, note_revisions(), &ALL_EDGES)
}

fn search(corpus: &[SearchDocument], reader: &ReaderScope, generation: &str) -> SearchResponse {
    search_local_exact(
        corpus,
        &SearchRequest {
            query: "launch plan sketch note".to_owned(),
            reader: reader.clone(),
            generation: generation.to_owned(),
            limit: 10,
        },
    )
}

fn sources(response: &SearchResponse) -> Vec<SourceRevision> {
    response.hits.iter().map(|hit| hit.source.clone()).collect()
}

/// The hosted node receives the same signed inputs in another order, and an
/// adapter view may repeat a row.
fn hosted_copy(corpus: &[SearchDocument]) -> Vec<SearchDocument> {
    let mut copy: Vec<SearchDocument> = corpus.iter().rev().cloned().collect();
    if let Some(first) = corpus.first() {
        copy.push(first.clone());
    }
    copy
}

#[test]
fn step1_restart_and_hosted_node_give_every_reader_the_same_answer() {
    let local = published();
    let hosted = hosted_copy(&local);
    for reader in [alice(), bea(1, true), cy()] {
        let before = search(&local, &reader, "g1");
        let after_restart = search(&published(), &reader, "g1");
        assert_eq!(before, after_restart, "{}", reader.reader_id);
        assert_eq!(
            before,
            search(&hosted, &reader, "g1"),
            "{}",
            reader.reader_id
        );
        assert_eq!(before.status, SearchStatus::Ready);
    }
}

#[test]
fn step2_cy_sees_only_the_note_and_no_protected_edge() {
    let corpus = published();
    let response = search(&corpus, &cy(), "g1");
    assert_eq!(sources(&response), vec![rev(NOTE, "n1")]);
    let note = response.hits.first().unwrap();
    assert!(note.permitted_links.is_empty(), "the sketch edge leaked");

    // Bea's view of the same post carries the sketch pin and the note link.
    let bea_view = search(&corpus, &bea(1, true), "g1");
    let post = bea_view
        .hits
        .iter()
        .find(|hit| hit.source == rev(POST, "p1"))
        .unwrap();
    let edges: BTreeSet<&str> = post
        .permitted_links
        .iter()
        .map(|edge| edge.edge_id.as_str())
        .collect();
    assert_eq!(
        edges,
        BTreeSet::from(["edge:holds-note", "edge:pin-sketch"])
    );

    // A hit minted for Bea cannot be opened under Cy's scope.
    let sketch_hit = bea_view
        .hits
        .iter()
        .find(|hit| hit.source == rev(SKETCH, "s1"))
        .unwrap();
    assert_eq!(
        open_exact_revision(&bea_view, sketch_hit, &cy(), "g1", &corpus),
        Err(OpenError::NotPermitted)
    );
}

#[test]
fn step2_hidden_rows_do_not_crowd_cy_out_of_a_short_page() {
    let corpus = published();
    let response = search_local_exact(
        &corpus,
        &SearchRequest {
            query: "launch plan sketch note".to_owned(),
            reader: cy(),
            generation: "g1".to_owned(),
            limit: 1,
        },
    );
    assert_eq!(sources(&response), vec![rev(NOTE, "n1")]);
}

#[test]
fn step2_branches_and_merge_keep_one_stable_hit_per_source() {
    let corpus = diverged();
    let response = search(&corpus, &bea(1, true), "g2");
    let notes: Vec<SourceRevision> = sources(&response)
        .into_iter()
        .filter(|source| source.source_id == NOTE)
        .collect();
    // Search shows one candidate per source. Between equal scores the stable
    // revision order decides, on both nodes.
    assert_eq!(notes.len(), 1);
    assert_eq!(response, search(&hosted_copy(&corpus), &bea(1, true), "g2"));

    // After the merge, a pre-merge hit cannot be opened under the new
    // generation, and the old branch head reads as retired.
    let merged_corpus = merged();
    let note_hit = response
        .hits
        .iter()
        .find(|hit| hit.source.source_id == NOTE)
        .unwrap();
    assert_eq!(
        open_exact_revision(&response, note_hit, &bea(1, true), "g3", &merged_corpus),
        Err(OpenError::GenerationChanged)
    );
    assert_eq!(
        open_exact_revision(&response, note_hit, &bea(1, true), "g2", &merged_corpus),
        Err(OpenError::Retired)
    );
    let after = search(&merged_corpus, &cy(), "g3");
    assert_eq!(sources(&after), vec![rev(NOTE, "n3")]);
}

#[test]
fn step3_revoking_bea_media_read_applies_to_new_requests() {
    let corpus = merged();
    let before = search(&corpus, &bea(1, true), "g3");
    let sketch_hit = before
        .hits
        .iter()
        .find(|hit| hit.source == rev(SKETCH, "s1"))
        .unwrap()
        .clone();
    let revoked = bea(2, false);

    // A result produced before the revocation cannot fetch content after it.
    assert_eq!(
        open_exact_revision(&before, &sketch_hit, &revoked, "g3", &corpus),
        Err(OpenError::PolicyChanged)
    );

    // New searches neither rank the sketch nor show the pin edge to it.
    let after = search(&corpus, &revoked, "g3");
    assert!(!sources(&after).contains(&rev(SKETCH, "s1")));
    let post = after
        .hits
        .iter()
        .find(|hit| hit.source == rev(POST, "p1"))
        .unwrap();
    assert!(
        post.permitted_links
            .iter()
            .all(|edge| edge.edge_id != "edge:pin-sketch")
    );

    // A model grant minted under the old epoch no longer sends anything.
    let grant = HostedModelGrant {
        reader_id: "bea".to_owned(),
        policy_epoch: 1,
        provider: "example-provider".to_owned(),
        revisions: BTreeSet::from([rev(POST, "p1"), rev(SKETCH, "s1")]),
        max_text_bytes: 4096,
    };
    assert_eq!(
        hosted_model_context(
            &after,
            &[post.clone()],
            &revoked,
            "g3",
            "example-provider",
            &grant,
            &corpus
        ),
        Err(EgressError::WrongEpoch)
    );
}

#[test]
fn step4_an_unavailable_provider_is_not_an_empty_answer() {
    let request = SearchRequest {
        query: "launch".to_owned(),
        reader: cy(),
        generation: "g3".to_owned(),
        limit: 10,
    };
    let unavailable = unavailable_response(&request, "hosted-node", "reply lost");
    let ready = search_local_exact(&merged(), &request);
    assert_ne!(unavailable.status, ready.status);
    let hit = ready.hits.first().unwrap();
    assert_eq!(
        open_exact_revision(&unavailable, hit, &cy(), "g3", &merged()),
        Err(OpenError::ProviderUnavailable {
            provider: "hosted-node".to_owned(),
            reason: "reply lost".to_owned(),
        })
    );
}

#[test]
fn step5_discarding_and_rebuilding_the_projection_recovers_the_same_answers() {
    let corpus = merged();
    let rebuilt = hosted_copy(&corpus);
    for reader in [alice(), bea(1, true), bea(2, false), cy()] {
        let original = search(&corpus, &reader, "g3");
        let again = search(&rebuilt, &reader, "g3");
        assert_eq!(
            original, again,
            "{} epoch {}",
            reader.reader_id, reader.policy_epoch
        );
        // Every hit from the rebuilt projection opens against the original rows.
        for hit in &again.hits {
            assert!(open_exact_revision(&again, hit, &reader, "g3", &corpus).is_ok());
        }
    }
}
