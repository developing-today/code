//! Reader-scoped local search contract for the ID / Atlas integration.
//!
//! This is the exact local reference path for an isolated notebook corpus.
//! It filters by the reader's permitted source revisions before scoring,
//! orders ties by stable source identity, and carries the policy and index
//! generations needed to refuse a stale open. Atlas adapters and both ID
//! hosts can share this request/result shape without sharing a renderer.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One immutable source revision with a stable identity across hosts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRevision {
    /// Stable logical identity of the note or other source object.
    pub source_id: String,
    /// Exact immutable revision to display or open.
    pub revision_id: String,
}

/// A one-hop graph edge associated with a result.
///
/// Edges are kept separate from ranked hits. A hidden or inferred edge must
/// never be used to explain why a result matched.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceLink {
    /// Stable identity of the published assertion.
    pub edge_id: String,
    /// Exact permitted target revision.
    pub target: SourceRevision,
    /// Publication/provenance record for this edge.
    pub provenance_id: String,
}

/// The reader's current authorization view for one query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReaderScope {
    /// Stable identity of the reader or reader-scoped view.
    pub reader_id: String,
    /// Monotonic policy generation. A change invalidates old results.
    pub policy_epoch: u64,
    /// Revisions whose text this reader may search and open.
    pub allowed_revisions: BTreeSet<SourceRevision>,
    /// Edges whose existence this reader may inspect.
    pub allowed_edges: BTreeSet<String>,
}

/// A corpus row supplied by the local snapshot or a pinned Atlas adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchDocument {
    /// Exact source revision represented by this row.
    pub source: SourceRevision,
    /// Searchable local text. The exact local path never sends this to a model.
    pub text: String,
    /// Whether this is the source's current, openable revision.
    pub current: bool,
    /// Stable publication/provenance identity for the indexed row.
    pub provenance_id: String,
    /// Candidate one-hop edges; the reader scope filters these separately.
    pub links: Vec<SourceLink>,
}

/// A host-neutral request shared by text and web surfaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    /// Terms to find in the exact local corpus.
    pub query: String,
    /// Current reader policy. It is evaluated before ranking.
    pub reader: ReaderScope,
    /// Pinned corpus/index generation used by this query.
    pub generation: String,
    /// Maximum number of ranked results.
    pub limit: usize,
}

/// Whether retrieval returned a result set or the provider was unavailable.
///
/// `Ready` with an empty result list is a real no-match result. It is distinct
/// from `Unavailable`, which lets each host show an offline/provider state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SearchStatus {
    /// The selected local retrieval path completed, including zero matches.
    Ready,
    /// No result set was produced by the named provider.
    Unavailable {
        /// Provider or path that could not answer.
        provider: String,
        /// Stable, user-displayable explanation.
        reason: String,
    },
}

/// A ranked result with the exact source and authorization stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchHit {
    /// Exact source identity and revision; never a local index row number.
    pub source: SourceRevision,
    /// Number of distinct query terms present in the source text.
    pub score: u32,
    /// Terms that explain this match.
    pub matched_terms: Vec<String>,
    /// Stable publication/provenance identity for the source revision.
    pub provenance_id: String,
    /// Permitted one-hop links, separate from ranked results.
    pub permitted_links: Vec<SourceLink>,
    /// Reader and policy generation that authorized this result.
    pub reader_id: String,
    /// Policy generation that authorized this result.
    pub policy_epoch: u64,
    /// Corpus generation used to compute this result.
    pub generation: String,
}

/// The response shared by both ID hosts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchResponse {
    /// Explicit success/unavailable state.
    pub status: SearchStatus,
    /// Reader and policy generation used for the request.
    pub reader_id: String,
    /// Policy generation used for the request.
    pub policy_epoch: u64,
    /// Corpus generation used for the request.
    pub generation: String,
    /// Results in the stable order chosen by the shared core.
    pub hits: Vec<SearchHit>,
}

/// An opened exact source revision after the current policy is rechecked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedRevision {
    /// Exact source identity and revision.
    pub source: SourceRevision,
    /// Source text, returned only after policy and revision checks pass.
    pub text: String,
    /// Provenance identity for the opened revision.
    pub provenance_id: String,
}

/// Why a prior result could not be opened under current state.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum OpenError {
    /// The provider returned no result set.
    #[error("search provider {provider} is unavailable: {reason}")]
    ProviderUnavailable {
        /// Provider that could not answer.
        provider: String,
        /// Provider's explanation.
        reason: String,
    },
    /// The reader's policy changed after the search.
    #[error("reader policy changed after this result was produced")]
    PolicyChanged,
    /// The indexed corpus changed after the search.
    #[error("search generation changed after this result was produced")]
    GenerationChanged,
    /// The hit was not part of this response.
    #[error("result does not belong to this search response")]
    InvalidResult,
    /// Current policy does not permit the exact source revision.
    #[error("source revision is not permitted for this reader")]
    NotPermitted,
    /// The exact revision exists but is no longer current.
    #[error("source revision is retired")]
    Retired,
    /// The exact source revision no longer exists in the snapshot.
    #[error("source revision was not found")]
    NotFound,
}

/// Search an in-memory corpus exactly within the reader's allowed revisions.
///
/// The result is a deterministic local reference path, not a replacement for
/// Atlas hybrid ranking. Filtering happens before scoring, so inaccessible
/// rows cannot crowd out readable matches or affect visible ordering.
#[must_use]
pub fn search_local_exact(corpus: &[SearchDocument], request: &SearchRequest) -> SearchResponse {
    let terms = query_terms(&request.query);
    let mut hits: Vec<SearchHit> = corpus
        .iter()
        // Apply source and revision authorization before scoring or limiting.
        .filter(|document| {
            document.current && request.reader.allowed_revisions.contains(&document.source)
        })
        .filter_map(|document| {
            let text = document.text.to_lowercase();
            let matched_terms: Vec<String> = terms
                .iter()
                .filter(|term| text.contains(term.as_str()))
                .cloned()
                .collect();
            if matched_terms.is_empty() {
                return None;
            }
            let mut permitted_links: Vec<SourceLink> = document
                .links
                .iter()
                .filter(|link| {
                    request.reader.allowed_edges.contains(&link.edge_id)
                        && request.reader.allowed_revisions.contains(&link.target)
                })
                .cloned()
                .collect();
            permitted_links.sort();
            Some(SearchHit {
                source: document.source.clone(),
                score: u32::try_from(matched_terms.len()).unwrap_or(u32::MAX),
                matched_terms,
                provenance_id: document.provenance_id.clone(),
                permitted_links,
                reader_id: request.reader.reader_id.clone(),
                policy_epoch: request.reader.policy_epoch,
                generation: request.generation.clone(),
            })
        })
        .collect();
    hits.sort_by(|left: &SearchHit, right: &SearchHit| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.source.cmp(&right.source))
            .then_with(|| left.provenance_id.cmp(&right.provenance_id))
    });
    // A source can be present in more than one adapter view. Keep its best
    // stable candidate, never a backend-local row identity.
    let mut seen_sources = BTreeSet::new();
    hits.retain(|hit| seen_sources.insert(hit.source.source_id.clone()));
    hits.truncate(request.limit);
    SearchResponse {
        status: SearchStatus::Ready,
        reader_id: request.reader.reader_id.clone(),
        policy_epoch: request.reader.policy_epoch,
        generation: request.generation.clone(),
        hits,
    }
}

/// Make an explicit unavailable response instead of encoding a provider
/// failure as a successful empty search.
#[must_use]
pub fn unavailable_response(
    request: &SearchRequest,
    provider: impl Into<String>,
    reason: impl Into<String>,
) -> SearchResponse {
    SearchResponse {
        status: SearchStatus::Unavailable {
            provider: provider.into(),
            reason: reason.into(),
        },
        reader_id: request.reader.reader_id.clone(),
        policy_epoch: request.reader.policy_epoch,
        generation: request.generation.clone(),
        hits: Vec::new(),
    }
}

/// Recheck current policy and the exact revision before returning source text.
///
/// The policy and generation checks precede the corpus lookup. A result from an
/// older policy therefore cannot fetch content after a revocation.
pub fn open_exact_revision(
    response: &SearchResponse,
    hit: &SearchHit,
    current_reader: &ReaderScope,
    current_generation: &str,
    corpus: &[SearchDocument],
) -> Result<OpenedRevision, OpenError> {
    if let SearchStatus::Unavailable { provider, reason } = &response.status {
        return Err(OpenError::ProviderUnavailable {
            provider: provider.clone(),
            reason: reason.clone(),
        });
    }
    if response.reader_id != current_reader.reader_id
        || hit.reader_id != current_reader.reader_id
        || response.reader_id != hit.reader_id
    {
        return Err(OpenError::NotPermitted);
    }
    if !response.hits.contains(hit) {
        return Err(OpenError::InvalidResult);
    }
    if response.policy_epoch != current_reader.policy_epoch
        || hit.policy_epoch != current_reader.policy_epoch
    {
        return Err(OpenError::PolicyChanged);
    }
    if response.generation != current_generation || hit.generation != current_generation {
        return Err(OpenError::GenerationChanged);
    }
    if !current_reader.allowed_revisions.contains(&hit.source) {
        return Err(OpenError::NotPermitted);
    }
    let Some(document) = corpus.iter().find(|document| document.source == hit.source) else {
        return Err(OpenError::NotFound);
    };
    if !document.current {
        return Err(OpenError::Retired);
    }
    if document.provenance_id != hit.provenance_id {
        return Err(OpenError::InvalidResult);
    }
    Ok(OpenedRevision {
        source: document.source.clone(),
        text: document.text.clone(),
        provenance_id: document.provenance_id.clone(),
    })
}

/// A provider-bound grant to place revision text in a hosted model request.
///
/// This is the third searchable-corpus proposition of #22148. It is separate
/// from [`ReaderScope`]: reading a revision does not permit sending it, and a
/// grant never widens what the reader may read. A grant is bound to one
/// reader, one policy epoch and one named provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedModelGrant {
    /// Reader the grant was minted for.
    pub reader_id: String,
    /// Policy generation the grant was minted under.
    pub policy_epoch: u64,
    /// The one provider that may receive the granted text.
    pub provider: String,
    /// Exact revisions whose text may be sent.
    pub revisions: BTreeSet<SourceRevision>,
    /// Upper bound on the total text bytes in one request.
    pub max_text_bytes: usize,
}

/// One revision's text as it may be placed in a hosted model request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedModelEntry {
    /// Exact source identity and revision.
    pub source: SourceRevision,
    /// Provenance identity for the revision.
    pub provenance_id: String,
    /// Revision text. Edges and their provenance are never included.
    pub text: String,
}

/// The complete, approved context for one hosted model request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedModelContext {
    /// Provider that may receive this context.
    pub provider: String,
    /// Reader the context was built for.
    pub reader_id: String,
    /// Policy generation that authorized it.
    pub policy_epoch: u64,
    /// Corpus generation the hits came from.
    pub generation: String,
    /// Granted revisions, in the order the caller selected them.
    pub entries: Vec<HostedModelEntry>,
}

/// Why a hosted model context could not be built. Nothing is sent on error.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum EgressError {
    /// No hits were selected.
    #[error("no results were selected for the model request")]
    Empty,
    /// A selected hit failed the exact-open checks under current state.
    #[error("a selected result cannot be opened: {0}")]
    Open(#[from] OpenError),
    /// The grant was minted for another reader.
    #[error("the model grant belongs to another reader")]
    WrongReader,
    /// The grant was minted under another policy epoch.
    #[error("the model grant is from another policy generation")]
    WrongEpoch,
    /// The grant names another provider.
    #[error("the model grant does not cover this provider")]
    WrongProvider,
    /// A readable revision is not covered by the grant.
    #[error("source revision is readable but not granted for model requests")]
    NotGranted,
    /// The selected text exceeds the grant's byte budget.
    #[error("selected text is {needed} bytes, over the {limit}-byte grant")]
    OverBudget {
        /// Total bytes the selection would send.
        needed: usize,
        /// The grant's byte budget.
        limit: usize,
    },
}

/// Build the context for one hosted model request, or refuse it whole.
///
/// Every selected hit is rechecked with [`open_exact_revision`] first, so a
/// grant can never reach text the reader cannot currently open. Then the grant
/// must match the reader, epoch and provider, cover every selected revision,
/// and fit its byte budget. Nothing is dropped or truncated: any failure
/// refuses the whole request. Edges are never placed in the context.
pub fn hosted_model_context(
    response: &SearchResponse,
    selected: &[SearchHit],
    current_reader: &ReaderScope,
    current_generation: &str,
    provider: &str,
    grant: &HostedModelGrant,
    corpus: &[SearchDocument],
) -> Result<HostedModelContext, EgressError> {
    if selected.is_empty() {
        return Err(EgressError::Empty);
    }
    let opened = selected
        .iter()
        .map(|hit| open_exact_revision(response, hit, current_reader, current_generation, corpus))
        .collect::<Result<Vec<_>, _>>()?;
    if grant.reader_id != current_reader.reader_id {
        return Err(EgressError::WrongReader);
    }
    if grant.policy_epoch != current_reader.policy_epoch {
        return Err(EgressError::WrongEpoch);
    }
    if grant.provider != provider {
        return Err(EgressError::WrongProvider);
    }
    if opened
        .iter()
        .any(|revision| !grant.revisions.contains(&revision.source))
    {
        return Err(EgressError::NotGranted);
    }
    let needed = opened.iter().fold(0_usize, |total, revision| {
        total.saturating_add(revision.text.len())
    });
    if needed > grant.max_text_bytes {
        return Err(EgressError::OverBudget {
            needed,
            limit: grant.max_text_bytes,
        });
    }
    Ok(HostedModelContext {
        provider: grant.provider.clone(),
        reader_id: current_reader.reader_id.clone(),
        policy_epoch: current_reader.policy_epoch,
        generation: current_generation.to_owned(),
        entries: opened
            .into_iter()
            .map(|revision| HostedModelEntry {
                source: revision.source,
                provenance_id: revision.provenance_id,
                text: revision.text,
            })
            .collect(),
    })
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use proptest::prelude::*;

    use super::{
        EgressError, HostedModelGrant, OpenError, ReaderScope, SearchDocument, SearchRequest,
        SearchStatus, SourceLink, SourceRevision, hosted_model_context, open_exact_revision,
        search_local_exact, unavailable_response,
    };

    fn source(source_id: &str, revision_id: &str) -> SourceRevision {
        SourceRevision {
            source_id: source_id.to_owned(),
            revision_id: revision_id.to_owned(),
        }
    }

    fn document(
        source: SourceRevision,
        text: &str,
        current: bool,
        provenance_id: &str,
        links: Vec<SourceLink>,
    ) -> SearchDocument {
        SearchDocument {
            source,
            text: text.to_owned(),
            current,
            provenance_id: provenance_id.to_owned(),
            links,
        }
    }

    fn scope(revisions: &[SourceRevision], edges: &[&str], epoch: u64) -> ReaderScope {
        ReaderScope {
            reader_id: "reader-a".to_owned(),
            policy_epoch: epoch,
            allowed_revisions: revisions.iter().cloned().collect(),
            allowed_edges: edges.iter().map(|edge| (*edge).to_owned()).collect(),
        }
    }

    fn request(reader: ReaderScope, query: &str, limit: usize) -> SearchRequest {
        SearchRequest {
            query: query.to_owned(),
            reader,
            generation: "index-4".to_owned(),
            limit,
        }
    }

    #[test]
    fn exact_local_results_filter_before_rank_and_pin_provenance() {
        // Oracle: only the allowed current revisions participate; with a
        // one-result limit, a hidden high-frequency note cannot crowd them out.
        let a = source("note-a", "rev-2");
        let b = source("note-b", "rev-1");
        let hidden = source("note-secret", "rev-1");
        let retired = source("note-a", "rev-1");
        let scope = scope(&[a.clone(), b.clone(), retired.clone()], &[], 7);
        let corpus = vec![
            document(a.clone(), "orchard orchard", true, "pub-a-2", vec![]),
            document(b, "orchard", true, "pub-b-1", vec![]),
            document(
                hidden,
                "orchard orchard orchard orchard",
                true,
                "pub-secret",
                vec![],
            ),
            document(retired, "orchard orchard orchard", false, "pub-a-1", vec![]),
        ];

        let response = search_local_exact(&corpus, &request(scope, "ORCHARD", 1));

        assert_eq!(response.status, SearchStatus::Ready);
        assert_eq!(response.hits.len(), 1);
        assert_eq!(response.hits[0].source, a);
        assert_eq!(response.hits[0].provenance_id, "pub-a-2");
        assert_eq!(response.hits[0].matched_terms, ["orchard"]);
        assert_eq!(response.hits[0].reader_id, "reader-a");
        assert_eq!(response.hits[0].policy_epoch, 7);
        assert_eq!(response.hits[0].generation, "index-4");
    }

    #[test]
    fn equal_scores_use_stable_source_identity_not_input_order() {
        // Oracle: equal scores sort by stable source and revision identifiers.
        let a = source("note-a", "rev-1");
        let b = source("note-b", "rev-1");
        let reader = scope(&[a.clone(), b.clone()], &[], 1);
        let corpus = vec![
            document(b.clone(), "beacon", true, "pub-b", vec![]),
            document(a.clone(), "beacon", true, "pub-a", vec![]),
        ];
        let reversed = corpus.iter().cloned().rev().collect::<Vec<_>>();

        let first = search_local_exact(&corpus, &request(reader.clone(), "beacon", 10));
        let second = search_local_exact(&reversed, &request(reader, "beacon", 10));

        assert_eq!(first, second);
        assert_eq!(
            first
                .hits
                .iter()
                .map(|hit| hit.source.clone())
                .collect::<Vec<_>>(),
            [a, b]
        );
    }

    #[test]
    fn inaccessible_edges_are_not_mixed_into_ranked_hits() {
        // Oracle: the authorized one-hop edge is visible beside the hit;
        // a restricted edge and its hidden target are absent.
        let note = source("note-a", "rev-1");
        let visible = source("note-visible", "rev-3");
        let hidden = source("note-hidden", "rev-4");
        let allowed_link = SourceLink {
            edge_id: "edge-visible".to_owned(),
            target: visible.clone(),
            provenance_id: "edge-pub-visible".to_owned(),
        };
        let hidden_link = SourceLink {
            edge_id: "edge-hidden".to_owned(),
            target: hidden,
            provenance_id: "edge-pub-hidden".to_owned(),
        };
        let reader = scope(&[note.clone(), visible], &["edge-visible"], 1);
        let corpus = vec![document(
            note,
            "remembered orchard",
            true,
            "note-pub",
            vec![hidden_link, allowed_link.clone()],
        )];

        let response = search_local_exact(&corpus, &request(reader, "orchard", 10));

        assert_eq!(response.hits.len(), 1);
        assert_eq!(response.hits[0].permitted_links, [allowed_link]);
    }

    #[test]
    fn empty_results_and_unavailable_provider_are_distinct() {
        // Oracle: no-match is Ready with no hits; provider failure has a
        // typed unavailable status, never an empty-success disguise.
        let request = request(scope(&[], &[], 1), "missing", 10);
        let no_match = search_local_exact(&[], &request);
        let unavailable = unavailable_response(&request, "atlas", "offline");

        assert_eq!(no_match.status, SearchStatus::Ready);
        assert!(no_match.hits.is_empty());
        assert_eq!(
            unavailable.status,
            SearchStatus::Unavailable {
                provider: "atlas".to_owned(),
                reason: "offline".to_owned(),
            }
        );
        assert!(unavailable.hits.is_empty());
    }

    #[test]
    fn changed_policy_invalidates_a_result_before_opening_its_revision() {
        // Oracle: the earlier result carries epoch 7 and is refused under
        // epoch 8 before the opened text is returned.
        let revision = source("note-a", "rev-2");
        let corpus = vec![document(
            revision.clone(),
            "private orchard note",
            true,
            "pub-a-2",
            vec![],
        )];
        let original_scope = scope(std::slice::from_ref(&revision), &[], 7);
        let response = search_local_exact(&corpus, &request(original_scope, "orchard", 10));
        let current_scope = scope(std::slice::from_ref(&revision), &[], 8);

        assert_eq!(
            open_exact_revision(
                &response,
                &response.hits[0],
                &current_scope,
                "index-4",
                &corpus,
            ),
            Err(OpenError::PolicyChanged)
        );
    }

    proptest! {
        #[test]
        fn hidden_only_mutations_leave_strict_view_results_unchanged(
            hidden_words in prop::collection::vec("[a-z]{1,8}", 0..8),
        ) {
            // Oracle: adding or changing data outside the fixed allowed set
            // does not change visible hits, their rank, or provenance.
            let visible = source("note-visible", "rev-1");
            let hidden = source("note-hidden", "rev-1");
            let reader = scope(std::slice::from_ref(&visible), &[], 3);
            let base = vec![document(
                visible.clone(),
                "orchard beacon", true, "pub-visible", vec![]
            )];
            let before = search_local_exact(&base, &request(reader.clone(), "orchard beacon", 10));
            let mut changed = base;
            changed.push(document(
                hidden,
                &hidden_words.join(" "), true, "pub-hidden", vec![]
            ));
            let after = search_local_exact(&changed, &request(reader, "orchard beacon", 10));
            prop_assert_eq!(before, after);
        }
    }

    #[test]
    fn exact_open_returns_the_revision_and_provenance_from_the_hit() {
        // Oracle: open returns the exact source/revision selected by search,
        // rather than following a mutable logical head to another revision.
        let old = source("note-a", "rev-1");
        let current = source("note-a", "rev-2");
        let corpus = vec![
            document(old, "archived orchard", false, "pub-a-1", vec![]),
            document(current.clone(), "current orchard", true, "pub-a-2", vec![]),
        ];
        let reader = scope(std::slice::from_ref(&current), &[], 4);
        let response = search_local_exact(&corpus, &request(reader.clone(), "orchard", 10));

        let opened = open_exact_revision(&response, &response.hits[0], &reader, "index-4", &corpus)
            .expect("authorized current revision opens");

        assert_eq!(opened.source, current);
        assert_eq!(opened.text, "current orchard");
        assert_eq!(opened.provenance_id, "pub-a-2");
    }

    fn egress_fixture() -> (Vec<SearchDocument>, ReaderScope) {
        let note = source("note", "r1");
        let linked = source("linked", "r1");
        let hidden = source("hidden", "r1");
        let corpus = vec![
            document(
                note.clone(),
                "orchard plan",
                true,
                "prov-note",
                vec![SourceLink {
                    edge_id: "edge-note-linked".to_owned(),
                    target: linked.clone(),
                    provenance_id: "prov-edge".to_owned(),
                }],
            ),
            document(
                linked.clone(),
                "orchard budget",
                true,
                "prov-linked",
                Vec::new(),
            ),
            document(
                hidden.clone(),
                "orchard secret",
                true,
                "prov-hidden",
                Vec::new(),
            ),
        ];
        let reader = scope(&[note, linked], &["edge-note-linked"], 7);
        (corpus, reader)
    }

    fn grant(revisions: &[SourceRevision], max_text_bytes: usize) -> HostedModelGrant {
        HostedModelGrant {
            reader_id: "reader-a".to_owned(),
            policy_epoch: 7,
            provider: "provider-x".to_owned(),
            revisions: revisions.iter().cloned().collect(),
            max_text_bytes,
        }
    }

    #[test]
    fn readable_revision_without_egress_grant_is_refused_whole() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "orchard", 10));
        assert_eq!(response.hits.len(), 2);
        let only_note = grant(&[source("note", "r1")], 1024);
        let refused = hosted_model_context(
            &response,
            &response.hits,
            &reader,
            "index-4",
            "provider-x",
            &only_note,
            &corpus,
        );
        assert_eq!(refused, Err(EgressError::NotGranted));
    }

    #[test]
    fn egress_grant_never_widens_reading() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "secret", 10));
        assert!(response.hits.is_empty());
        // A forged hit for the hidden revision cannot be sent even when granted.
        let wide_reader = scope(&[source("hidden", "r1")], &[], 7);
        let forged = search_local_exact(&corpus, &request(wide_reader, "secret", 10));
        let hidden_grant = grant(&[source("hidden", "r1")], 1024);
        let refused = hosted_model_context(
            &forged,
            &forged.hits,
            &reader,
            "index-4",
            "provider-x",
            &hidden_grant,
            &corpus,
        );
        assert_eq!(refused, Err(EgressError::Open(OpenError::NotPermitted)));
    }

    #[test]
    fn permitted_edge_does_not_carry_target_text_into_context() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "plan", 10));
        assert_eq!(response.hits.len(), 1);
        assert_eq!(response.hits[0].permitted_links.len(), 1);
        let both = grant(&[source("note", "r1"), source("linked", "r1")], 1024);
        let context = hosted_model_context(
            &response,
            &response.hits,
            &reader,
            "index-4",
            "provider-x",
            &both,
            &corpus,
        )
        .unwrap();
        assert_eq!(context.entries.len(), 1);
        assert_eq!(context.entries[0].source, source("note", "r1"));
        assert_eq!(context.entries[0].text, "orchard plan");
        assert!(
            context.entries.iter().all(|entry| {
                !entry.text.contains("budget") && entry.provenance_id != "prov-edge"
            })
        );
    }

    #[test]
    fn grant_for_another_reader_epoch_or_provider_is_refused() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "plan", 10));
        let base = grant(&[source("note", "r1")], 1024);
        let call = |grant: &HostedModelGrant, provider: &str| {
            hosted_model_context(
                &response,
                &response.hits,
                &reader,
                "index-4",
                provider,
                grant,
                &corpus,
            )
        };
        let mut other_reader = base.clone();
        other_reader.reader_id = "reader-b".to_owned();
        assert_eq!(
            call(&other_reader, "provider-x"),
            Err(EgressError::WrongReader)
        );
        let mut other_epoch = base.clone();
        other_epoch.policy_epoch = 6;
        assert_eq!(
            call(&other_epoch, "provider-x"),
            Err(EgressError::WrongEpoch)
        );
        assert_eq!(call(&base, "provider-y"), Err(EgressError::WrongProvider));
        assert!(call(&base, "provider-x").is_ok());
    }

    #[test]
    fn over_budget_selection_is_refused_not_truncated() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "orchard", 10));
        let both = grant(&[source("note", "r1"), source("linked", "r1")], 20);
        let refused = hosted_model_context(
            &response,
            &response.hits,
            &reader,
            "index-4",
            "provider-x",
            &both,
            &corpus,
        );
        assert_eq!(
            refused,
            Err(EgressError::OverBudget {
                needed: 26,
                limit: 20,
            })
        );
    }

    #[test]
    fn granted_selection_returns_texts_in_hit_order_with_provenance() {
        let (corpus, reader) = egress_fixture();
        let response = search_local_exact(&corpus, &request(reader.clone(), "orchard", 10));
        let both = grant(&[source("note", "r1"), source("linked", "r1")], 26);
        let context = hosted_model_context(
            &response,
            &response.hits,
            &reader,
            "index-4",
            "provider-x",
            &both,
            &corpus,
        )
        .unwrap();
        let got: Vec<(&str, &str, &str)> = context
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.source.source_id.as_str(),
                    entry.provenance_id.as_str(),
                    entry.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("linked", "prov-linked", "orchard budget"),
                ("note", "prov-note", "orchard plan"),
            ]
        );
        assert_eq!(context.provider, "provider-x");
        assert_eq!(context.policy_epoch, 7);
        assert_eq!(
            hosted_model_context(
                &response,
                &[],
                &reader,
                "index-4",
                "provider-x",
                &both,
                &corpus,
            ),
            Err(EgressError::Empty)
        );
    }
}
