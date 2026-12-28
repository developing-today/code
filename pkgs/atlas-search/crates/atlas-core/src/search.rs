//! Search orchestration and envelope rendering — the Python's
//! module-level `run_search` / `run_get_chunk` / `result_entry` /
//! `grouped_output` / `envelope`, minus argparse and printing
//! (front-ends own those). The JSON shapes, field order, note
//! placement and fatal messages mirror the Python exactly; the
//! parity tests diff rendered envelopes against envelopes
//! recorded from the production module.

use std::collections::HashMap;

use atlas_proto::{RawMode, SearchParametersV1};
use serde_json::{Map, Value as Json, json};

use crate::backend::SearchBackend;
use crate::disclosure::{DisclosureContext, chunk_classification};
use crate::embed::QueryEmbedder;
use crate::error::{Error, Result};
use crate::filters::{Filters, Sensitivity};
use crate::fusion::{FusedEntry, fts_match_expr, fuse_with_parameters};
use crate::launchpad::{CandidateFacts, LaunchpadScope};
use crate::query_embed::{QueryEmbedInput, QueryEmbedStore};
use crate::trace::{
    Provenance, TraceContext, TraceSink, build_trace_record, new_query_id, rfc3339_utc,
};
use crate::types::{
    BranchPools, BranchQuery, ChunkDetail, DEFAULT_MODEL, NeighborRow, VectorBackend, round6,
};
use crate::{classify::sha256_hex, shards::TierCeiling};

/// The Python's `MESSAGE_TEXT_CAP`.
pub const MESSAGE_TEXT_CAP: usize = 50_000;

/// Which branches run — the CLI's `--mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMode {
    Fts,
    Vector,
    #[default]
    Hybrid,
}

impl SearchMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            SearchMode::Fts => "fts",
            SearchMode::Vector => "vector",
            SearchMode::Hybrid => "hybrid",
        }
    }

    pub fn parse(s: &str) -> Option<SearchMode> {
        match s {
            "fts" => Some(SearchMode::Fts),
            "vector" => Some(SearchMode::Vector),
            "hybrid" => Some(SearchMode::Hybrid),
            _ => None,
        }
    }

    fn uses_fts(&self) -> bool {
        matches!(self, SearchMode::Fts | SearchMode::Hybrid)
    }

    fn uses_vector(&self) -> bool {
        matches!(self, SearchMode::Vector | SearchMode::Hybrid)
    }
}

/// Everything `run_search` reads from the Python's argparse
/// namespace. Defaults are the production CLI defaults.
#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub query: String,
    pub mode: SearchMode,
    /// Top-k results (grouped: top-k sessions). Default 10.
    pub k: usize,
    /// Per-branch candidate pool. Default 100.
    pub pool: usize,
    pub group_by_session: bool,
    /// Neighbor chunks to attach around each hit (0 = off).
    pub expand: usize,
    pub with_message: bool,
    /// Provenance strings, recorded verbatim in the envelope's
    /// `vector` block (the Python takes them from CLI args).
    pub model: String,
    pub embedder_label: String,
    /// Query-vector truncation (0 = full width).
    pub trunc: usize,
    pub vector_backend: VectorBackend,
    /// Versioned query-time controls shared with the wire protocol.
    pub parameters: SearchParametersV1,
    /// The disclosure context of the destination surface
    /// (#12404, #9096 design section 4). The context ceiling
    /// intersects the filters' caller ceiling at the output
    /// boundary; neither can widen the other. The default is
    /// `public-surface` — fail-closed: a caller that does not
    /// state its surface's context gets the strictest outbound
    /// treatment. Front-ends state their context explicitly.
    pub context: DisclosureContext,
    /// The Launchpad per-user scope (#30921): when present, the
    /// output boundary additionally requires every candidate to
    /// satisfy the scope's classification policy (public GitHub +
    /// graph-internal + the scoped user's own data), and
    /// full-content payloads (parent message, hydration, neighbor
    /// expansion) are withheld, since they carry text beyond the
    /// classified chunk. Absent for every pre-Launchpad caller —
    /// behavior is then unchanged byte for byte.
    pub launchpad: Option<LaunchpadScope>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions {
            query: String::new(),
            mode: SearchMode::Hybrid,
            k: SearchParametersV1::default_k(),
            pool: SearchParametersV1::default_pool(),
            group_by_session: false,
            expand: SearchParametersV1::default_expand(),
            with_message: false,
            model: DEFAULT_MODEL.to_string(),
            embedder_label: "auto".to_string(),
            trunc: 0,
            vector_backend: VectorBackend::Scan,
            parameters: SearchParametersV1::default(),
            context: DisclosureContext::PublicSurface,
            launchpad: None,
        }
    }
}

impl SearchOptions {
    pub fn new(query: impl Into<String>) -> Self {
        SearchOptions {
            query: query.into(),
            ..SearchOptions::default()
        }
    }
}

/// The seam by which a front-end supplies branch pools to the
/// search orchestration. The default executor is the backend
/// itself; serve mode supplies an executor that runs the FTS and
/// vector branches concurrently while preserving this module's
/// exact validation, fusion, and rendering semantics.
pub trait BranchPoolExecutor {
    fn branch_pools(&self, query: &BranchQuery, filters: &Filters) -> Result<BranchPools>;

    /// Whether [`Self::branch_pools_streaming`] does real
    /// streaming work. `run_search_impl` only routes through the
    /// streaming call when an executor opts in, so existing
    /// executors keep their exact branch-call pattern.
    fn supports_streaming(&self) -> bool {
        false
    }

    /// Streaming branch execution (#34352): the same pools, plus
    /// the fan-out's merge proofs, with progress events and
    /// cooperative cancellation. The default degrades to the plain
    /// call (no events, no proofs) — correct for executors with no
    /// fan-out to stream.
    fn branch_pools_streaming(
        &self,
        query: &BranchQuery,
        filters: &Filters,
        cancel: &std::sync::atomic::AtomicBool,
        sink: &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
    ) -> Result<(BranchPools, Vec<crate::shards::MergeProof>)> {
        let _ = (cancel, sink);
        Ok((self.branch_pools(query, filters)?, Vec::new()))
    }
}

/// The production branch executor: one call to the backend, whose
/// implementations preserve the Python's branch-call pattern.
pub struct BackendBranchExecutor<'a> {
    backend: &'a dyn SearchBackend,
}

impl<'a> BackendBranchExecutor<'a> {
    pub fn new(backend: &'a dyn SearchBackend) -> BackendBranchExecutor<'a> {
        BackendBranchExecutor { backend }
    }
}

impl BranchPoolExecutor for BackendBranchExecutor<'_> {
    fn branch_pools(&self, query: &BranchQuery, filters: &Filters) -> Result<BranchPools> {
        self.backend.branch_pools(query, filters)
    }

    fn branch_pools_streaming(
        &self,
        query: &BranchQuery,
        filters: &Filters,
        cancel: &std::sync::atomic::AtomicBool,
        sink: &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
    ) -> Result<(BranchPools, Vec<crate::shards::MergeProof>)> {
        self.backend
            .branch_pools_streaming(query, filters, cancel, sink)
    }
}

/// The Python's `run_search`. The embedder is only invoked for
/// vector/hybrid modes; the filters' ceiling is enforced inside
/// the backend's branch construction (filter-before-rank).
pub fn run_search(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
) -> Result<Json> {
    run_search_with_executor(
        backend,
        embedder,
        filters,
        opts,
        &BackendBranchExecutor::new(backend),
    )
}

/// A pending trace write (issue #9973): the sink + context a
/// traced search persists its `atlas-query-trace/v1` record
/// through, and the query_id minted at request receipt.
pub struct TraceJob<'a> {
    pub sink: &'a dyn TraceSink,
    pub ctx: TraceContext,
    pub query_id: String,
    /// The G2 query-embed store (#18608), when the front-end
    /// attached one: the query vector the vector branch computed
    /// is persisted through it before the trace record is built,
    /// behind the same fail-closed discipline.
    pub embed_store: Option<&'a QueryEmbedStore>,
}

/// [`run_search`] with query-trace capture (issue #9973, design
/// sections 2-3): mints a `query_id`, returns it in the envelope,
/// and persists the trace record BEFORE the response is
/// released. Fail-closed: a trace write failure fails the search.
pub fn run_search_traced(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    sink: &dyn TraceSink,
    ctx: TraceContext,
) -> Result<Json> {
    run_search_with_executor_traced(
        backend,
        embedder,
        filters,
        opts,
        &BackendBranchExecutor::new(backend),
        sink,
        ctx,
    )
}

/// [`run_search_traced`] with the G2 query-embed store attached
/// (#18608): the query vector is persisted as
/// `atlas-query-embed/v1` (or withheld by the section 3.3
/// retention gate) and the trace record carries the outcome in
/// its `query_embed` key.
#[allow(clippy::too_many_arguments)]
pub fn run_search_traced_with_query_embeds(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    sink: &dyn TraceSink,
    ctx: TraceContext,
    embed_store: &QueryEmbedStore,
) -> Result<Json> {
    run_search_with_executor_traced_impl(
        backend,
        embedder,
        filters,
        opts,
        &BackendBranchExecutor::new(backend),
        sink,
        ctx,
        Some(embed_store),
    )
}

/// [`run_search`] with a caller-supplied branch executor. Every
/// step other than obtaining the branch pools — validation, query
/// embedding, fusion, detail lookup, and envelope rendering — is
/// shared with `run_search` verbatim.
pub fn run_search_with_executor(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    executor: &dyn BranchPoolExecutor,
) -> Result<Json> {
    run_search_impl(backend, embedder, filters, opts, executor, None)
}

/// [`run_search_with_executor`] with query-trace capture; see
/// [`run_search_traced`].
#[allow(clippy::too_many_arguments)]
pub fn run_search_with_executor_traced(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    executor: &dyn BranchPoolExecutor,
    sink: &dyn TraceSink,
    ctx: TraceContext,
) -> Result<Json> {
    run_search_with_executor_traced_impl(
        backend, embedder, filters, opts, executor, sink, ctx, None,
    )
}

/// [`run_search_with_executor_traced`] with the G2 query-embed
/// store attached (#18608); see
/// [`run_search_traced_with_query_embeds`].
#[allow(clippy::too_many_arguments)]
pub fn run_search_with_executor_traced_with_query_embeds(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    executor: &dyn BranchPoolExecutor,
    sink: &dyn TraceSink,
    ctx: TraceContext,
    embed_store: &QueryEmbedStore,
) -> Result<Json> {
    run_search_with_executor_traced_impl(
        backend,
        embedder,
        filters,
        opts,
        executor,
        sink,
        ctx,
        Some(embed_store),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_search_with_executor_traced_impl(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    executor: &dyn BranchPoolExecutor,
    sink: &dyn TraceSink,
    ctx: TraceContext,
    embed_store: Option<&QueryEmbedStore>,
) -> Result<Json> {
    let job = TraceJob {
        sink,
        ctx,
        query_id: new_query_id(),
        embed_store,
    };
    run_search_impl(backend, embedder, filters, opts, executor, Some(&job))
}

/// The streaming search entry (#34352): [`run_search`] with
/// fan-out progress events, cooperative cancellation, and the
/// merge proofs returned beside the envelope (the envelope itself
/// is byte-identical to the one-shot search's). Used by the
/// WebSocket serve path; the trace/query-embed side channels are
/// not part of the streaming contract.
pub fn run_search_streaming(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    cancel: &std::sync::atomic::AtomicBool,
    sink: &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
) -> Result<(Json, Vec<crate::shards::MergeProof>)> {
    let stream = StreamHooks {
        cancel,
        sink,
        proofs: std::sync::Mutex::new(Vec::new()),
    };
    let executor = StreamingBranchExecutor {
        backend,
        stream: &stream,
    };
    let envelope = run_search_impl(backend, embedder, filters, opts, &executor, None)?;
    let proofs = stream
        .proofs
        .lock()
        .map(|mut held| std::mem::take(&mut *held))
        .unwrap_or_default();
    Ok((envelope, proofs))
}

/// The hooks one streaming search threads into its branch
/// execution (#34352).
struct StreamHooks<'a> {
    cancel: &'a std::sync::atomic::AtomicBool,
    sink: &'a (dyn Fn(crate::backend::BranchStreamEvent) + Sync),
    proofs: std::sync::Mutex<Vec<crate::shards::MergeProof>>,
}

/// A [`BranchPoolExecutor`] that routes the branch call through
/// the backend's streaming path and captures the merge proofs.
struct StreamingBranchExecutor<'a> {
    backend: &'a dyn SearchBackend,
    stream: &'a StreamHooks<'a>,
}

impl BranchPoolExecutor for StreamingBranchExecutor<'_> {
    fn supports_streaming(&self) -> bool {
        true
    }

    fn branch_pools(&self, query: &BranchQuery, filters: &Filters) -> Result<BranchPools> {
        self.branch_pools_streaming(
            query,
            filters,
            self.stream.cancel,
            self.stream.sink,
        )
        .map(|(pools, _)| pools)
    }

    fn branch_pools_streaming(
        &self,
        query: &BranchQuery,
        filters: &Filters,
        _cancel: &std::sync::atomic::AtomicBool,
        _sink: &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
    ) -> Result<(BranchPools, Vec<crate::shards::MergeProof>)> {
        // The hooks this executor was built with are the caller's
        // real ones; the trait-level arguments exist for executors
        // that take theirs per-call, and `run_search_impl` passes
        // inert ones on this path.
        let (pools, proofs) = self.backend.branch_pools_streaming(
            query,
            filters,
            self.stream.cancel,
            self.stream.sink,
        )?;
        if let Ok(mut held) = self.stream.proofs.lock() {
            *held = proofs.clone();
        }
        Ok((pools, proofs))
    }
}

fn run_search_impl(
    backend: &dyn SearchBackend,
    embedder: &dyn QueryEmbedder,
    filters: &Filters,
    opts: &SearchOptions,
    executor: &dyn BranchPoolExecutor,
    trace: Option<&TraceJob<'_>>,
) -> Result<Json> {
    let trace_started = trace.map(|_| {
        (
            std::time::Instant::now(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        )
    });
    opts.parameters
        .validate(opts.expand)
        .map_err(Error::fatal)?;
    if opts.expand > crate::MAX_EXPAND_NEIGHBORS {
        return Err(Error::fatal(format!(
            "expand must be at most {}",
            crate::MAX_EXPAND_NEIGHBORS
        )));
    }
    // Hydration renders on the flat output; with session grouping
    // on and raw output off there is no flat row to hydrate.
    // Rather than silently ignoring the flag, refuse the
    // combination -- --raw-rows produces the flat rows hydration
    // attaches to (#9942).
    if opts.parameters.hydrate > 0
        && opts.group_by_session
        && opts.parameters.raw_mode == RawMode::Off
    {
        return Err(Error::fatal(
            "hydrate requires flat output: disable group_by_session or use raw_mode",
        ));
    }
    if opts.mode.uses_vector()
        && opts.vector_backend != VectorBackend::Scan
        && backend.name() != "turso"
    {
        return Err(Error::fatal(
            "--vector-backend index modes need the turso backend \
             (the vector index lives in the Turso publish)",
        ));
    }
    let match_expr = if opts.mode.uses_fts() {
        fts_match_expr(&opts.query)
    } else {
        None
    };
    if opts.mode == SearchMode::Fts && match_expr.is_none() {
        return Err(Error::fatal(
            "query has no FTS-searchable terms (all words too short); try --mode vector",
        ));
    }
    let qvec = if opts.mode.uses_vector() {
        Some(embedder.embed_query(&opts.query, opts.trunc)?)
    } else {
        None
    };

    let mut notes = backend.notes();
    if backend.has_vector_store() == Some(false) && opts.mode.uses_vector() {
        notes.push(
            "no vector store found for the local backend; vector branch returned nothing"
                .to_string(),
        );
    }
    let branch_query = BranchQuery {
        query_text: Some(opts.query.clone()),
        match_expr,
        // The traced path keeps its own handle on the vector
        // for the G2 query-embed store (#18608).
        query_vector: qvec.clone(),
        pool: opts.pool,
        shard_top_k: opts.parameters.shard_top_k,
        global_top_k: opts.parameters.global_top_k,
        vector_backend: opts.vector_backend,
    };
    // Only the dedicated streaming entry (its executor opts in
    // via `supports_streaming`) takes the event path; every other
    // caller — traced or not — keeps the plain branch call, so
    // serve mode's concurrent executor and the CLI see no change.
    let pools = if executor.supports_streaming() {
        executor
            .branch_pools_streaming(
                &branch_query,
                filters,
                &std::sync::atomic::AtomicBool::new(false),
                &|_| {},
            )?
            .0
    } else {
        executor.branch_pools(&branch_query, filters)?
    };
    let (mut ranked, vec_dist) = fuse_with_parameters(
        &pools.fts,
        &pools.vector,
        opts.parameters.rrf_k,
        opts.parameters.fts_weight,
        opts.parameters.vector_weight,
        opts.parameters.fts_multiplier,
        opts.parameters.vector_multiplier,
    );

    // Jaccard rescore (#5733): a third signal over the fused
    // candidate union only — retrieval is unchanged. Candidate
    // shingle sets are computed from chunk text at this stage (the
    // union is depth-bounded, so the cost is too); the design's
    // stored sets drop into rescore_fused unchanged when the ingest
    // side store lands. Off unless jaccard_depth is set.
    let mut jaccard_note: Option<String> = None;
    let mut rescore_trace: Option<crate::trace::RescoreTrace> = None;
    if opts.parameters.jaccard_depth > 0 && !ranked.is_empty() {
        let depth = opts.parameters.jaccard_depth.min(ranked.len());
        let ids: Vec<i64> = ranked[..depth].iter().map(|e| e.chunk_id).collect();
        let details = details_map(backend, &ids)?;
        let query_set = crate::shingles::ShingleSet::from_text(&opts.query);
        let sets: std::collections::HashMap<i64, crate::shingles::ShingleSet> = details
            .values()
            .map(|d| (d.chunk_id, crate::shingles::ShingleSet::from_text(&d.text)))
            .collect();
        // The threshold is a query parameter like any other (#5774):
        // its shipped default lives in query-parameters-v1.json, and
        // the value used here is the value provenance records.
        let threshold = opts.parameters.jaccard_threshold;
        rescore_trace = Some(crate::trace::RescoreTrace {
            fused: ranked.clone(),
            depth,
        });
        let report =
            crate::shingles::rescore_fused(&mut ranked, &query_set, &sets, depth, threshold);
        jaccard_note = Some(format!(
            "jaccard rescore: {} candidates rescored (depth {}), {} near-exact at threshold {}",
            report.rescored, depth, report.near_exact, threshold
        ));
    }

    // The local backend learns things mid-search (vector
    // coverage); fold any late notes in before rendering.
    for n in backend.notes() {
        if !notes.contains(&n) {
            notes.push(n);
        }
    }
    if let Some(n) = jaccard_note {
        notes.push(n);
    }

    // Disclosure-context enforcement (#12404, #9096 design
    // section 4): the caller's ceiling was applied inside the
    // branch queries (filter-before-rank); here, at the final
    // output boundary, the destination context's ceiling
    // intersects it — neither can widen the other, and
    // excluded content is ineligible in every context. Every
    // rendered shape below (flat, grouped, raw branch rows)
    // draws only from `permitted`, and the trace's served set
    // is collected from the rendered envelope, so cached and
    // paged payloads inherit the same filter. Details are
    // resolved for every ranked candidate (the traced path
    // already pays this) because a candidate's classification
    // is a property of its detail row. Full-content payloads
    // (the parent message, hydration) carry text beyond the
    // admitted chunk, so at render time they are additionally
    // span-filtered per sibling chunk (#12624,
    // `span_filter_payload`).
    let all_ids: Vec<i64> = ranked.iter().map(|e| e.chunk_id).collect();
    let all_details = details_map(backend, &all_ids)?;
    // The Launchpad scope's owner facts (#30921): read once for
    // the whole candidate set, only when a scope is present — an
    // unscoped search pays nothing and changes nothing.
    let owner_map = match &opts.launchpad {
        Some(_) => backend.chunk_owners(&all_ids)?,
        None => std::collections::HashMap::new(),
    };
    let mut permitted: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut withheld = 0usize;
    let mut launchpad_withheld = 0usize;
    for e in &ranked {
        // No detail row: the candidate renders nowhere (the
        // flat/grouped paths already skip it), and it is not a
        // disclosure decision, so it is not counted as withheld.
        if let Some(d) = all_details.get(&e.chunk_id) {
            if let Some(scope) = &opts.launchpad {
                // Scoped surface (#30921): the scope predicate is
                // the boundary rule. It is strictly narrower than
                // the hosted-per-user context for shared content,
                // and its one widening — the owner's own `private`
                // content — is the owner case, restricted to
                // chunks stamped with the requester's identity.
                // The context intersection is not applied on top:
                // its `internal` cap would silently empty the own
                // class the scope exists to serve.
                let owners = owner_map.get(&e.chunk_id).cloned().unwrap_or_default();
                let facts = CandidateFacts::from_detail(
                    d,
                    pools.candidate_corpora.get(&e.chunk_id).map(String::as_str),
                    owners,
                );
                if scope.admits(&facts) {
                    permitted.insert(e.chunk_id);
                } else {
                    launchpad_withheld += 1;
                }
                continue;
            }
            let class = chunk_classification(d.eff_sensitivity.as_deref());
            if opts
                .context
                .permits_with_grant(class, filters.max_sensitivity)
            {
                permitted.insert(e.chunk_id);
            } else {
                withheld += 1;
            }
        }
    }
    if withheld > 0 {
        notes.push(format!(
            "disclosure: context {} withheld {} candidate(s) (context ceiling {}, caller ceiling {})",
            opts.context.name(),
            withheld,
            opts.context.ceiling().name(),
            filters.max_sensitivity.name(),
        ));
    }
    if launchpad_withheld > 0 {
        notes.push(format!(
            "disclosure: launchpad scope withheld {} candidate(s) (classes public-github + graph-internal + own; secret tier and other users' private content are never served)",
            launchpad_withheld,
        ));
    }
    // Full-content payloads (the parent message, hydration)
    // carry text beyond the classified chunk itself; a public
    // surface cannot safely filter them at chunk granularity,
    // so they are withheld there outright (design section 4:
    // "if an output cannot be safely filtered, withhold it").
    let withhold_full_content = opts.launchpad.is_some()
        || (opts.context == DisclosureContext::PublicSurface
            && (opts.with_message || opts.parameters.hydrate > 0));
    if withhold_full_content {
        if opts.launchpad.is_some()
            && (opts.with_message || opts.parameters.hydrate > 0 || opts.expand > 0)
        {
            notes.push(
                "disclosure: launchpad scope withholds full-content message/hydration/expansion payloads"
                    .to_string(),
            );
        }
        if opts.context == DisclosureContext::PublicSurface
            && (opts.with_message || opts.parameters.hydrate > 0)
        {
            notes.push(
                "disclosure: context public-surface withholds full-content message/hydration payloads"
                    .to_string(),
            );
        }
    }

    let mut out = if opts.parameters.raw_mode == RawMode::Branches {
        // Pre-fusion branch rows, exactly as the branches
        // produced them (design s3.3 --raw=branches): no fusion,
        // no grouping, no detail fetch beyond the disclosure
        // pass above.
        let mut rows = Vec::new();
        for (branch, hits) in [("fts", &pools.fts), ("vector", &pools.vector)] {
            for (i, hit) in hits.iter().enumerate() {
                if !permitted.contains(&hit.chunk_id) {
                    continue;
                }
                let mut row = Map::new();
                row.insert("chunk_id".into(), json!(hit.chunk_id));
                row.insert("branch".into(), json!(branch));
                row.insert("rank".into(), json!(i + 1));
                if let Some(dist) = hit.dist {
                    row.insert("vector_distance".into(), json!(round6(dist)));
                }
                rows.push(Json::Object(row));
            }
        }
        let mut env = envelope(backend, opts, filters, Json::Array(rows), &notes);
        env.as_object_mut()
            .expect("envelope is an object")
            .insert("raw".into(), json!("branches"));
        env
    } else if opts.group_by_session && opts.parameters.raw_mode == RawMode::Off {
        grouped_output(
            backend, opts, filters, &ranked, &vec_dist, &permitted, &notes,
        )?
    } else {
        // Take the top-k *permitted* candidates: a withheld
        // candidate must not shrink the page (the same
        // filter-before-serve rule the branch queries apply
        // to the caller ceiling).
        let mut results = Vec::new();
        let mut span_record = SpanRecord::default();
        for e in &ranked {
            if results.len() >= opts.k {
                break;
            }
            if !permitted.contains(&e.chunk_id) {
                continue;
            }
            let Some(d) = all_details.get(&e.chunk_id) else {
                continue;
            };
            let mut entry = result_entry(
                backend,
                opts,
                filters.max_sensitivity,
                e,
                d,
                &vec_dist,
                &mut span_record,
            )?;
            // Hydration: the first `hydrate` RENDERED results
            // (details present) gain full content — except on a
            // public surface, where full-content payloads are
            // withheld outright (see the disclosure pass above),
            // and except a payload the span filter cannot make
            // safe (#12624), which is omitted whole and counted
            // in the notes below.
            if !withhold_full_content
                && results.len() < opts.parameters.hydrate
                && let Some(hydrated) = hydrate_entry(
                    backend,
                    d,
                    opts.context,
                    filters.max_sensitivity,
                    &mut span_record,
                )?
            {
                entry
                    .as_object_mut()
                    .expect("result entry is an object")
                    .insert("hydrated".into(), hydrated);
            }
            results.push(entry);
        }
        span_record.push_notes(&mut notes, opts.context, filters.max_sensitivity);
        let mut env = envelope(backend, opts, filters, Json::Array(results), &notes);
        if opts.parameters.raw_mode == RawMode::Ungrouped {
            env.as_object_mut()
                .expect("envelope is an object")
                .insert("raw".into(), json!("ungrouped"));
        }
        env
    };
    if opts.mode.uses_vector() {
        // Provenance: exactly which model/table produced the pool.
        let mut v = Map::new();
        v.insert("model".into(), Json::String(opts.model.clone()));
        v.insert(
            "table".into(),
            Json::String(backend.vec_table().to_string()),
        );
        v.insert("embedder".into(), Json::String(opts.embedder_label.clone()));
        v.insert(
            "trunc".into(),
            if opts.trunc > 0 {
                json!(opts.trunc)
            } else {
                Json::Null
            },
        );
        v.insert("pool".into(), json!(opts.pool));
        v.insert(
            "vector_backend".into(),
            Json::String(opts.vector_backend.as_str().to_string()),
        );
        out.as_object_mut()
            .expect("envelope is an object")
            .insert("vector".into(), Json::Object(v));
    }
    // Query-as-data (#18607, design section 6.3): every response
    // envelope carries the `versions` short form next to
    // `query_id`, gathered once from the same provenance the
    // trace record carries, so a caller can cite the versions
    // that produced an answer without fetching the record.
    let provenance = Provenance::gather(opts, &pools);
    out.as_object_mut()
        .expect("envelope is an object")
        .insert("versions".into(), provenance.versions_short_form());
    // The Launchpad scope is always stated on its answer (#30921):
    // a scoped envelope names the user and the classes it ran
    // under, so a served answer can never be mistaken for an
    // unscoped one downstream.
    if let Some(scope) = &opts.launchpad {
        out.as_object_mut()
            .expect("envelope is an object")
            .insert("launchpad".into(), scope.describe());
    }
    if let (Some(job), Some((instant, started_ms))) = (trace, trace_started) {
        // Trace capture (issue #9973): resolve details for EVERY
        // pool entrant (not only the served top-k), build the
        // record, and persist it before the response is released.
        // Fail-closed: any failure here fails the search. The
        // disclosure pass above already resolved every ranked
        // candidate's details; withheld candidates appear in
        // the record as considered-but-not-served.
        let details = &all_details;
        let mut served: Vec<i64> = Vec::new();
        collect_served(out.get("results"), &mut served);
        // Query-embed store (#18608, design section 3.1): the
        // vector the vector branch computed is persisted once
        // per distinct query — or withheld by the section 3.3
        // retention gate — before the trace record carries its
        // outcome. Behind the same fail-closed discipline as
        // the trace: a store failure fails the search. FTS-only
        // searches computed no vector; their embeds arrive via
        // the section 3.2 async path, so the key stays null.
        let query_embed = match (job.embed_store, &qvec) {
            (Some(store), Some(vector)) => Some(store.record(&QueryEmbedInput {
                query: &opts.query,
                model: &opts.model,
                vector,
                first_query_id: &job.query_id,
                ts: &rfc3339_utc(started_ms),
                context: opts.context,
                retain_query_text: job.ctx.retain_query_text,
            })?),
            _ => None,
        };
        let record = build_trace_record(
            &job.query_id,
            &job.ctx,
            started_ms,
            instant.elapsed().as_millis() as u64,
            opts,
            filters,
            backend.name(),
            &pools,
            &ranked,
            rescore_trace.as_ref(),
            &vec_dist,
            details,
            &served,
            &provenance,
            query_embed.as_ref(),
        );
        job.sink.write_trace(&record)?;
        out.as_object_mut()
            .expect("envelope is an object")
            .insert("query_id".into(), Json::String(job.query_id.clone()));
    }
    Ok(out)
}

/// Chunk ids in rendered order, walking the envelope's results
/// (flat entries carry `chunk_id` directly; grouped session
/// entries nest them) — the trace's served set.
fn collect_served(v: Option<&Json>, acc: &mut Vec<i64>) {
    match v {
        Some(Json::Array(items)) => {
            for it in items {
                collect_served(Some(it), acc);
            }
        }
        Some(Json::Object(map)) => {
            if let Some(id) = map.get("chunk_id").and_then(Json::as_i64)
                && !acc.contains(&id)
            {
                acc.push(id);
            }
            for val in map.values() {
                if val.is_array() {
                    collect_served(Some(val), acc);
                }
            }
        }
        _ => {}
    }
}

/// One hydrated payload (#9942): the full chunk text plus the
/// full, UNCAPPED message text from the backend's content store.
/// This is the explicit full-content path -- unlike
/// --with-message's display payload, nothing is truncated. (On
/// the shard path the tier content stores hydrate separately,
/// #6664; this covers the monolith backends, whose message store
/// IS the content store.)
///
/// The message text is a full-content payload, so it is
/// span-filtered per sibling chunk (#12624, see
/// [`span_filter_payload`]). `None` means the payload could not
/// be safely filtered and is withheld whole: the caller omits
/// the `hydrated` field, and the withholding is tallied in
/// `record` for the envelope notes.
fn hydrate_entry(
    backend: &dyn SearchBackend,
    d: &ChunkDetail,
    context: DisclosureContext,
    grant: Sensitivity,
    record: &mut SpanRecord,
) -> Result<Option<Json>> {
    let message = match backend.message(&d.message_id)? {
        Some(m) => {
            match span_filter_payload(backend, &d.message_id, &m.text, &m.text, context, grant)? {
                Some((text, withheld)) => {
                    record.spans_withheld += withheld;
                    json!({
                        "id": m.id,
                        "role": m.role,
                        "text": text,
                        "truncated": false,
                    })
                }
                None => {
                    record.payloads_withheld += 1;
                    return Ok(None);
                }
            }
        }
        None => Json::Null,
    };
    Ok(Some(json!({
        "chunk_text": d.text,
        "message": message,
    })))
}

/// The Python's `run_get_chunk`: a by-id lookup with NO caller
/// sensitivity ceiling (an explicit-id tool, like the Python).
/// The local-owner disclosure context still applies (#12404):
/// its ceiling is `secret-bearing`, so the only content this
/// entry point withholds that the Python served is
/// `excluded_personal_life` content, ineligible in every
/// context (design section 4).
pub fn run_get_chunk(backend: &dyn SearchBackend, chunk_id: i64, neighbors: usize) -> Result<Json> {
    run_get_chunk_with_context(
        backend,
        chunk_id,
        neighbors,
        DisclosureContext::LocalOwner,
        Sensitivity::Sensitive,
    )
}

/// `run_get_chunk` under an explicit disclosure context: the
/// chunk itself must be permitted by the context (a withheld
/// chunk reads exactly like a missing one — the lookup must not
/// confirm that classified content exists), and neighbor
/// expansion is filtered by each neighbor's own classification.
///
/// `grant` is the caller's sensitivity ceiling. `get-chunk` stays
/// an explicit-id tool with no caller ceiling on the chunk gate
/// (the context alone decides, as the Python did), but every
/// derived payload — occurrence provenance and neighbor
/// expansion — is bounded by grant ∩ context, so a narrower
/// caller never learns higher-ceiling source locators.
pub fn run_get_chunk_with_context(
    backend: &dyn SearchBackend,
    chunk_id: i64,
    neighbors: usize,
    context: DisclosureContext,
    grant: Sensitivity,
) -> Result<Json> {
    let details = backend.chunk_details(&[chunk_id])?;
    let Some(d) = details.iter().find(|d| d.chunk_id == chunk_id) else {
        return Err(Error::fatal(format!("chunk {chunk_id} not found")));
    };
    if !context.permits(chunk_classification(d.eff_sensitivity.as_deref())) {
        return Err(Error::fatal(format!("chunk {chunk_id} not found")));
    }
    let effective = context.effective_ceiling(grant);
    let mut msg = Map::new();
    msg.insert("id".into(), Json::String(d.message_id.clone()));
    msg.insert(
        "role".into(),
        d.m_role
            .as_ref()
            .map_or(Json::Null, |r| Json::String(r.clone())),
    );
    msg.insert("session_id".into(), Json::String(d.session_id.clone()));
    let mut out = Map::new();
    out.insert("chunk_id".into(), json!(d.chunk_id));
    out.insert("text".into(), Json::String(d.text.clone()));
    out.insert("chunk_idx".into(), json!(d.chunk_idx));
    out.insert("message".into(), Json::Object(msg));
    out.insert("session".into(), session_obj(d));
    out.insert("session_id".into(), Json::String(d.session_id.clone()));
    // #3125 rule 3 read side: every recorded place this chunk's
    // content was found. The lookup key is the canonical hash
    // (content identity, not the per-shard chunk id); the caller's
    // ceiling gates which tiers may contribute, exactly as the
    // vector fan-out enforces it. Backends with no registry
    // (monolith, local publish) report none, and the field is
    // then absent rather than empty — same shape rule as `notes`.
    let occurrences = backend.occurrences(
        &sha256_hex(d.text.as_bytes()),
        TierCeiling::from_sensitivity(effective),
        effective,
    )?;
    if !occurrences.is_empty() {
        out.insert(
            "occurrences".into(),
            Json::Array(occurrences.iter().map(|o| o.to_json()).collect()),
        );
    }
    if neighbors > 0 {
        out.insert(
            "context".into(),
            neighbor_map(backend, d, neighbors, context, effective)?,
        );
    }
    let notes = backend.notes();
    if !notes.is_empty() {
        out.insert("notes".into(), json!(notes));
    }
    Ok(Json::Object(out))
}

/// The by-id lookup under a Launchpad scope (#30921): the chunk
/// must satisfy the scope predicate, and a withheld chunk reads
/// exactly like a missing one — the lookup must not confirm that
/// classified content exists. Neighbor expansion is withheld
/// under a scope (neighbor text is classified by sensitivity
/// only, so it cannot be safely filtered by source/owner class);
/// the served payload is the admitted chunk itself, under the
/// local-owner context like the unscoped explicit-id path.
pub fn run_get_chunk_scoped(
    backend: &dyn SearchBackend,
    chunk_id: i64,
    scope: &LaunchpadScope,
    grant: Sensitivity,
) -> Result<Json> {
    let details = backend.chunk_details(&[chunk_id])?;
    let Some(d) = details.iter().find(|d| d.chunk_id == chunk_id) else {
        return Err(Error::fatal(format!("chunk {chunk_id} not found")));
    };
    let owners = backend
        .chunk_owners(&[chunk_id])?
        .remove(&chunk_id)
        .unwrap_or_default();
    let facts = CandidateFacts::from_detail(d, None, owners);
    if !scope.admits(&facts) {
        return Err(Error::fatal(format!("chunk {chunk_id} not found")));
    }
    // `grant` bounds the derived payloads (occurrence
    // provenance) exactly as on the unscoped path: the scope
    // narrows what may be served, it never widens the caller's
    // ceiling.
    run_get_chunk_with_context(backend, chunk_id, 0, DisclosureContext::LocalOwner, grant)
}

fn details_map(backend: &dyn SearchBackend, ids: &[i64]) -> Result<HashMap<i64, ChunkDetail>> {
    let rows = backend.chunk_details(ids)?;
    Ok(rows.into_iter().map(|d| (d.chunk_id, d)).collect())
}

fn envelope(
    backend: &dyn SearchBackend,
    opts: &SearchOptions,
    filters: &Filters,
    results: Json,
    notes: &[String],
) -> Json {
    let mut out = Map::new();
    out.insert("query".into(), Json::String(opts.query.clone()));
    out.insert("mode".into(), Json::String(opts.mode.as_str().to_string()));
    out.insert("backend".into(), Json::String(backend.name().to_string()));
    out.insert("filters_applied".into(), filters.describe());
    out.insert("results".into(), results);
    if !notes.is_empty() {
        out.insert("notes".into(), json!(notes));
    }
    Json::Object(out)
}

fn session_obj(d: &ChunkDetail) -> Json {
    let mut s = Map::new();
    s.insert(
        "title".into(),
        d.s_title
            .as_ref()
            .map_or(Json::Null, |v| Json::String(v.clone())),
    );
    s.insert(
        "client".into(),
        d.s_client
            .as_ref()
            .map_or(Json::Null, |v| Json::String(v.clone())),
    );
    s.insert(
        "created_at".into(),
        d.s_created_at
            .as_ref()
            .map_or(Json::Null, |v| Json::String(v.clone())),
    );
    s.insert(
        "kind".into(),
        d.l_kind
            .as_ref()
            .map_or(Json::Null, |v| Json::String(v.clone())),
    );
    s.insert(
        "topics".into(),
        Json::Array(crate::types::parse_json_list(d.l_topics.as_deref())),
    );
    s.insert(
        "projects".into(),
        Json::Array(crate::types::parse_json_list(d.l_projects.as_deref())),
    );
    s.insert(
        "sensitivity".into(),
        d.eff_sensitivity.as_ref().map_or(Json::Null, |v| {
            Json::String(
                Sensitivity::from_published_name(v)
                    .map_or_else(|| v.clone(), |rung| rung.canonical_name().to_owned()),
            )
        }),
    );
    Json::Object(s)
}

#[allow(clippy::too_many_arguments)]
fn result_entry(
    backend: &dyn SearchBackend,
    opts: &SearchOptions,
    grant: Sensitivity,
    e: &FusedEntry,
    d: &ChunkDetail,
    vec_dist: &HashMap<i64, Option<f64>>,
    record: &mut SpanRecord,
) -> Result<Json> {
    let mut entry = Map::new();
    entry.insert("chunk_id".into(), json!(e.chunk_id));
    entry.insert("session_id".into(), Json::String(d.session_id.clone()));
    entry.insert("score".into(), json!(round6(e.score)));
    entry.insert("rank_sources".into(), e.rank_sources_json());
    entry.insert("text".into(), Json::String(d.text.clone()));
    entry.insert("session".into(), session_obj(d));
    entry_chunk_extras(backend, opts, grant, e, d, vec_dist, &mut entry, record)?;
    Ok(Json::Object(entry))
}

/// vector_distance / context / message — the trailing fields
/// shared by flat result entries and grouped chunk entries.
#[allow(clippy::too_many_arguments)]
fn entry_chunk_extras(
    backend: &dyn SearchBackend,
    opts: &SearchOptions,
    grant: Sensitivity,
    e: &FusedEntry,
    d: &ChunkDetail,
    vec_dist: &HashMap<i64, Option<f64>>,
    entry: &mut Map<String, Json>,
    record: &mut SpanRecord,
) -> Result<()> {
    if let Some(Some(dist)) = vec_dist.get(&e.chunk_id) {
        entry.insert("vector_distance".into(), json!(round6(*dist)));
    }
    // Under a Launchpad scope (#30921) both payloads below are
    // withheld outright: neighbor text and the parent message
    // carry content beyond the classified chunk, and the span /
    // neighbor filters classify by sensitivity only — they
    // cannot apply the scope's source/owner classes. An output
    // that cannot be safely filtered is withheld (design
    // section 4); the withholding is noted at the boundary.
    if opts.expand > 0 && opts.launchpad.is_none() {
        entry.insert(
            "context".into(),
            neighbor_map(backend, d, opts.expand, opts.context, grant)?,
        );
    }
    // The parent message is a full-content payload: it carries
    // text beyond the classified chunk, so on a public surface
    // it is withheld outright (design section 4). Other
    // contexts gate it on the served chunk's own classification
    // via the disclosure pass that admitted the chunk, and
    // span-filter it per sibling chunk (#12624).
    if opts.with_message
        && opts.context != DisclosureContext::PublicSurface
        && opts.launchpad.is_none()
    {
        entry.insert(
            "message".into(),
            message_obj(backend, d, opts.context, grant, record)?,
        );
    }
    Ok(())
}

/// The Python's `neighbor_map`, with disclosure filtering
/// (#12404): neighbor rows come from a raw adjacency query that
/// carries no classification, so each neighbor's own detail row
/// decides whether its text may cross this boundary. A neighbor
/// with no detail row is withheld (fail-closed).
fn neighbor_map(
    backend: &dyn SearchBackend,
    d: &ChunkDetail,
    n: usize,
    context: DisclosureContext,
    grant: Sensitivity,
) -> Result<Json> {
    let n = i64::try_from(n)
        .map_err(|_| Error::fatal("neighbor count does not fit in the backend's signed range"))?;
    let rows = backend.neighbors(&d.message_id, d.chunk_idx, n)?;
    let ids: Vec<i64> = rows.iter().map(|r| r.chunk_id).collect();
    let details = details_map(backend, &ids)?;
    let mut before = Vec::new();
    let mut after = Vec::new();
    for r in &rows {
        let permitted = details.get(&r.chunk_id).is_some_and(|nd| {
            context.permits_with_grant(chunk_classification(nd.eff_sensitivity.as_deref()), grant)
        });
        if !permitted {
            continue;
        }
        let item = json!({"chunk_id": r.chunk_id, "text": r.text});
        if r.chunk_idx < d.chunk_idx {
            before.push(item);
        } else if r.chunk_idx > d.chunk_idx {
            after.push(item);
        }
    }
    Ok(json!({"before": before, "after": after}))
}

/// The span filter's running tally for one search: how many
/// message spans were omitted from full-content payloads, and
/// how many payloads were withheld whole because they could
/// not be safely filtered (#12624). Rendered into the envelope
/// notes by [`SpanRecord::push_notes`] — withholding is on the
/// record, never silent (the #12404 note idiom).
#[derive(Debug, Default)]
struct SpanRecord {
    spans_withheld: usize,
    payloads_withheld: usize,
}

impl SpanRecord {
    fn push_notes(&self, notes: &mut Vec<String>, context: DisclosureContext, grant: Sensitivity) {
        if self.spans_withheld > 0 {
            notes.push(format!(
                "disclosure: context {} withheld {} message span(s) (context ceiling {}, caller ceiling {})",
                context.name(),
                self.spans_withheld,
                context.ceiling().name(),
                grant.name(),
            ));
        }
        if self.payloads_withheld > 0 {
            notes.push(format!(
                "disclosure: context {} withheld {} message payload(s) that could not be span-filtered (context ceiling {}, caller ceiling {})",
                context.name(),
                self.payloads_withheld,
                context.ceiling().name(),
                grant.name(),
            ));
        }
    }
}

/// Span-level disclosure filtering for full-content payloads
/// (#12624): the rule for `--with-message` and hydration
/// payloads under the non-public contexts. (A public surface
/// withholds these payloads outright — see the disclosure pass
/// in `run_search_impl`.)
///
/// A payload is the whole text of the served chunk's message,
/// and a message spans every chunk cut from it. Chunk
/// classification is per-chunk, so the payload can carry text
/// belonging to sibling chunks that classify higher than the
/// served chunk. The rule: every chunk of the message is
/// classified from its detail row and tested with the same
/// grant ∩ context intersection the disclosure pass applies
/// to candidates ([`DisclosureContext::permits_with_grant`] —
/// so `excluded_personal_life` text never crosses, in any
/// context, and a chunk with no detail row fails closed). The
/// text of a chunk that fails is a withheld span: every
/// occurrence of it in the message text is omitted from the
/// served text (omission is this codebase's withholding idiom;
/// the count is recorded in the envelope notes). Text that
/// belongs to no chunk — measured at roughly two-thirds of
/// message text in the publish corpus, the chunker is
/// selective — is not a sibling chunk's text and rides on the
/// served chunk's own gate, as #12404 established.
///
/// Corpus measurement (2026-11-22, the publish corpus:
/// 107,639 chunks over 71,551 messages with chunks, 6,044 of
/// them multi-chunk): zero messages mix classifications today
/// — per-chunk sensitivity is uniform within every message —
/// so this filter is a guard for the day per-embed
/// classification (#12408) starts diverging inside a message,
/// not a fix for a live leak.
///
/// Returns `Some((served_text, spans_withheld))`, or `None`
/// when the payload cannot be safely filtered: a failing
/// chunk whose text occurs nowhere in the message text (a
/// store inconsistency — its span cannot be proven absent in
/// the form the payload carries) withholds the payload whole,
/// per design section 4's rule for outputs that cannot be
/// safely filtered. `served` is the exact text about to be
/// served (the capped prefix for `--with-message`, the full
/// text for hydration) and must be a prefix of `full_text`;
/// spans are located in `full_text`, and only the part inside
/// `served` is filtered or counted.
fn span_filter_payload(
    backend: &dyn SearchBackend,
    message_id: &str,
    full_text: &str,
    served: &str,
    context: DisclosureContext,
    grant: Sensitivity,
) -> Result<Option<(String, usize)>> {
    let chunks = backend.message_chunks(message_id)?;
    if chunks.is_empty() {
        return Ok(Some((served.to_string(), 0)));
    }
    let ids: Vec<i64> = chunks.iter().map(|c| c.chunk_id).collect();
    let details = details_map(backend, &ids)?;
    // The message's chunks that fail the intersection. A chunk
    // with no detail row is withheld (fail-closed), matching
    // neighbor_map's rule for unclassified neighbors.
    let failing: Vec<&NeighborRow> = chunks
        .iter()
        .filter(|c| {
            !details.get(&c.chunk_id).is_some_and(|d| {
                context
                    .permits_with_grant(chunk_classification(d.eff_sensitivity.as_deref()), grant)
            })
        })
        .collect();
    if failing.is_empty() {
        return Ok(Some((served.to_string(), 0)));
    }
    // Locate every occurrence of every failing chunk's text in
    // the message text: those byte ranges may not cross. (All
    // occurrences, not one located span per chunk — a failing
    // chunk's text can repeat in the message, and a repeat is
    // the same classified text.)
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for c in &failing {
        if c.text.is_empty() {
            // An empty chunk contributes no text to withhold.
            continue;
        }
        let mut found = false;
        let mut from = 0usize;
        while let Some(off) = full_text[from..].find(c.text.as_str()) {
            let start = from + off;
            ranges.push((start, start + c.text.len()));
            found = true;
            from = start + 1;
        }
        if !found {
            return Ok(None);
        }
    }
    // Merge the ranges against the served prefix and rebuild
    // the text without them. Ranges are byte ranges on char
    // boundaries (each is a found &str occurrence), and
    // `served` is a prefix of `full_text` ending on a char
    // boundary, so every slice below is boundary-safe.
    ranges.sort_unstable();
    let limit = served.len();
    let mut out = String::with_capacity(limit);
    let mut cursor = 0usize;
    let mut withheld = 0usize;
    for (start, end) in ranges {
        if start >= limit {
            break;
        }
        let end = end.min(limit);
        if start > cursor {
            out.push_str(&full_text[cursor..start]);
        }
        if end > cursor {
            withheld += 1;
            cursor = end;
        }
    }
    if cursor < limit {
        out.push_str(&full_text[cursor..limit]);
    }
    Ok(Some((out, withheld)))
}

/// The Python's `message_obj` (null when the message is gone —
/// or when its payload cannot be safely span-filtered, #12624:
/// a withheld payload reads exactly like an absent one, and
/// the withholding is tallied in `record`).
fn message_obj(
    backend: &dyn SearchBackend,
    d: &ChunkDetail,
    context: DisclosureContext,
    grant: Sensitivity,
    record: &mut SpanRecord,
) -> Result<Json> {
    let Some(m) = backend.message(&d.message_id)? else {
        return Ok(Json::Null);
    };
    let truncated = m.text.chars().count() > MESSAGE_TEXT_CAP;
    let capped: String = m.text.chars().take(MESSAGE_TEXT_CAP).collect();
    match span_filter_payload(backend, &d.message_id, &m.text, &capped, context, grant)? {
        Some((text, withheld)) => {
            record.spans_withheld += withheld;
            Ok(json!({
                "id": m.id,
                "role": m.role,
                "text": text,
                "truncated": truncated,
            }))
        }
        None => {
            record.payloads_withheld += 1;
            Ok(Json::Null)
        }
    }
}

struct Group {
    session_id: String,
    score: f64,
    hit_count: usize,
    first_detail: ChunkDetail,
    chunks: Vec<(FusedEntry, ChunkDetail)>,
}

/// The Python's `grouped_output`: session score = best chunk
/// score; sessions ordered by (best score, hit count), first-seen
/// order breaking full ties (Python's sort is stable; so is
/// Rust's `sort_by`).
fn grouped_output(
    backend: &dyn SearchBackend,
    opts: &SearchOptions,
    filters: &Filters,
    ranked: &[FusedEntry],
    vec_dist: &HashMap<i64, Option<f64>>,
    permitted: &std::collections::HashSet<i64>,
    notes: &[String],
) -> Result<Json> {
    // The consideration window is k * 10, but k is unbounded at
    // every boundary that reaches this function (CLI, service), so
    // the multiplication must saturate: a wrap-range k would
    // otherwise wrap the window to near zero in release builds
    // (silently truncating the grouped results) and panic in
    // debug builds (#5423). Saturation makes a huge k behave as
    // "consider everything", which the .min(ranked.len()) then
    // bounds to the actual candidate list.
    let window = opts.k.saturating_mul(10).max(opts.pool).min(ranked.len());
    let consideration = &ranked[..window];
    let ids: Vec<i64> = consideration.iter().map(|e| e.chunk_id).collect();
    let details = details_map(backend, &ids)?;
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Group> = HashMap::new();
    for e in consideration {
        // Disclosure pass (#12404): a withheld candidate
        // contributes neither a chunk nor a hit_count.
        if !permitted.contains(&e.chunk_id) {
            continue;
        }
        let Some(d) = details.get(&e.chunk_id) else {
            continue;
        };
        let sid = d.session_id.clone();
        if !groups.contains_key(&sid) {
            order.push(sid.clone());
            groups.insert(
                sid.clone(),
                Group {
                    session_id: sid.clone(),
                    score: e.score,
                    hit_count: 0,
                    first_detail: d.clone(),
                    chunks: Vec::new(),
                },
            );
        }
        let g = groups.get_mut(&sid).expect("group just inserted");
        g.hit_count += 1;
        if e.score > g.score {
            g.score = e.score;
        }
        g.chunks.push((e.clone(), d.clone()));
    }
    let mut sorted: Vec<Group> = order
        .into_iter()
        .map(|sid| groups.remove(&sid).expect("group exists"))
        .collect();
    sorted.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.hit_count.cmp(&a.hit_count))
    });
    sorted.truncate(opts.k);
    let mut results = Vec::new();
    let mut span_record = SpanRecord::default();
    for g in &sorted {
        let mut chunks = Vec::new();
        for (e, d) in g.chunks.iter().take(5) {
            let mut ce = Map::new();
            ce.insert("chunk_id".into(), json!(e.chunk_id));
            ce.insert("score".into(), json!(round6(e.score)));
            ce.insert("rank_sources".into(), e.rank_sources_json());
            ce.insert("text".into(), Json::String(d.text.clone()));
            entry_chunk_extras(
                backend,
                opts,
                filters.max_sensitivity,
                e,
                d,
                vec_dist,
                &mut ce,
                &mut span_record,
            )?;
            chunks.push(Json::Object(ce));
        }
        let mut entry = Map::new();
        entry.insert("session_id".into(), Json::String(g.session_id.clone()));
        entry.insert("score".into(), json!(round6(g.score)));
        entry.insert("hit_count".into(), json!(g.hit_count));
        entry.insert("session".into(), session_obj(&g.first_detail));
        entry.insert("chunks".into(), Json::Array(chunks));
        results.push(Json::Object(entry));
    }
    let mut notes = notes.to_vec();
    span_record.push_notes(&mut notes, opts.context, filters.max_sensitivity);
    Ok(envelope(
        backend,
        opts,
        filters,
        Json::Array(results),
        &notes,
    ))
}

#[cfg(test)]
mod trace_tests {
    use super::*;
    use crate::trace::{JsonlTraceSink, TraceContext};
    use crate::types::{BranchHit, MessageRow, NeighborRow};
    use std::sync::Mutex;

    struct StubBackend;
    impl SearchBackend for StubBackend {
        fn name(&self) -> &'static str {
            "local"
        }
        fn vec_table(&self) -> &str {
            "vec_stub"
        }
        fn notes(&self) -> Vec<String> {
            Vec::new()
        }
        fn branch_pools(&self, _q: &BranchQuery, _f: &Filters) -> Result<BranchPools> {
            Ok(BranchPools {
                fts: vec![
                    BranchHit {
                        chunk_id: 1,
                        dist: None,
                    },
                    BranchHit {
                        chunk_id: 2,
                        dist: None,
                    },
                    BranchHit {
                        chunk_id: 3,
                        dist: None,
                    },
                ],
                vector: vec![BranchHit {
                    chunk_id: 2,
                    dist: Some(0.25),
                }],
                candidate_models: Default::default(),
                candidate_corpora: Default::default(),
                corpus_watermark: None,
            })
        }
        fn chunk_details(&self, ids: &[i64]) -> Result<Vec<ChunkDetail>> {
            Ok(ids
                .iter()
                .map(|&id| ChunkDetail {
                    chunk_id: id,
                    text: format!("text {id}"),
                    chunk_idx: 0,
                    message_id: format!("m{id}"),
                    m_role: None,
                    session_id: "s1".into(),
                    s_title: None,
                    s_client: None,
                    s_created_at: None,
                    l_kind: None,
                    l_topics: None,
                    l_projects: None,
                    eff_sensitivity: Some("internal".into()),
                })
                .collect())
        }
        fn neighbors(&self, _m: &str, _i: i64, _n: i64) -> Result<Vec<NeighborRow>> {
            Ok(Vec::new())
        }
        fn message(&self, _m: &str) -> Result<Option<MessageRow>> {
            Ok(None)
        }
    }

    struct StubEmbedder;
    impl QueryEmbedder for StubEmbedder {
        fn embed_query(&self, _t: &str, _trunc: usize) -> Result<Vec<f32>> {
            Ok(vec![0.1, 0.2])
        }
    }

    #[derive(Default)]
    struct VecSink {
        records: Mutex<Vec<Json>>,
    }
    impl TraceSink for VecSink {
        fn write_trace(&self, record: &Json) -> Result<()> {
            self.records.lock().unwrap().push(record.clone());
            Ok(())
        }
    }

    struct FailSink;
    impl TraceSink for FailSink {
        fn write_trace(&self, _record: &Json) -> Result<()> {
            Err(Error::backend("trace sink unavailable (test)"))
        }
    }

    /// The local operator's maximal grant: the stub chunks'
    /// non-ladder labels fail closed to secret-bearing under
    /// the disclosure pass, so the harness's ceiling must be
    /// secret-bearing for the chunks to be servable at all.
    fn local_filters() -> Filters {
        Filters::new(vec![], vec![], vec![], vec![], "secret-bearing", None, None).expect("filters")
    }

    fn fts_opts(k: usize) -> SearchOptions {
        SearchOptions {
            mode: SearchMode::Fts,
            k,
            // The harness models the local operator surface;
            // its stub labels are non-ladder values, which the
            // disclosure pass fail-closes to secret-bearing.
            context: DisclosureContext::LocalOwner,
            ..SearchOptions::new("backup database")
        }
    }

    #[test]
    fn traced_search_records_every_pool_entrant_and_returns_query_id() {
        let sink = VecSink::default();
        let ctx = TraceContext::new("cli", "user", "test");
        let out = run_search_traced(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &fts_opts(1),
            &sink,
            ctx,
        )
        .unwrap();
        let query_id = out
            .get("query_id")
            .and_then(Json::as_str)
            .expect("envelope carries query_id")
            .to_string();
        let records = sink.records.lock().unwrap();
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(rec["schema"], "atlas-query-trace/v1");
        assert_eq!(rec["query_id"], query_id);
        assert_eq!(rec["retry_of"], Json::Null);
        assert_eq!(rec["pool_counts"]["merged"], 3);
        assert_eq!(rec["pool_counts"]["served"], 1);
        let results = rec["results"].as_array().unwrap();
        assert_eq!(results.len(), 3, "every pool entrant is traced");
        let served: Vec<&Json> = results
            .iter()
            .filter(|r| r["stages"]["final"]["served"] == true)
            .collect();
        assert_eq!(served.len(), 1);
        assert_eq!(served[0]["stages"]["final"]["rank"], 1);
        let unserved = results
            .iter()
            .find(|r| r["chunk_id"] == 3)
            .expect("chunk 3 entered the pool and was not served");
        assert_eq!(unserved["stages"]["final"]["served"], false);
        assert_eq!(unserved["stages"]["final"]["rank"], Json::Null);
        assert_eq!(unserved["stages"]["merge"]["rank_sources"]["fts"], 3);
        assert_eq!(unserved["stages"]["merge"]["rank_after_fusion"], 3);
        // Ranking behaviour unchanged: the untraced envelope is the
        // traced envelope minus query_id.
        let plain =
            run_search(&StubBackend, &StubEmbedder, &local_filters(), &fts_opts(1)).unwrap();
        let mut stripped = out.clone();
        stripped.as_object_mut().unwrap().remove("query_id");
        assert_eq!(stripped, plain);
    }

    #[test]
    fn traced_search_with_query_embed_store_persists_the_query_vector() {
        // Oracle (#18608, design section 3): a vector search
        // with the store attached persists its query vector as
        // atlas-query-embed/v1, the trace carries the outcome,
        // a repeat reuses the embed_id without a second line,
        // and the section 3.3 retention gate withholds the
        // vector (stored: false) when the surface may not keep
        // the query text.
        let dir = std::env::temp_dir().join(format!(
            "atlas-search-embed-store-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = QueryEmbedStore::new(dir.clone());
        let sink = VecSink::default();
        let opts = SearchOptions {
            mode: SearchMode::Vector,
            context: DisclosureContext::LocalOwner,
            ..SearchOptions::new("backup database")
        };
        let mut ctx = TraceContext::new("cli", "user", "test");
        ctx.retain_query_text = true;
        for _ in 0..2 {
            run_search_traced_with_query_embeds(
                &StubBackend,
                &StubEmbedder,
                &local_filters(),
                &opts,
                &sink,
                ctx.clone(),
                &store,
            )
            .unwrap();
        }
        let embed_lines: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("atlas-query-embeds-")
            })
            .flat_map(|e| {
                std::fs::read_to_string(e.path())
                    .unwrap()
                    .lines()
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(embed_lines.len(), 1, "one line per distinct query");
        let embed_rec: Json = serde_json::from_str(&embed_lines[0]).unwrap();
        assert_eq!(embed_rec["schema"], "atlas-query-embed/v1");
        assert_eq!(embed_rec["dims"], 2);
        assert_eq!(embed_rec["classification"], "secret-bearing");
        let records = sink.records.lock().unwrap();
        assert_eq!(records.len(), 2);
        for rec in records.iter() {
            assert_eq!(rec["query_embed"]["stored"], true);
            assert_eq!(
                rec["query_embed"]["embed_id"], embed_rec["embed_id"],
                "repeat queries reuse the embed_id"
            );
            assert_eq!(rec["query_embed"]["model"], rec["query_embedding_model"]);
        }
        drop(records);
        // Retention gate: retain_query_text = false stores no
        // vector and the trace says so.
        let gated_ctx = TraceContext::new("service-api", "agent", "test");
        run_search_traced_with_query_embeds(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &opts,
            &sink,
            gated_ctx,
            &store,
        )
        .unwrap();
        let records = sink.records.lock().unwrap();
        let gated = records.last().unwrap();
        assert_eq!(gated["query_embed"]["stored"], false);
        assert_eq!(gated["query_embed"]["embed_id"], Json::Null);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trace_sink_failure_fails_the_search() {
        // Design invariant 2 (fail-closed): no silently untraced
        // success — the search errors when the trace cannot be
        // persisted.
        let err = run_search_traced(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &fts_opts(2),
            &FailSink,
            TraceContext::new("cli", "user", "test"),
        )
        .unwrap_err();
        assert!(err.to_string().contains("trace sink unavailable"));
    }

    #[test]
    fn traced_search_records_the_full_effective_parameter_vector() {
        // #5774: a benchmark number is reproducible only if the
        // trace carries every knob that produced it — the full
        // versioned query-parameter vector under its surface
        // names, plus the request-level controls.
        let sink = VecSink::default();
        let mut opts = fts_opts(2);
        opts.expand = 1;
        opts.parameters.shard_top_k = 7;
        opts.parameters.global_top_k = 9;
        opts.parameters.rrf_k = 42;
        opts.parameters.fts_weight = 2.0;
        opts.parameters.fts_multiplier = 3.0;
        opts.parameters.vector_multiplier = 0.5;
        opts.parameters.jaccard_depth = 2;
        opts.parameters.jaccard_threshold = 0.5;
        run_search_traced(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &opts,
            &sink,
            TraceContext::new("cli", "user", "test"),
        )
        .unwrap();
        let records = sink.records.lock().unwrap();
        assert_eq!(records.len(), 1);
        let params = &records[0]["parameters"];
        // Established fields are unchanged.
        assert_eq!(params["pool"], json!(100));
        assert_eq!(params["top_k"], json!(2));
        assert_eq!(params["weights"]["fts"], json!(2.0));
        // Request-level controls.
        assert_eq!(params["mode"], json!("fts"));
        assert_eq!(params["expand"], json!(1));
        assert_eq!(params["group_by_session"], json!(false));
        // The full versioned vector, under the same names the
        // CLI flags and the raw query format use.
        let qp = &params["query_parameters"];
        assert_eq!(qp["parameters_version"], json!(1));
        assert_eq!(qp["shard_top_k"], json!(7));
        assert_eq!(qp["global_top_k"], json!(9));
        assert_eq!(qp["rrf_k"], json!(42));
        assert_eq!(qp["fts_weight"], json!(2.0));
        assert_eq!(qp["vector_weight"], json!(1.0));
        assert_eq!(qp["fts_multiplier"], json!(3.0));
        assert_eq!(qp["vector_multiplier"], json!(0.5));
        assert_eq!(params["multipliers"]["fts"], json!(3.0));
        assert_eq!(params["multipliers"]["vector"], json!(0.5));
        assert_eq!(qp["jaccard_depth"], json!(2));
        assert_eq!(qp["jaccard_threshold"], json!(0.5));
        assert_eq!(qp["variant"], json!("raw"));
        assert_eq!(qp["raw_mode"], json!("off"));
        assert_eq!(params["weights"]["rescore"], json!("jaccard"));
    }

    #[test]
    fn traced_rescore_records_fusion_order_and_which_hits_were_rescored() {
        // #5774: with the Jaccard rescore on, the trace keeps the
        // fusion rank and score each entrant had before the rescore
        // reordered the pool, and marks exactly the rescored ones.
        let sink = VecSink::default();
        let mut opts = fts_opts(2);
        opts.parameters.jaccard_depth = 2;
        run_search_traced(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &opts,
            &sink,
            TraceContext::new("cli", "user", "test"),
        )
        .unwrap();
        let records = sink.records.lock().unwrap();
        let record = &records[0];
        let results = record["results"].as_array().unwrap();
        let merged = record["pool_counts"]["merged"].as_u64().unwrap();
        let depth = merged.min(2);
        assert_eq!(record["pool_counts"]["rescored"], json!(depth));
        let mut fusion_ranks: Vec<u64> = Vec::new();
        for hit in results {
            let fusion_rank = hit["stages"]["merge"]["rank_after_fusion"]
                .as_u64()
                .unwrap();
            fusion_ranks.push(fusion_rank);
            let rescore = &hit["stages"]["rescore"];
            if fusion_rank <= depth {
                assert_eq!(rescore["applied"], json!(true));
                assert_eq!(rescore["kind"], json!("jaccard"));
                assert!(rescore["score"].is_number());
            } else {
                assert_eq!(rescore["applied"], json!(false));
                assert_eq!(rescore["kind"], json!("none"));
            }
        }
        fusion_ranks.sort_unstable();
        assert_eq!(fusion_ranks, (1..=merged).collect::<Vec<u64>>());
    }

    #[test]
    fn traced_search_without_rescore_marks_no_hit_rescored() {
        let sink = VecSink::default();
        run_search_traced(
            &StubBackend,
            &StubEmbedder,
            &local_filters(),
            &fts_opts(2),
            &sink,
            TraceContext::new("cli", "user", "test"),
        )
        .unwrap();
        let records = sink.records.lock().unwrap();
        let record = &records[0];
        assert_eq!(record["pool_counts"]["rescored"], json!(0));
        assert_eq!(record["parameters"]["weights"]["rescore"], json!("none"));
        for hit in record["results"].as_array().unwrap() {
            assert_eq!(hit["stages"]["rescore"]["applied"], json!(false));
        }
    }

    #[test]
    fn jsonl_sink_appends_one_line_per_record() {
        let dir =
            std::env::temp_dir().join(format!("atlas-trace-test-{}", crate::trace::new_query_id()));
        let sink = JsonlTraceSink::new(dir.clone());
        let rec = json!({"schema": "atlas-query-trace/v1", "ts": "2026-11-14T00:00:00Z"});
        sink.write_trace(&rec).unwrap();
        sink.write_trace(&rec).unwrap();
        let body = std::fs::read_to_string(dir.join("atlas-traces-2026-11-14.jsonl")).unwrap();
        assert_eq!(body.lines().count(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod jaccard_tests {
    use super::*;
    use crate::types::{BranchHit, MessageRow, NeighborRow};

    /// The pasted passage the query quotes verbatim (chunk 2's text);
    /// chunk 1 is merely topical and wins the fused ranking.
    const PASSAGE: &str =
        "error at line forty two the database disk image is malformed beyond repair";

    struct JaccardStub;
    impl SearchBackend for JaccardStub {
        fn name(&self) -> &'static str {
            "local"
        }
        fn vec_table(&self) -> &str {
            "vec_stub"
        }
        fn notes(&self) -> Vec<String> {
            Vec::new()
        }
        fn branch_pools(&self, _q: &BranchQuery, _f: &Filters) -> Result<BranchPools> {
            Ok(BranchPools {
                fts: vec![
                    BranchHit {
                        chunk_id: 1,
                        dist: None,
                    },
                    BranchHit {
                        chunk_id: 2,
                        dist: None,
                    },
                    BranchHit {
                        chunk_id: 3,
                        dist: None,
                    },
                ],
                vector: vec![],
                candidate_models: Default::default(),
                candidate_corpora: Default::default(),
                corpus_watermark: None,
            })
        }
        fn chunk_details(&self, ids: &[i64]) -> Result<Vec<ChunkDetail>> {
            let texts: std::collections::HashMap<i64, &str> = std::collections::HashMap::from([
                (
                    1,
                    "database backup restore repair disk image troubleshooting guide",
                ),
                (2, PASSAGE),
                (
                    3,
                    "unrelated notes about cooking rice and lentils for dinner",
                ),
            ]);
            Ok(ids
                .iter()
                .map(|&id| ChunkDetail {
                    chunk_id: id,
                    text: texts.get(&id).copied().unwrap_or("").to_string(),
                    chunk_idx: 0,
                    message_id: format!("m{id}"),
                    m_role: None,
                    session_id: "s1".into(),
                    s_title: None,
                    s_client: None,
                    s_created_at: None,
                    l_kind: None,
                    l_topics: None,
                    l_projects: None,
                    eff_sensitivity: Some("internal".into()),
                })
                .collect())
        }
        fn neighbors(&self, _m: &str, _i: i64, _n: i64) -> Result<Vec<NeighborRow>> {
            Ok(Vec::new())
        }
        fn message(&self, _m: &str) -> Result<Option<MessageRow>> {
            Ok(None)
        }
    }

    struct StubEmbedder;
    impl QueryEmbedder for StubEmbedder {
        fn embed_query(&self, _t: &str, _trunc: usize) -> Result<Vec<f32>> {
            Ok(vec![0.1, 0.2])
        }
    }

    /// As in trace_tests: maximal local grant, because the
    /// stub labels fail closed to secret-bearing.
    fn local_filters() -> Filters {
        Filters::new(vec![], vec![], vec![], vec![], "secret-bearing", None, None).expect("filters")
    }

    fn opts(depth: usize) -> SearchOptions {
        let mut o = SearchOptions {
            mode: SearchMode::Fts,
            k: 3,
            // Local operator surface, as in trace_tests above.
            context: DisclosureContext::LocalOwner,
            ..SearchOptions::new(PASSAGE)
        };
        o.parameters.jaccard_depth = depth;
        o
    }

    fn result_ids(out: &Json) -> Vec<i64> {
        out["results"]
            .as_array()
            .expect("results array")
            .iter()
            .map(|r| r["chunk_id"].as_i64().expect("chunk_id"))
            .collect()
    }

    #[test]
    fn rescore_promotes_the_pasted_passage_end_to_end() {
        // Off (the production default): fused order stands, the
        // topical chunk leads.
        let off = run_search(&JaccardStub, &StubEmbedder, &local_filters(), &opts(0)).unwrap();
        assert_eq!(result_ids(&off)[0], 1);

        // On: the near-exact tier promotes the quoted passage itself
        // to rank 1, and the envelope notes the rescore.
        let on = run_search(&JaccardStub, &StubEmbedder, &local_filters(), &opts(100)).unwrap();
        assert_eq!(result_ids(&on)[0], 2);
        let notes = on["notes"].to_string();
        assert!(notes.contains("jaccard rescore"), "{notes}");
        assert!(notes.contains("1 near-exact"), "{notes}");
    }
}

#[cfg(test)]
mod session_obj_tests {
    use super::*;

    fn detail(sensitivity: Option<&str>) -> ChunkDetail {
        ChunkDetail {
            chunk_id: 1,
            text: "text".into(),
            chunk_idx: 0,
            message_id: "m1".into(),
            m_role: None,
            session_id: "s1".into(),
            s_title: None,
            s_client: None,
            s_created_at: None,
            l_kind: None,
            l_topics: None,
            l_projects: None,
            eff_sensitivity: sensitivity.map(str::to_owned),
        }
    }

    #[test]
    fn session_obj_emits_canonical_sensitivity() {
        // Oracle: the four-rung golden correspondence is
        // shareable->public, personal->internal, local-only->private,
        // and secret-bearing->sensitive. Published labels can already
        // carry either spelling, so both forms must emit that same name.
        let cases = [
            ("shareable", "public"),
            ("personal", "internal"),
            ("local-only", "private"),
            ("secret-bearing", "sensitive"),
            ("public", "public"),
            ("internal", "internal"),
            ("private", "private"),
            ("sensitive", "sensitive"),
        ];

        for (stored, expected) in cases {
            let detail = detail(Some(stored));
            let session = session_obj(&detail);
            assert_eq!(
                session["sensitivity"].as_str(),
                Some(expected),
                "stored {stored:?} should emit canonical {expected:?}"
            );
            assert_eq!(detail.eff_sensitivity.as_deref(), Some(stored));
        }
    }

    #[test]
    fn session_obj_preserves_unknown_and_absent_sensitivity() {
        let unknown = session_obj(&detail(Some("unclassified")));
        assert_eq!(unknown["sensitivity"].as_str(), Some("unclassified"));

        let absent = session_obj(&detail(None));
        assert_eq!(absent["sensitivity"], Json::Null);
    }
}

#[cfg(test)]
mod launchpad_tests {
    use super::*;
    use crate::types::{BranchHit, MessageRow, NeighborRow};

    const ALICE: &str = "alice-graph-id";
    const BOB: &str = "bob-graph-id";

    /// The #30921 design supplement section 5 matrix as a stub
    /// corpus. Chunk ids and their classification:
    ///   1  public GitHub comment            -> serve (class a)
    ///   2  Bob's internal graph forum post  -> serve (class b)
    ///   3  Alice's own private chat         -> serve (class c)
    ///   4  Bob's private chat               -> WITHHOLD
    ///   5  secret-tier chunk (GitHub signal)-> WITHHOLD
    ///   6  untiered chunk stamped Alice     -> WITHHOLD (fail closed)
    ///   7  GitHub content at internal       -> WITHHOLD
    ///   8  Alice's excluded personal life   -> WITHHOLD
    ///   9  Bob's private graph content      -> WITHHOLD
    ///  10  Alice's own public profile       -> serve (own class)
    struct LaunchpadStub;

    fn lp_detail(id: i64, client: &str, sensitivity: Option<&str>) -> ChunkDetail {
        ChunkDetail {
            chunk_id: id,
            text: format!("chunk {id} text"),
            chunk_idx: 0,
            message_id: format!("m{id}"),
            m_role: Some("user".to_string()),
            session_id: format!("s{id}"),
            s_title: None,
            s_client: Some(client.to_string()),
            s_created_at: None,
            l_kind: Some("chat".to_string()),
            l_topics: None,
            l_projects: None,
            eff_sensitivity: sensitivity.map(str::to_string),
        }
    }

    impl SearchBackend for LaunchpadStub {
        fn name(&self) -> &'static str {
            "local"
        }
        fn vec_table(&self) -> &str {
            "vec_stub"
        }
        fn notes(&self) -> Vec<String> {
            Vec::new()
        }
        fn branch_pools(&self, _q: &BranchQuery, _f: &Filters) -> Result<BranchPools> {
            Ok(BranchPools {
                fts: (1..=10)
                    .map(|chunk_id| BranchHit {
                        chunk_id,
                        dist: None,
                    })
                    .collect(),
                vector: Vec::new(),
                candidate_models: Default::default(),
                candidate_corpora: Default::default(),
                corpus_watermark: None,
            })
        }
        fn chunk_details(&self, ids: &[i64]) -> Result<Vec<ChunkDetail>> {
            Ok(ids
                .iter()
                .filter_map(|&id| {
                    Some(match id {
                        1 => lp_detail(1, "github-comments", Some("public")),
                        2 => lp_detail(2, "id", Some("internal")),
                        3 => lp_detail(3, "claude-code", Some("private")),
                        4 => lp_detail(4, "claude-code", Some("private")),
                        5 => lp_detail(5, "github-issues", Some("sensitive")),
                        6 => lp_detail(6, "claude-code", None),
                        7 => lp_detail(7, "github-issues", Some("internal")),
                        8 => lp_detail(8, "claude-code", Some("excluded_personal_life")),
                        9 => lp_detail(9, "id", Some("private")),
                        10 => lp_detail(10, "claude-code", Some("public")),
                        _ => return None,
                    })
                })
                .collect())
        }
        fn chunk_owners(
            &self,
            _ids: &[i64],
        ) -> Result<std::collections::HashMap<i64, Vec<String>>> {
            Ok([
                (2, vec![BOB.to_string()]),
                (3, vec![ALICE.to_string()]),
                (4, vec![BOB.to_string()]),
                (6, vec![ALICE.to_string()]),
                (8, vec![ALICE.to_string()]),
                (9, vec![BOB.to_string()]),
                (10, vec![ALICE.to_string()]),
            ]
            .into_iter()
            .collect())
        }
        fn neighbors(&self, _m: &str, _i: i64, _n: i64) -> Result<Vec<NeighborRow>> {
            Ok(Vec::new())
        }
        fn message(&self, _m: &str) -> Result<Option<MessageRow>> {
            Ok(None)
        }
    }

    struct LpEmbedder;
    impl QueryEmbedder for LpEmbedder {
        fn embed_query(&self, _t: &str, _trunc: usize) -> Result<Vec<f32>> {
            Ok(vec![0.1, 0.2])
        }
    }

    fn lp_filters() -> Filters {
        // The pool bound the Launchpad door runs under: the
        // widest SQL pre-filter, with the scope predicate as the
        // deciding rule at the boundary.
        Filters::new(vec![], vec![], vec![], vec![], "secret-bearing", None, None).expect("filters")
    }

    fn served_ids(out: &Json) -> Vec<i64> {
        let mut ids: Vec<i64> = out["results"]
            .as_array()
            .expect("results array")
            .iter()
            .filter_map(|e| e["chunk_id"].as_i64())
            .collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn launchpad_scope_serves_exactly_the_three_classes() {
        // Oracle: the #30921 spec — a query as Alice returns her
        // own chats/comments + public GitHub + graph-internal,
        // and NOT Bob's private content, secret-tier content, or
        // any fail-closed edge (design supplement section 5).
        let scope = LaunchpadScope::new(ALICE).expect("valid identity");
        let opts = SearchOptions {
            mode: SearchMode::Fts,
            k: 10,
            context: DisclosureContext::HostedPerUser,
            launchpad: Some(scope),
            ..SearchOptions::new("atlas")
        };
        let out = run_search(&LaunchpadStub, &LpEmbedder, &lp_filters(), &opts).unwrap();
        assert_eq!(served_ids(&out), vec![1, 2, 3, 10]);
        assert_eq!(out["launchpad"]["user"], ALICE);
        let notes = out["notes"].to_string();
        assert!(
            notes.contains("launchpad scope withheld 6 candidate(s)"),
            "withholding is on the record: {notes}"
        );
    }

    #[test]
    fn unscoped_search_keeps_the_context_rule_unchanged() {
        // Oracle: without a scope the boundary is the pre-#30921
        // context rule alone — the local owner's ceiling serves
        // everything but the excluded chunk, and no launchpad
        // block appears on the envelope.
        let opts = SearchOptions {
            mode: SearchMode::Fts,
            k: 10,
            context: DisclosureContext::LocalOwner,
            ..SearchOptions::new("atlas")
        };
        let out = run_search(&LaunchpadStub, &LpEmbedder, &lp_filters(), &opts).unwrap();
        assert_eq!(served_ids(&out), vec![1, 2, 3, 4, 5, 6, 7, 9, 10]);
        assert!(out.get("launchpad").is_none());
    }

    #[test]
    fn scoped_get_chunk_applies_the_same_predicate() {
        // Oracle: the by-id path under a scope serves an admitted
        // chunk and reads every withheld chunk — Bob's private,
        // secret-tier, untiered — exactly like a missing one.
        let scope = LaunchpadScope::new(ALICE).expect("valid identity");
        let own = run_get_chunk_scoped(&LaunchpadStub, 3, &scope, Sensitivity::Sensitive);
        assert!(own.is_ok(), "Alice's own private chunk serves: {own:?}");
        let public = run_get_chunk_scoped(&LaunchpadStub, 1, &scope, Sensitivity::Sensitive);
        assert!(public.is_ok(), "public GitHub serves: {public:?}");
        for id in [4, 5, 6, 9] {
            let miss = run_get_chunk_scoped(&LaunchpadStub, id, &scope, Sensitivity::Sensitive);
            assert!(miss.is_err(), "chunk {id} must be withheld under the scope");
        }
    }
}
