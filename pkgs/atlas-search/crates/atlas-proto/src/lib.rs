//! atlas-proto — the Atlas service job protocol (design section 2;
//! developing-today/code#5354).
//!
//! These are serde types only: no HTTP, no storage, and no search
//! policy lives here. The server and the CLI's via-service client
//! both depend on this crate so their wire definitions cannot drift.
//! Policy — especially sensitivity clamping — lives in the server;
//! this crate merely carries the requested ceiling and the server's
//! reported effective ceiling.

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The sensitivity ladder, least to most restricted. The ordering
/// is the security ordering used by the server-side clamp.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Sensitivity {
    #[serde(rename = "shareable")]
    Public,
    #[default]
    #[serde(rename = "personal")]
    Internal,
    #[serde(rename = "local-only")]
    Private,
    #[serde(rename = "secret-bearing")]
    Sensitive,
}

impl Sensitivity {
    pub fn from_name(name: &str) -> Option<Sensitivity> {
        match name {
            "shareable" => Some(Sensitivity::Public),
            "personal" => Some(Sensitivity::Internal),
            "local-only" => Some(Sensitivity::Private),
            "secret-bearing" => Some(Sensitivity::Sensitive),
            _ => None,
        }
    }

    /// Parse a requested ceiling (#13506): a legacy spelling or a
    /// canonical ladder name (`public < internal < private <
    /// sensitive`). Stored labels stay on [`Sensitivity::from_name`];
    /// reported `effective_ceiling` fields are read in either spelling
    /// and serialize with [`Sensitivity::canonical_name`].
    pub fn from_ceiling_name(name: &str) -> Option<Sensitivity> {
        Sensitivity::from_name(name).or(match name {
            "public" => Some(Sensitivity::Public),
            "internal" => Some(Sensitivity::Internal),
            "private" => Some(Sensitivity::Private),
            "sensitive" => Some(Sensitivity::Sensitive),
            _ => None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Sensitivity::Public => "shareable",
            Sensitivity::Internal => "personal",
            Sensitivity::Private => "local-only",
            Sensitivity::Sensitive => "secret-bearing",
        }
    }

    /// The canonical ladder name for this rung (#13506).
    pub fn canonical_name(self) -> &'static str {
        match self {
            Sensitivity::Public => "public",
            Sensitivity::Internal => "internal",
            Sensitivity::Private => "private",
            Sensitivity::Sensitive => "sensitive",
        }
    }

    /// `min(self, cap)` under the sensitivity ordering.
    pub fn clamped_to(self, cap: Sensitivity) -> Sensitivity {
        std::cmp::min(self, cap)
    }
}

/// Every spelling a requested ceiling may take on the wire: the
/// legacy names, then the canonical names (#13506).
const CEILING_NAMES: [&str; 8] = [
    "shareable",
    "personal",
    "local-only",
    "secret-bearing",
    "public",
    "internal",
    "private",
    "sensitive",
];

/// Deserialize a ceiling, accepting either spelling. Request
/// ceilings and the reported `effective_ceiling` fields use this, so
/// a reader is ready for a service that reports canonical names
/// (#13506 stage 4). Effective ceilings serialize canonically after
/// the atlas-search Worker accepts either spelling; every other
/// sensitivity field keeps the strict legacy serde names.
fn deserialize_ceiling<'de, D>(deserializer: D) -> Result<Sensitivity, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let name = String::deserialize(deserializer)?;
    Sensitivity::from_ceiling_name(&name)
        .ok_or_else(|| serde::de::Error::unknown_variant(&name, &CEILING_NAMES))
}

/// Serialize only `effective_ceiling` protocol fields using the
/// canonical rung spelling. Other sensitivity fields keep their
/// legacy serde representation until their own stage-4 slice.
fn serialize_canonical_ceiling<S>(
    sensitivity: &Sensitivity,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(sensitivity.canonical_name())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    Fts,
    Vector,
    #[default]
    Hybrid,
}

impl SearchMode {
    pub fn from_name(name: &str) -> Option<SearchMode> {
        match name {
            "fts" => Some(SearchMode::Fts),
            "vector" => Some(SearchMode::Vector),
            "hybrid" => Some(SearchMode::Hybrid),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SearchMode::Fts => "fts",
            SearchMode::Vector => "vector",
            SearchMode::Hybrid => "hybrid",
        }
    }

    /// The maximum number of branch executions this mode can use.
    /// A hybrid query whose FTS expression is empty may use only
    /// the vector branch; reserving two is deliberately conservative.
    pub fn branch_demand(self) -> usize {
        match self {
            SearchMode::Hybrid => 2,
            SearchMode::Fts | SearchMode::Vector => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VectorBackend {
    #[default]
    Scan,
    IndexFixed,
    IndexFill,
}

impl VectorBackend {
    pub fn from_name(name: &str) -> Option<VectorBackend> {
        match name {
            "scan" => Some(VectorBackend::Scan),
            "index-fixed" => Some(VectorBackend::IndexFixed),
            "index-fill" => Some(VectorBackend::IndexFill),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            VectorBackend::Scan => "scan",
            VectorBackend::IndexFixed => "index-fixed",
            VectorBackend::IndexFill => "index-fill",
        }
    }
}

/// Classification/date filters. The ceiling is deliberately a
/// sibling on [`SearchRequest`], not a member here: the protocol
/// makes the requested/effective ceiling distinction explicit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterSpec {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kind: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topic: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub client: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Generic dimensions (#6228 Phase 3): values for dimensions
    /// beyond the named fields, keyed by dimension name as declared
    /// in the effective manifest surface. The named fields above
    /// are aliases for the `kind`/`topic`/`project`/`client`
    /// dimensions for one release: reads through
    /// [`FilterSpec::dimension_values`] resolve the named field
    /// first, and writes through [`FilterSpec::set_dimension`] to a
    /// named dimension land in the named field, so existing
    /// named-field behaviour is unchanged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dimensions: BTreeMap<String, Vec<String>>,
}

/// The dimension names carried by [`FilterSpec`]'s named fields.
/// These stay the wire aliases for the same-named manifest
/// dimensions (#6228 Phase 3).
pub const NAMED_DIMENSIONS: [&str; 4] = ["kind", "topic", "project", "client"];

impl FilterSpec {
    /// Whether `name` is one of the named-field dimensions.
    pub fn is_named_dimension(name: &str) -> bool {
        NAMED_DIMENSIONS.contains(&name)
    }

    /// The values requested for dimension `name`: the named field
    /// for a named dimension, otherwise the generic dimension map.
    /// `None` means the request does not constrain that dimension.
    pub fn dimension_values(&self, name: &str) -> Option<&[String]> {
        match name {
            "kind" => (!self.kind.is_empty()).then_some(self.kind.as_slice()),
            "topic" => (!self.topic.is_empty()).then_some(self.topic.as_slice()),
            "project" => (!self.project.is_empty()).then_some(self.project.as_slice()),
            "client" => (!self.client.is_empty()).then_some(self.client.as_slice()),
            _ => self
                .dimensions
                .get(name)
                .filter(|values| !values.is_empty())
                .map(Vec::as_slice),
        }
    }

    /// Set the values for dimension `name`. A named dimension
    /// writes its named field (the alias), keeping the generic map
    /// free of duplicates of the named fields.
    pub fn set_dimension(&mut self, name: &str, values: Vec<String>) {
        match name {
            "kind" => self.kind = values,
            "topic" => self.topic = values,
            "project" => self.project = values,
            "client" => self.client = values,
            _ if values.is_empty() => {
                self.dimensions.remove(name);
            }
            _ => {
                self.dimensions.insert(name.to_string(), values);
            }
        }
    }
}

fn default_k() -> usize {
    SearchParametersV1::default_k()
}

fn default_pool() -> usize {
    SearchParametersV1::default_pool()
}

fn default_expand() -> usize {
    SearchParametersV1::default_expand()
}

fn query_defaults() -> &'static Json {
    static DEFAULTS: OnceLock<Json> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        serde_json::from_str(include_str!("../query-parameters-v1.json"))
            .expect("query-parameters-v1.json must be valid JSON")
    })
}

fn default_usize(name: &str) -> usize {
    query_defaults()[name]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .expect("query-parameters-v1.json is missing an unsigned default")
}

fn default_u32(name: &str) -> u32 {
    query_defaults()[name]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .expect("query-parameters-v1.json is missing a u32 default")
}

fn default_f64(name: &str) -> f64 {
    query_defaults()[name]
        .as_f64()
        .expect("query-parameters-v1.json is missing a numeric default")
}

fn default_bool(name: &str) -> bool {
    query_defaults()[name]
        .as_bool()
        .expect("query-parameters-v1.json is missing a boolean default")
}

fn default_query_hint() -> Option<QueryClassHint> {
    serde_json::from_value(query_defaults()["query_class_hint"].clone())
        .expect("query-parameters-v1.json has an invalid query_class_hint default")
}

fn default_variant() -> QueryVariant {
    serde_json::from_value(query_defaults()["variant"].clone())
        .expect("query-parameters-v1.json has an invalid variant default")
}

fn default_model() -> String {
    "Snowflake/snowflake-arctic-embed-m-v2.0".to_string()
}

fn default_embedder() -> String {
    "auto".to_string()
}

/// The design maximum for every candidate-depth knob (design
/// section 2): the per-branch `pool`, and the query-time
/// `shard_top_k` / `global_top_k` fan-out limits. Single-sourced
/// here (#5774) so the CLI, the server, and this contract's own
/// validation enforce the same cap — a guard rail against an
/// absurd depth melting the shards, defined once rather than as a
/// hardcoded literal at each enforcement site.
pub const MAX_POOL_ENTRIES: usize = 400;

/// Query-time controls shared by the CLI, raw JSON request and atlas-core.
/// The shape and provisional production defaults are versioned together in
/// `query-parameters-v1.json`. Controls for stages not implemented yet
/// remain representable but are rejected when set to non-default values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchParametersV1 {
    #[serde(default = "default_parameters_version")]
    pub parameters_version: u32,
    #[serde(default = "default_shard_top_k")]
    pub shard_top_k: usize,
    #[serde(default = "default_global_top_k")]
    pub global_top_k: usize,
    #[serde(default = "default_fts_weight")]
    pub fts_weight: f64,
    #[serde(default = "default_vector_weight")]
    pub vector_weight: f64,
    /// Per-signal score multipliers (#5774): scale a signal's
    /// fused score contribution independently of its RRF weight.
    /// The weight shapes the rank contribution (and a weight of 0
    /// removes the signal); the multiplier scales the resulting
    /// score, so benchmark sweeps can re-scale a signal without
    /// restating its weight. A multiplier of 0 zeroes the signal's
    /// score contribution while its ranks still record provenance.
    #[serde(default = "default_fts_multiplier")]
    pub fts_multiplier: f64,
    #[serde(default = "default_vector_multiplier")]
    pub vector_multiplier: f64,
    #[serde(default = "default_jaccard_depth")]
    pub jaccard_depth: usize,
    #[serde(default = "default_jaccard_threshold")]
    pub jaccard_threshold: f64,
    #[serde(default = "default_rrf_k")]
    pub rrf_k: usize,
    #[serde(default = "default_planner_enabled")]
    pub planner_enabled: bool,
    #[serde(default = "default_spell_enabled")]
    pub spell_enabled: bool,
    #[serde(default = "default_query_hint")]
    pub query_class_hint: Option<QueryClassHint>,
    #[serde(default = "default_variant")]
    pub variant: QueryVariant,
    #[serde(default = "default_raw")]
    pub raw: bool,
    /// #5668 slice 2 (issue #9942): bypass cache reads; results
    /// still land in the cache (refresh semantics).
    #[serde(default = "default_no_cache")]
    pub no_cache: bool,
    /// #9092 A2 (issue #18628): serve only a fresh cached entry.
    /// A stale entry is never served, even inside the staleness
    /// window (design #9092 s5.2/s5.3): the request runs and
    /// refreshes the entry. This is the one documented exception
    /// in `canonical_key_material` — the flag is NOT key
    /// material, because it changes whether the cache is used,
    /// never what a correct answer is. In the service, entries
    /// are snapshot-bound, so a realtime request after a snapshot
    /// change already runs rather than serves; the staleness
    /// window the flag guards is the Worker's (A3, A4).
    #[serde(default = "default_realtime")]
    pub realtime: bool,
    /// #5668 slice 2: block for the full fused result instead of
    /// returning a job handle + first page. The service protocol
    /// default is false; the CLI one-shot sets it (its mode
    /// implies --wait) unless --no-wait is passed.
    #[serde(default = "default_wait")]
    pub wait: bool,
    /// #5668 slice 2: hydrate the top N results to full content
    /// from the content store. 0 = details as today. --expand
    /// keeps its shipped neighbor-chunks meaning (the 2026-11-11
    /// contract on #5668); hydration is this field only.
    #[serde(default = "default_hydrate")]
    pub hydrate: usize,
    /// #5668 slice 2: ungrouped output rows (see RawMode). Named
    /// raw_mode, not raw: `raw` above is the shipped verbatim-query
    /// flag and is not repurposed, exactly as --expand was not.
    #[serde(default = "default_raw_mode")]
    pub raw_mode: RawMode,
}

fn default_parameters_version() -> u32 {
    default_u32("parameters_version")
}
fn default_shard_top_k() -> usize {
    default_usize("shard_top_k")
}
fn default_global_top_k() -> usize {
    default_usize("global_top_k")
}
fn default_fts_weight() -> f64 {
    default_f64("fts_weight")
}
fn default_vector_weight() -> f64 {
    default_f64("vector_weight")
}
fn default_fts_multiplier() -> f64 {
    default_f64("fts_multiplier")
}
fn default_vector_multiplier() -> f64 {
    default_f64("vector_multiplier")
}
fn default_jaccard_depth() -> usize {
    default_usize("jaccard_depth")
}
fn default_jaccard_threshold() -> f64 {
    default_f64("jaccard_threshold")
}
fn default_rrf_k() -> usize {
    default_usize("rrf_k")
}
fn default_planner_enabled() -> bool {
    default_bool("planner_enabled")
}
fn default_spell_enabled() -> bool {
    default_bool("spell_enabled")
}
fn default_raw() -> bool {
    default_bool("raw")
}
fn default_no_cache() -> bool {
    default_bool("no_cache")
}
fn default_realtime() -> bool {
    default_bool("realtime")
}
fn default_wait() -> bool {
    default_bool("wait")
}
fn default_hydrate() -> usize {
    default_usize("hydrate")
}
fn default_raw_mode() -> RawMode {
    serde_json::from_value(query_defaults()["raw_mode"].clone())
        .expect("query-parameters-v1.json has an invalid raw_mode default")
}

/// Ungrouped-output mode (#5668 slice 2, design 2026-11-04 s3.3).
/// `Off` is the shipped grouped/fused rendering. `Ungrouped`
/// returns flat fused rows with no session grouping. `Branches`
/// returns the pre-fusion branch rows exactly as the branches
/// produced them (the design's --raw=branches).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawMode {
    #[default]
    Off,
    Ungrouped,
    Branches,
}

impl RawMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RawMode::Off => "off",
            RawMode::Ungrouped => "ungrouped",
            RawMode::Branches => "branches",
        }
    }
}

/// The query classes a caller may hint at with `query_class_hint`
/// (#5774): forcing one of these is the "hint override" knob — it
/// names the class the classifier would otherwise call. The hint is
/// a closed enum, not a free-form string, so the CLI flag, the raw
/// JSON field and the cache-key material all share exactly these
/// four spellings; any other value is rejected at parse time on
/// every surface instead of reaching validation as an arbitrary
/// string. The stage that would consume the hint is not implemented
/// yet, so `validate` still rejects any set hint — now with the
/// guarantee that the value is one of these four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryClassHint {
    Code,
    Docs,
    Error,
    Concept,
}

impl QueryClassHint {
    pub fn as_str(&self) -> &'static str {
        match self {
            QueryClassHint::Code => "code",
            QueryClassHint::Docs => "docs",
            QueryClassHint::Error => "error",
            QueryClassHint::Concept => "concept",
        }
    }
}

impl std::fmt::Display for QueryClassHint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for QueryClassHint {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "code" => Ok(QueryClassHint::Code),
            "docs" => Ok(QueryClassHint::Docs),
            "error" => Ok(QueryClassHint::Error),
            "concept" => Ok(QueryClassHint::Concept),
            _ => Err(format!(
                "invalid query_class_hint {value:?} (expected one of: code, docs, error, concept)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryVariant {
    #[default]
    Raw,
    Rewritten,
    Both,
}

impl Default for SearchParametersV1 {
    fn default() -> Self {
        serde_json::from_str(include_str!("../query-parameters-v1.json"))
            .expect("query-parameters-v1.json must match SearchParametersV1")
    }
}

impl SearchParametersV1 {
    pub fn default_k() -> usize {
        default_usize("k")
    }

    pub fn default_pool() -> usize {
        default_usize("pool")
    }

    pub fn default_expand() -> usize {
        default_usize("expand")
    }

    /// Validate controls available on this implementation. Unsupported
    /// non-default controls fail explicitly rather than being ignored.
    pub fn validate(&self, expand: usize) -> Result<(), String> {
        if self.parameters_version != 1 {
            return Err(format!(
                "parameters_version {} is unsupported (expected 1)",
                self.parameters_version
            ));
        }
        for (name, value) in [
            ("shard_top_k", self.shard_top_k),
            ("global_top_k", self.global_top_k),
        ] {
            if !(1..=MAX_POOL_ENTRIES).contains(&value) {
                return Err(format!("{name} must be between 1 and {MAX_POOL_ENTRIES}"));
            }
        }
        if self.jaccard_depth > 4000 {
            return Err("jaccard_depth must be between 0 and 4000".to_string());
        }
        if self.rrf_k == 0 || self.rrf_k > 10_000 {
            return Err("rrf_k must be between 1 and 10000".to_string());
        }
        for (name, value) in [
            ("fts_weight", self.fts_weight),
            ("vector_weight", self.vector_weight),
            ("fts_multiplier", self.fts_multiplier),
            ("vector_multiplier", self.vector_multiplier),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{name} must be a finite non-negative number"));
            }
        }
        if self.fts_weight == 0.0 && self.vector_weight == 0.0 {
            return Err("at least one of fts_weight or vector_weight must be positive".to_string());
        }
        if self.fts_multiplier == 0.0 && self.vector_multiplier == 0.0 {
            return Err(
                "at least one of fts_multiplier or vector_multiplier must be positive".to_string(),
            );
        }
        if !self.jaccard_threshold.is_finite()
            || self.jaccard_threshold < 0.0
            || self.jaccard_threshold > 1.0
        {
            return Err("jaccard_threshold must be a finite number in [0, 1]".to_string());
        }
        if self.planner_enabled || self.spell_enabled {
            return Err("planner/spell stages are not implemented yet".to_string());
        }
        if self.query_class_hint.is_some() {
            return Err("query_class_hint is not implemented yet".to_string());
        }
        if self.variant != QueryVariant::Raw {
            return Err("rewritten/both query variants are not implemented yet".to_string());
        }
        if self.raw && expand != 0 {
            return Err("raw mode cannot be combined with non-zero expand".to_string());
        }
        if self.hydrate > 1000 {
            return Err("hydrate must be at most 1000".to_string());
        }
        Ok(())
    }
}

impl SearchParametersV1 {
    /// The canonical key material for every cache keyed by a
    /// search's outcome (#5668 s3.2/s3.3): all of the parameters
    /// plus the request-level result-shaping controls (expand,
    /// group_by_session, with_message) in a fixed order with
    /// explicit labels, so two searches that could render
    /// differently never share key material. This is THE
    /// constructor: the service dedupe key stores it verbatim and
    /// the result cache hashes it (see result_cache_key); a flag
    /// added here must be added to this string, and the flag
    /// sensitivity tests below fail until it is. The single
    /// documented exception is `realtime` (#18628, design #9092
    /// s5.3 as corrected 2026-12-02T23:12Z): it is deliberately
    /// absent from this string, so the cache key is identical
    /// with and without the flag — pinned by
    /// `realtime_is_excluded_from_the_cache_key` below. (`no_cache`
    /// stays in the key, per #5668.)
    pub fn canonical_key_material(
        &self,
        expand: usize,
        group_by_session: bool,
        with_message: bool,
    ) -> String {
        format!(
            "pv={}|shard_top_k={}|global_top_k={}|fts_weight={}|vector_weight={}|fts_multiplier={}|vector_multiplier={}|jaccard_depth={}|jaccard_threshold={}|rrf_k={}|planner={}|spell={}|hint={}|variant={:?}|raw={}|no_cache={}|wait={}|hydrate={}|raw_mode={}|expand={}|group={}|with_message={}",
            self.parameters_version,
            self.shard_top_k,
            self.global_top_k,
            self.fts_weight,
            self.vector_weight,
            self.fts_multiplier,
            self.vector_multiplier,
            self.jaccard_depth,
            self.jaccard_threshold,
            self.rrf_k,
            self.planner_enabled,
            self.spell_enabled,
            self.query_class_hint
                .map(|hint| hint.as_str())
                .unwrap_or(""),
            self.variant,
            self.raw,
            self.no_cache,
            self.wait,
            self.hydrate,
            self.raw_mode.as_str(),
            expand,
            group_by_session,
            with_message,
        )
    }

    /// The design's result-cache key (#5668 s3.2):
    /// sha256(query_text || snapshot_id || ceiling || flags),
    /// hex-encoded. `snapshot_id` names the corpus state (the
    /// publish-manifest hash; the result-cache slice supplies
    /// it); `ceiling` is the EFFECTIVE (clamped) ceiling name,
    /// so a lower-ceiling request can never be served from a
    /// higher-ceiling entry.
    pub fn result_cache_key(
        &self,
        query: &str,
        snapshot_id: &str,
        ceiling: &str,
        corpora: &[String],
        launchpad_user: Option<&str>,
        expand: usize,
        group_by_session: bool,
        with_message: bool,
    ) -> String {
        // The Launchpad scope is key material like the ceiling
        // and the corpus scope (#30921): one user's scoped page
        // must never be served to another user, or to an
        // unscoped caller. The segment is appended only when a
        // scope is present, so unscoped keys stay byte-identical
        // to their pre-Launchpad values.
        let mut material = format!(
            "atlas-result-cache/v1|query={query}|snapshot={snapshot_id}|ceiling={ceiling}|corpora={}|{}",
            normalize_corpora(corpora).join(","),
            self.canonical_key_material(expand, group_by_session, with_message)
        );
        if let Some(user) = launchpad_user {
            material.push_str(&format!("|launchpad={user}"));
        }
        let digest = Sha256::digest(material.as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// A search job submission. This is the complete one-shot CLI
/// search surface translated to the wire; the server maps it to
/// atlas-core's `SearchOptions` after clamping `ceiling`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub mode: SearchMode,
    #[serde(default)]
    pub filters: FilterSpec,
    /// The requested ceiling. The server clamps this to the
    /// authenticated client's cap and reports the result as the
    /// job's effective ceiling. Either the legacy or the canonical
    /// spelling is accepted (#13506).
    #[serde(default, deserialize_with = "deserialize_ceiling")]
    pub ceiling: Sensitivity,
    /// The corpus scope (#16880): the corpora (staging-unit ids)
    /// this search may draw from. Empty = unscoped, the
    /// pre-corpus behavior. A non-empty scope is enforced inside
    /// the branch queries (at shard selection, pre-ranking) and
    /// reported back as the page's `effective_corpora`; branch
    /// paths that cannot scope by corpus fail the job rather than
    /// serving unscoped results. Like the ceiling, the scope is
    /// part of the result-cache key material, so a result computed
    /// for a wider scope can never serve a narrower one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora: Vec<String>,
    /// Final result entries to compute (flat results, or sessions
    /// when `group_by_session` is set).
    #[serde(default = "default_k")]
    pub k: usize,
    /// Per-branch candidate pool depth. The server enforces the
    /// design maximum, [`MAX_POOL_ENTRIES`].
    #[serde(default = "default_pool")]
    pub pool: usize,
    #[serde(default)]
    pub group_by_session: bool,
    #[serde(default = "default_expand")]
    pub expand: usize,
    /// Flattened on the wire so each JSON parameter name matches its CLI
    /// spelling without the leading `--`.
    #[serde(flatten)]
    pub parameters: SearchParametersV1,
    #[serde(default)]
    pub with_message: bool,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_embedder")]
    pub embedder: String,
    #[serde(default)]
    pub trunc: usize,
    #[serde(default)]
    pub vector_backend: VectorBackend,
    /// One-shot endpoint only: maximum entries in its first page.
    /// Job submissions ignore this field; job clients choose a
    /// page size on each results request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_limit: Option<usize>,
    /// The disclosure context of the destination surface the
    /// results are bound for (#12404, #9096 design section 4):
    /// one of `fleet-internal`, `hosted-per-user`,
    /// `public-surface`, `local-owner`. The context ceiling
    /// intersects the (clamped) caller ceiling at the output
    /// boundary. Additive and optional: an absent or unknown
    /// value fails closed per the receiving surface's rule —
    /// atlas-core's default is `public-surface`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// The Launchpad per-user scope (#30921): the signed-in
    /// user's graph identity. When present, the search runs under
    /// the Launchpad classification policy — public GitHub +
    /// graph-internal + this user's own data, nothing else — and
    /// like the ceiling, the scope is part of the result-cache
    /// key material, so one user's scoped page can never be
    /// served to another. Only a client whose config grants the
    /// Launchpad surface may state a user; any other client
    /// stating one is refused, never silently unscoped. Additive
    /// and optional: absent = the pre-Launchpad behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launchpad_user: Option<String>,
}

impl Default for SearchRequest {
    fn default() -> Self {
        SearchRequest {
            query: String::new(),
            mode: SearchMode::default(),
            filters: FilterSpec::default(),
            ceiling: Sensitivity::default(),
            corpora: Vec::new(),
            k: default_k(),
            pool: default_pool(),
            group_by_session: false,
            expand: default_expand(),
            parameters: SearchParametersV1::default(),
            with_message: false,
            model: default_model(),
            embedder: default_embedder(),
            trunc: 0,
            vector_backend: VectorBackend::default(),
            page_limit: None,
            context: None,
            launchpad_user: None,
        }
    }
}

/// The canonical form of a corpus scope (#16880): sorted,
/// deduplicated. Scopes are sets — order and repetition in a
/// request carry no meaning — so every comparison, cache key, and
/// effective-scope report uses this form.
pub fn normalize_corpora(corpora: &[String]) -> Vec<String> {
    let mut out: Vec<String> = corpora.to_vec();
    out.sort();
    out.dedup();
    out
}

impl SearchRequest {
    pub fn new(query: impl Into<String>) -> SearchRequest {
        SearchRequest {
            query: query.into(),
            ..SearchRequest::default()
        }
    }
}

/// The 202 response from `POST /v1/search/jobs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobCreated {
    pub job_id: String,
    /// Per-job capability token. It authorizes only this job's
    /// status/results/chunk/delete endpoints; it is not a client
    /// credential and cannot submit work.
    pub job_token: String,
    pub status: JobStatus,
    #[serde(
        deserialize_with = "deserialize_ceiling",
        serialize_with = "serialize_canonical_ceiling"
    )]
    pub effective_ceiling: Sensitivity,
    /// The corpus scope the job runs under (#16880), in canonical
    /// (sorted, deduplicated) form; empty = unscoped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user the job runs scoped to (#30921);
    /// absent = unscoped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    /// Jobs ahead of / including this job in the bounded FIFO
    /// execution queue at response time (0 when it started
    /// immediately). Queueing is a protocol property: agent
    /// clients may poll while the CLI client blocks.
    #[serde(default)]
    pub queue_depth: usize,
    /// Zero-based position in the FIFO queue when queued; absent
    /// once the job is running or finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<usize>,
    pub submitted_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    #[default]
    Queued,
    Running,
    Done,
    Failed,
    Expired,
}

impl JobStatus {
    pub fn name(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Expired => "expired",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BranchState {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchStates {
    pub fts: BranchState,
    pub vector: BranchState,
}

/// `GET /v1/search/jobs/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatusResponse {
    pub job_id: String,
    pub status: JobStatus,
    pub branch_states: BranchStates,
    #[serde(
        deserialize_with = "deserialize_ceiling",
        serialize_with = "serialize_canonical_ceiling"
    )]
    pub effective_ceiling: Sensitivity,
    /// The corpus scope the job runs under (#16880), canonical
    /// form; empty = unscoped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user the job runs scoped to (#30921);
    /// absent = unscoped. A caller that requested a scope
    /// verifies this equals it before serving or caching, the
    /// same rule as `effective_corpora`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    /// The requested per-branch pool actually used by the job.
    pub pool: usize,
    #[serde(default)]
    pub queue_depth: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<usize>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_count: Option<usize>,
    pub submitted_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<u64>,
    pub expires_at_ms: u64,
}

/// One immutable page from a completed job, or the one-shot
/// endpoint's first page. `envelope` is the search envelope with
/// its `results` array replaced by this page's slice; all other
/// envelope fields are identical on every page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchPage {
    pub job_id: String,
    pub status: JobStatus,
    #[serde(
        deserialize_with = "deserialize_ceiling",
        serialize_with = "serialize_canonical_ceiling"
    )]
    pub effective_ceiling: Sensitivity,
    /// The corpus scope this page was computed under (#16880),
    /// canonical form; empty = unscoped. Callers that requested a
    /// scope verify this equals it before serving or caching the
    /// page — the same rule as `effective_ceiling`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user this page was computed scoped to
    /// (#30921); absent = unscoped. Callers that requested a
    /// scope verify this equals it before serving or caching the
    /// page — the same rule as `effective_corpora`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    pub envelope: Json,
    pub results: Vec<Json>,
    pub next_cursor: Option<String>,
    pub total_results: usize,
}

/// One row of the per-client recovery list
/// (`GET /v1/search/jobs`): metadata only — never result content
/// and never the job's capability token. A session that
/// disconnected after submitting uses this to find its
/// outstanding jobs again; reading results still requires the
/// per-job capability token (or the owning client's token).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSummary {
    pub job_id: String,
    pub status: JobStatus,
    /// Query summary: the submitted query text and shape.
    pub query: String,
    pub mode: SearchMode,
    pub pool: usize,
    #[serde(
        deserialize_with = "deserialize_ceiling",
        serialize_with = "serialize_canonical_ceiling"
    )]
    pub effective_ceiling: Sensitivity,
    pub submitted_at_ms: u64,
    pub expires_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<usize>,
}

/// `GET /v1/search/jobs` — the authenticated client's own
/// outstanding jobs, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobListResponse {
    pub jobs: Vec<JobSummary>,
}

/// The response from `DELETE /v1/search/jobs/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDeleted {
    pub job_id: String,
    pub status: String,
}

/// The uniform error body. HTTP status carries the broad class;
/// `code` is the stable machine-readable detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: ApiError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_depth: Option<usize>,
}

impl ErrorResponse {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> ErrorResponse {
        ErrorResponse {
            error: ApiError {
                code: code.into(),
                message: message.into(),
                retry_after_seconds: None,
                queue_depth: None,
            },
        }
    }

    pub fn rate_limited(
        message: impl Into<String>,
        retry_after_seconds: u64,
        queue_depth: usize,
    ) -> ErrorResponse {
        ErrorResponse {
            error: ApiError {
                code: "rate_limited".to_string(),
                message: message.into(),
                retry_after_seconds: Some(retry_after_seconds),
                queue_depth: Some(queue_depth),
            },
        }
    }
}

/// `GET /health` — no auth, no corpus data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub embedder_state: String,
    pub queue_depth: usize,
    pub active_branch_executions: usize,
    pub active_jobs: usize,
}

/// `POST /v1/embed` request (#6788): embed one query text in the
/// production query-vector space. `trunc` absent/0 = full width.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct EmbedRequest {
    pub query: String,
    #[serde(default)]
    pub trunc: Option<usize>,
}

/// `POST /v1/embed` response (#6788): the production-shaped query
/// vector (prompt applied, truncated, renormalized by atlas-core)
/// and the space it lives in, named so a caller can refuse a
/// vector from the wrong space before storing or using it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmbedResponse {
    pub model: String,
    pub dims: usize,
    pub vector: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embed_wire_roundtrip() {
        // #6788: a missing trunc is the full-width request; the
        // response names its model space and dimension so the
        // Worker can pin both before caching the vector.
        let req: EmbedRequest = serde_json::from_str(r#"{"query": "alpha"}"#).unwrap();
        assert_eq!(req.query, "alpha");
        assert_eq!(req.trunc, None);
        let resp = EmbedResponse {
            model: "m".to_string(),
            dims: 2,
            vector: vec![1.0, 0.0],
        };
        let wire = serde_json::to_value(&resp).unwrap();
        assert_eq!(wire["model"], serde_json::json!("m"));
        assert_eq!(wire["dims"], serde_json::json!(2));
        assert_eq!(wire["vector"], serde_json::json!([1.0, 0.0]));
    }

    #[test]
    fn sensitivity_clamp_uses_ladder() {
        assert_eq!(
            Sensitivity::Sensitive.clamped_to(Sensitivity::Internal),
            Sensitivity::Internal
        );
        assert_eq!(
            Sensitivity::Public.clamped_to(Sensitivity::Sensitive),
            Sensitivity::Public
        );
        for (sensitivity, legacy) in [
            (Sensitivity::Public, "shareable"),
            (Sensitivity::Internal, "personal"),
            (Sensitivity::Private, "local-only"),
            (Sensitivity::Sensitive, "secret-bearing"),
        ] {
            assert_eq!(
                serde_json::to_string(&sensitivity).unwrap(),
                format!("\"{legacy}\"")
            );
        }
    }

    #[test]
    fn a_request_ceiling_takes_either_spelling() {
        for (legacy, canonical) in [
            ("shareable", "public"),
            ("personal", "internal"),
            ("local-only", "private"),
            ("secret-bearing", "sensitive"),
        ] {
            let old: SearchRequest =
                serde_json::from_value(serde_json::json!({"query": "q", "ceiling": legacy}))
                    .unwrap();
            let new: SearchRequest =
                serde_json::from_value(serde_json::json!({"query": "q", "ceiling": canonical}))
                    .unwrap();
            assert_eq!(old.ceiling, new.ceiling);
            assert_eq!(new.ceiling.name(), legacy);
            assert_eq!(new.ceiling.canonical_name(), canonical);
            // The request still serializes the legacy spelling.
            assert_eq!(serde_json::to_value(&new).unwrap()["ceiling"], legacy);
        }
        let bad = serde_json::from_value::<SearchRequest>(
            serde_json::json!({"query": "q", "ceiling": "secret"}),
        );
        assert!(bad.is_err());
        // Other sensitivity fields stay strict.
        assert!(serde_json::from_str::<Sensitivity>("\"internal\"").is_err());
    }

    #[test]
    fn effective_ceiling_reads_both_spellings_and_reports_canonical() {
        // #13506 stage 4 oracle: the design record's rung map is the
        // golden corpus for every effective_ceiling response field.
        // Readers keep accepting both forms while emission is canonical.
        for (rung, legacy, canonical) in [
            (Sensitivity::Public, "shareable", "public"),
            (Sensitivity::Internal, "personal", "internal"),
            (Sensitivity::Private, "local-only", "private"),
            (Sensitivity::Sensitive, "secret-bearing", "sensitive"),
        ] {
            let created = JobCreated {
                job_id: "j".into(),
                job_token: "t".into(),
                status: JobStatus::Done,
                effective_ceiling: rung,
                effective_corpora: Vec::new(),
                effective_launchpad_user: None,
                queue_depth: 0,
                queue_position: None,
                submitted_at_ms: 0,
                expires_at_ms: 1,
            };
            let status = JobStatusResponse {
                job_id: "j".into(),
                status: JobStatus::Done,
                branch_states: BranchStates::default(),
                effective_ceiling: rung,
                effective_corpora: Vec::new(),
                effective_launchpad_user: None,
                pool: 1,
                queue_depth: 0,
                queue_position: None,
                notes: Vec::new(),
                error: None,
                result_count: None,
                submitted_at_ms: 0,
                started_at_ms: None,
                completed_at_ms: None,
                expires_at_ms: 1,
            };
            let page = SearchPage {
                job_id: "j".into(),
                status: JobStatus::Done,
                effective_ceiling: rung,
                effective_corpora: Vec::new(),
                effective_launchpad_user: None,
                envelope: serde_json::json!({}),
                results: Vec::new(),
                next_cursor: None,
                total_results: 0,
            };
            let summary = JobSummary {
                job_id: "j".into(),
                status: JobStatus::Done,
                query: "q".into(),
                mode: SearchMode::Hybrid,
                pool: 100,
                effective_ceiling: rung,
                submitted_at_ms: 0,
                expires_at_ms: 1,
                queue_position: None,
            };
            for wire in [
                serde_json::to_value(&created).unwrap(),
                serde_json::to_value(&status).unwrap(),
                serde_json::to_value(&page).unwrap(),
                serde_json::to_value(&summary).unwrap(),
            ] {
                assert_eq!(wire["effective_ceiling"], canonical);
            }
            let wire = serde_json::to_value(&summary).unwrap();
            for spelling in [legacy, canonical] {
                let mut w = wire.clone();
                w["effective_ceiling"] = serde_json::json!(spelling);
                assert_eq!(
                    serde_json::from_value::<JobSummary>(w.clone()).unwrap(),
                    summary
                );
                let page: SearchPage = serde_json::from_value(serde_json::json!({
                    "job_id": "j", "status": "done", "effective_ceiling": spelling,
                    "envelope": {}, "results": [], "next_cursor": null, "total_results": 0
                }))
                .unwrap();
                assert_eq!(page.effective_ceiling, rung);
            }
        }
        let bad = serde_json::from_value::<JobSummary>(serde_json::json!({
            "job_id": "j", "status": "done", "query": "q", "mode": "hybrid", "pool": 1,
            "effective_ceiling": "secret", "submitted_at_ms": 0, "expires_at_ms": 1
        }));
        assert!(bad.is_err());
    }

    #[test]
    fn search_request_defaults_are_production_defaults() {
        let req: SearchRequest = serde_json::from_str("{\"query\":\"atlas\"}").unwrap();
        assert_eq!(req.mode, SearchMode::Hybrid);
        assert_eq!(req.ceiling, Sensitivity::Internal);
        assert_eq!(req.k, 10);
        assert_eq!(req.pool, 100);
        assert_eq!(req.vector_backend, VectorBackend::Scan);
        assert_eq!(req.parameters, SearchParametersV1::default());
    }

    #[test]
    fn query_parameters_are_flattened_and_keep_cli_json_names() {
        let raw = r#"{
            "query":"atlas",
            "parameters_version":1,
            "shard_top_k":32,
            "global_top_k":8,
            "fts_weight":1.5,
            "vector_weight":0.75,
            "fts_multiplier":2.0,
            "vector_multiplier":0.5,
            "jaccard_depth":0,
            "jaccard_threshold":0.0,
            "rrf_k":20,
            "planner_enabled":false,
            "spell_enabled":false,
            "query_class_hint":null,
            "variant":"raw",
            "raw":true
        }"#;
        let req: SearchRequest = serde_json::from_str(raw).unwrap();
        assert_eq!(req.parameters.shard_top_k, 32);
        assert_eq!(req.parameters.global_top_k, 8);
        assert_eq!(req.parameters.rrf_k, 20);
        assert_eq!(req.parameters.fts_multiplier, 2.0);
        assert_eq!(req.parameters.vector_multiplier, 0.5);
        assert!(req.parameters.raw);
        let wire = serde_json::to_value(req).unwrap();
        assert_eq!(wire["shard_top_k"], 32);
        assert_eq!(wire["global_top_k"], 8);
        assert_eq!(wire["rrf_k"], 20);
        assert_eq!(wire["fts_multiplier"], 2.0);
        assert_eq!(wire["vector_multiplier"], 0.5);
        assert_eq!(wire["raw"], true);
        assert!(wire.get("parameters").is_none());
    }

    /// Oracle: #5774's knob inventory — the query-class hint is a
    /// closed enum (code / docs / error / concept) with identical
    /// spellings on the JSON wire, the CLI flag and the cache-key
    /// material; any other value fails at parse time, and a set
    /// hint still fails validation until the stage lands.
    #[test]
    fn query_class_hint_is_a_closed_enum() {
        use std::str::FromStr;

        for (wire, hint) in [
            ("code", QueryClassHint::Code),
            ("docs", QueryClassHint::Docs),
            ("error", QueryClassHint::Error),
            ("concept", QueryClassHint::Concept),
        ] {
            assert_eq!(QueryClassHint::from_str(wire).unwrap(), hint);
            assert_eq!(hint.as_str(), wire);
            let req: SearchRequest =
                serde_json::from_str(&format!(r#"{{"query":"x","query_class_hint":"{wire}"}}"#))
                    .unwrap();
            assert_eq!(req.parameters.query_class_hint, Some(hint));
            let wire_value = serde_json::to_value(&req).unwrap();
            assert_eq!(wire_value["query_class_hint"], wire);
            // A set hint is key material under its enum spelling.
            assert!(
                req.parameters
                    .canonical_key_material(0, false, false)
                    .contains(&format!("hint={wire}"))
            );
            // The consuming stage is not implemented yet.
            assert_eq!(
                req.parameters.validate(0).unwrap_err(),
                "query_class_hint is not implemented yet"
            );
        }
        // Free-form values no longer parse on either surface.
        assert!(QueryClassHint::from_str("banana").is_err());
        assert!(
            serde_json::from_str::<SearchRequest>(r#"{"query":"x","query_class_hint":"banana"}"#)
                .is_err()
        );
        // The shipped default stays unset.
        assert_eq!(SearchParametersV1::default().query_class_hint, None);
    }

    /// Oracle: design section 2's candidate-depth maximum — the
    /// single-sourced cap is 400, and the top-k validation message
    /// names it exactly as the CLI and server messages do.
    #[test]
    fn pool_cap_is_the_design_maximum_and_names_it() {
        assert_eq!(MAX_POOL_ENTRIES, 400);
        let mut p = SearchParametersV1::default();
        p.shard_top_k = MAX_POOL_ENTRIES + 1;
        assert_eq!(
            p.validate(0).unwrap_err(),
            "shard_top_k must be between 1 and 400"
        );
        let mut p = SearchParametersV1::default();
        p.global_top_k = MAX_POOL_ENTRIES;
        assert!(p.validate(0).is_ok());
    }

    #[test]
    fn unsupported_or_invalid_query_parameters_are_rejected() {
        let defaults = SearchParametersV1::default();
        assert!(defaults.validate(0).is_ok());
        // Jaccard controls are implemented (#5733): depth is a plain
        // count, and the threshold is range-checked instead.
        let mut p = defaults.clone();
        p.jaccard_depth = 10;
        assert!(p.validate(0).is_ok());
        // The JSON path carries the same guard-rail as the CLI (#5774).
        p.jaccard_depth = 4000;
        assert!(p.validate(0).is_ok());
        p.jaccard_depth = 4001;
        assert!(p.validate(0).unwrap_err().contains("jaccard_depth"));
        let mut p = defaults.clone();
        p.jaccard_threshold = 1.5;
        assert!(p.validate(0).unwrap_err().contains("jaccard_threshold"));
        let mut p = defaults.clone();
        p.planner_enabled = true;
        assert!(p.validate(0).unwrap_err().contains("not implemented"));
        let mut p = defaults.clone();
        p.rrf_k = 0;
        assert!(p.validate(0).unwrap_err().contains("rrf_k"));
        let mut p = defaults.clone();
        p.fts_weight = f64::NAN;
        assert!(p.validate(0).unwrap_err().contains("finite"));
        // Multipliers (#5774): finite non-negative, and not both
        // zero (every fused score would be 0). One zero is the
        // explicit per-query way to silence a signal's score.
        let mut p = defaults.clone();
        p.fts_multiplier = 0.0;
        assert!(p.validate(0).is_ok());
        let mut p = defaults.clone();
        p.vector_multiplier = f64::NAN;
        assert!(p.validate(0).unwrap_err().contains("finite"));
        let mut p = defaults.clone();
        p.fts_multiplier = 0.0;
        p.vector_multiplier = 0.0;
        assert!(
            p.validate(0)
                .unwrap_err()
                .contains("fts_multiplier or vector_multiplier")
        );
        let mut p = defaults;
        p.raw = true;
        assert!(p.validate(1).unwrap_err().contains("raw mode"));
    }

    #[test]
    fn protocol_enums_round_trip() {
        assert_eq!(
            VectorBackend::from_name("index-fill"),
            Some(VectorBackend::IndexFill)
        );
        assert_eq!(SearchMode::from_name("vector"), Some(SearchMode::Vector));
        assert_eq!(
            serde_json::to_string(&JobStatus::Queued).unwrap(),
            "\"queued\""
        );
    }

    #[test]
    fn flag_defaults_come_from_the_versioned_json() {
        let p = SearchParametersV1::default();
        assert!(!p.no_cache);
        assert!(!p.realtime);
        assert!(!p.wait);
        assert_eq!(p.hydrate, 0);
        assert_eq!(p.raw_mode, RawMode::Off);
        // A request JSON that predates slice 2 (no flag fields)
        // still parses, with the same defaults.
        let old: SearchParametersV1 =
            serde_json::from_str("{\"raw\": false}").expect("old shape parses");
        assert_eq!(old, p);
    }

    #[test]
    fn corpus_scope_changes_the_result_cache_key() {
        // Oracle (#16880): the corpus scope is key material — a
        // result computed for a wider scope can never serve a
        // narrower one — and the scope is a set: order and
        // repetition do not change the key.
        let p = SearchParametersV1::default();
        let key =
            |corpora: &[String]| p.result_cache_key("q", "s", "personal", corpora, None, 0, false, false);
        let a = vec!["agent-memory".to_string()];
        let ab = vec!["agent-memory".to_string(), "fleet-memory".to_string()];
        let ba = vec!["fleet-memory".to_string(), "agent-memory".to_string()];
        assert_ne!(key(&[]), key(&a));
        assert_ne!(key(&a), key(&ab));
        assert_eq!(key(&ab), key(&ba), "scope is a set: order is not material");
        assert_eq!(
            key(&ab),
            key(&[
                "agent-memory".into(),
                "agent-memory".into(),
                "fleet-memory".into()
            ]),
            "scope is a set: repetition is not material"
        );
        assert_eq!(
            normalize_corpora(&ba),
            vec!["agent-memory".to_string(), "fleet-memory".to_string()]
        );
    }

    #[test]
    fn launchpad_scope_changes_the_result_cache_key() {
        // Oracle (#30921): the Launchpad user is key material —
        // a page computed for one user's scope can never serve
        // another user or an unscoped caller — and an absent
        // scope leaves the key byte-identical to the
        // pre-Launchpad form.
        let p = SearchParametersV1::default();
        let unscoped = p.result_cache_key("q", "s", "personal", &[], None, 0, false, false);
        let alice = p.result_cache_key(
            "q",
            "s",
            "personal",
            &[],
            Some("a11ce"),
            0,
            false,
            false,
        );
        let bob = p.result_cache_key("q", "s", "personal", &[], Some("b0b"), 0, false, false);
        assert_ne!(unscoped, alice);
        assert_ne!(alice, bob);
        assert_eq!(
            alice,
            p.result_cache_key("q", "s", "personal", &[], Some("a11ce"), 0, false, false),
            "same user, same key: deterministic"
        );
    }

    #[test]
    fn every_flag_changes_the_result_cache_key() {
        let base = SearchParametersV1::default();
        let key = |p: &SearchParametersV1, expand: usize, group: bool, wm: bool| {
            p.result_cache_key("query", "snap1", "personal", &[], None, expand, group, wm)
        };
        let base_key = key(&base, 0, false, false);
        // Deterministic: same inputs, same key.
        assert_eq!(base_key, key(&base, 0, false, false));
        assert_eq!(base_key.len(), 64);
        // Query / snapshot / ceiling sensitivity.
        assert_ne!(
            base_key,
            base.result_cache_key("other", "snap1", "personal", &[], None, 0, false, false)
        );
        assert_ne!(
            base_key,
            base.result_cache_key("query", "snap2", "personal", &[], None, 0, false, false)
        );
        assert_ne!(
            base_key,
            base.result_cache_key("query", "snap1", "local-only", &[], None, 0, false, false)
        );
        // Each slice-2 flag, flipped one at a time.
        let mut p = base.clone();
        p.no_cache = true;
        assert_ne!(
            base_key,
            key(&p, 0, false, false),
            "no_cache must be in the key"
        );
        let mut p = base.clone();
        p.wait = true;
        assert_ne!(
            base_key,
            key(&p, 0, false, false),
            "wait must be in the key"
        );
        let mut p = base.clone();
        p.hydrate = 3;
        assert_ne!(
            base_key,
            key(&p, 0, false, false),
            "hydrate must be in the key"
        );
        let mut p = base.clone();
        p.raw_mode = RawMode::Ungrouped;
        assert_ne!(
            base_key,
            key(&p, 0, false, false),
            "raw_mode must be in the key"
        );
        let mut p = base.clone();
        p.raw_mode = RawMode::Branches;
        assert_ne!(
            base_key,
            key(&p, 0, false, false),
            "raw_mode=branches must be in the key"
        );
        // Request-level shaping controls.
        assert_ne!(
            base_key,
            key(&base, 2, false, false),
            "expand must be in the key"
        );
        assert_ne!(
            base_key,
            key(&base, 0, true, false),
            "group_by_session must be in the key"
        );
        assert_ne!(
            base_key,
            key(&base, 0, false, true),
            "with_message must be in the key"
        );
    }

    #[test]
    fn realtime_is_excluded_from_the_cache_key() {
        // Oracle: #18628 acceptance — the cache key is identical
        // with and without the flag (design #9092 s5.3, the one
        // documented exception in canonical_key_material), while
        // the flag itself round-trips on the wire and an old
        // request without the field parses unchanged (covered by
        // flag_defaults_come_from_the_versioned_json: the pre-A2
        // shape {"raw": false} still equals the defaults).
        let base = SearchParametersV1::default();
        let mut p = base.clone();
        p.realtime = true;
        assert_eq!(
            base.canonical_key_material(0, false, false),
            p.canonical_key_material(0, false, false),
            "realtime must not be canonical key material"
        );
        assert_eq!(
            base.result_cache_key("query", "snap1", "personal", &[], None, 0, false, false),
            p.result_cache_key("query", "snap1", "personal", &[], None, 0, false, false),
            "realtime must not change the result cache key"
        );
        let req: SearchRequest =
            serde_json::from_str("{\"query\":\"atlas\",\"realtime\":true}").unwrap();
        assert!(req.parameters.realtime);
        let wire = serde_json::to_value(&req).unwrap();
        assert_eq!(wire["realtime"], true);
        let req: SearchRequest = serde_json::from_str("{\"query\":\"atlas\"}").unwrap();
        assert!(!req.parameters.realtime, "absent field defaults to false");
    }

    proptest::proptest! {
        /// Property: the key is a function of exactly the inputs
        /// it claims -- two parameter sets that differ in any
        /// single rendered field produce different keys, and
        /// identical inputs always produce the same key.
        #[test]
        fn result_cache_key_is_flag_sensitive(
            no_cache in proptest::prelude::any::<bool>(),
            wait in proptest::prelude::any::<bool>(),
            hydrate in 0usize..5,
            raw_mode_idx in 0usize..3,
            expand in 0usize..4,
            group in proptest::prelude::any::<bool>(),
        ) {
            let modes = [RawMode::Off, RawMode::Ungrouped, RawMode::Branches];
            let mut p = SearchParametersV1::default();
            p.no_cache = no_cache;
            p.wait = wait;
            p.hydrate = hydrate;
            p.raw_mode = modes[raw_mode_idx];
            let k1 = p.result_cache_key("q", "s", "personal", &[], None, expand, group, false);
            let k2 = p.result_cache_key("q", "s", "personal", &[], None, expand, group, false);
            proptest::prop_assert_eq!(&k1, &k2);
            // Flip exactly one component: the key must move.
            let mut q = p.clone();
            q.no_cache = !q.no_cache;
            proptest::prop_assert_ne!(&k1, &q.result_cache_key("q", "s", "personal", &[], None, expand, group, false));
            let mut q = p.clone();
            q.hydrate += 1;
            proptest::prop_assert_ne!(&k1, &q.result_cache_key("q", "s", "personal", &[], None, expand, group, false));
            let mut q = p.clone();
            q.raw_mode = modes[(raw_mode_idx + 1) % 3];
            proptest::prop_assert_ne!(&k1, &q.result_cache_key("q", "s", "personal", &[], None, expand, group, false));
        }
    }

    #[test]
    fn filter_spec_dimensions_roundtrip_and_alias() {
        // #6228 Phase 3, oracle: the wire contract. A generic
        // dimension round-trips through JSON; a named dimension
        // written via set_dimension lands in (and reads back from)
        // its named field, never the generic map, so named-field
        // behaviour is unchanged.
        let mut filters = FilterSpec::default();
        filters.set_dimension("source-app", vec!["mail".to_string()]);
        filters.set_dimension("kind", vec!["message".to_string()]);
        assert_eq!(
            filters.dimension_values("source-app"),
            Some(&["mail".to_string()][..])
        );
        assert_eq!(
            filters.dimension_values("kind"),
            Some(&["message".to_string()][..])
        );
        assert!(filters.dimensions.get("kind").is_none());
        assert_eq!(filters.dimension_values("absent"), None);
        let wire = serde_json::to_value(&filters).unwrap();
        assert_eq!(
            wire["dimensions"]["source-app"],
            serde_json::json!(["mail"])
        );
        assert_eq!(wire["kind"], serde_json::json!(["message"]));
        let back: FilterSpec = serde_json::from_value(wire).unwrap();
        assert_eq!(back, filters);
        // Pre-Phase-3 payloads (no `dimensions` key) still parse,
        // with an empty map.
        let legacy: FilterSpec = serde_json::from_str(r#"{"kind":["message"]}"#).unwrap();
        assert!(legacy.dimensions.is_empty());
        assert_eq!(
            legacy.dimension_values("kind"),
            Some(&["message".to_string()][..])
        );
        assert_eq!(FilterSpec::default().dimension_values("kind"), None);
        filters.set_dimension("source-app", Vec::new());
        assert_eq!(filters.dimension_values("source-app"), None);
        assert!(!filters.dimensions.contains_key("source-app"));
    }
}
