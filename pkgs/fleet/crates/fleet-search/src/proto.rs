//! The Atlas service wire contract, mirrored (fleet step 5, #5433).
//!
//! The contract of record is `atlas-proto`
//! (pkgs/atlas-search/crates/atlas-proto): the job protocol the
//! deployed atlas-search service speaks and its own CLI client is
//! built against. Wire-shape changes are mirrored here in the same
//! change. The fleet workspace's nix
//! source is this directory alone (pkgs/fleet/default.nix:
//! `src = ./.`), so the fleet bin cannot path-depend on the atlas
//! workspace; the types the client needs are mirrored here, field
//! for field, exactly as fleet-dispatch mirrors pm-dispatch's API
//! shapes. Policy — especially sensitivity clamping — lives in the
//! server; this module merely carries the requested ceiling, and
//! the server reports the effective one.

// The mirror keeps atlas-proto's accessor surface complete (the
// contract is the point), even where this client does not call
// every accessor yet.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;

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
    /// Parse a CLI ceiling spelling. Canonical names are the public
    /// interface; retired spellings remain aliases for compatibility.
    /// Stored labels and wire serialization continue to use `from_name`
    /// and `name` below.
    pub fn from_cli_name(name: &str) -> Option<Sensitivity> {
        match name {
            "public" | "shareable" => Some(Sensitivity::Public),
            "internal" | "personal" => Some(Sensitivity::Internal),
            "private" | "local-only" => Some(Sensitivity::Private),
            "sensitive" | "secret-bearing" => Some(Sensitivity::Sensitive),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Sensitivity> {
        match name {
            "shareable" => Some(Sensitivity::Public),
            "personal" => Some(Sensitivity::Internal),
            "local-only" => Some(Sensitivity::Private),
            "secret-bearing" => Some(Sensitivity::Sensitive),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Sensitivity::Public => "shareable",
            Sensitivity::Internal => "personal",
            Sensitivity::Private => "local-only",
            Sensitivity::Sensitive => "secret-bearing",
        }
    }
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

/// Classification/date filters. The ceiling is a sibling on
/// [`SearchRequest`], not a member here: the protocol makes the
/// requested/effective ceiling distinction explicit.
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dimensions: BTreeMap<String, Vec<String>>,
}

pub const NAMED_DIMENSIONS: [&str; 4] = ["kind", "topic", "project", "client"];

impl FilterSpec {
    pub fn is_named_dimension(name: &str) -> bool {
        NAMED_DIMENSIONS.contains(&name)
    }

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
    10
}

fn default_pool() -> usize {
    100
}

fn default_wait() -> bool {
    // This reduced port is the one-shot CLI surface: its
    // historical behavior is to block for the full result, so
    // its wire default for `wait` is true. The protocol default
    // (false, atlas-proto) governs raw service consumers; the
    // CLI's --no-wait is the explicit opt-out (#9942).
    true
}

/// Ungrouped-output mode (#9942; mirrors atlas-proto's RawMode).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawMode {
    #[default]
    Off,
    Ungrouped,
    Branches,
}

fn default_model() -> String {
    "Snowflake/snowflake-arctic-embed-m-v2.0".to_string()
}

fn default_embedder() -> String {
    "auto".to_string()
}

fn default_shard_top_k() -> usize {
    100
}
fn default_global_top_k() -> usize {
    100
}
fn default_rrf_k() -> usize {
    10
}

/// A search job submission — the complete one-shot CLI search
/// surface translated to the wire (atlas-proto's `SearchRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub mode: SearchMode,
    #[serde(default)]
    pub filters: FilterSpec,
    /// The requested ceiling. The server clamps this to the
    /// authenticated client's cap and reports the result as the
    /// job's effective ceiling.
    #[serde(default)]
    pub ceiling: Sensitivity,
    /// The corpus scope (#16880), mirroring atlas-proto: empty =
    /// unscoped; a non-empty scope is enforced inside the branch
    /// queries and reported back as `effective_corpora`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora: Vec<String>,
    #[serde(default = "default_k")]
    pub k: usize,
    /// Per-branch candidate pool depth. The server enforces the
    /// design maximum of 400 (the CLI validates before submitting).
    #[serde(default = "default_pool")]
    pub pool: usize,
    /// #5774: supported retrieval controls, flattened with atlas-proto's names.
    /// Defaults mirror query-parameters-v1.json; CLI parity tests pin the mirror.
    #[serde(default = "default_shard_top_k")]
    pub shard_top_k: usize,
    #[serde(default = "default_global_top_k")]
    pub global_top_k: usize,
    #[serde(default = "default_rrf_k")]
    pub rrf_k: usize,
    #[serde(default)]
    pub group_by_session: bool,
    #[serde(default)]
    pub expand: usize,
    #[serde(default)]
    pub with_message: bool,
    /// Slice-2 flags (#9942), flattened exactly as the protocol
    /// carries them (atlas-proto SearchParametersV1 fields the
    /// server flattens into the request).
    #[serde(default)]
    pub no_cache: bool,
    /// Serve only a fresh cache entry (#18628, design #9092 s5.3):
    /// a stale entry is never served, even inside the staleness
    /// window. Flattened like `no_cache`; omitted from the wire when
    /// unset, so older services see the request unchanged (#18936).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub realtime: bool,
    #[serde(default = "default_wait")]
    pub wait: bool,
    #[serde(default)]
    pub hydrate: usize,
    #[serde(default)]
    pub raw_mode: RawMode,
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_embedder")]
    pub embedder: String,
    #[serde(default)]
    pub trunc: usize,
    #[serde(default)]
    pub vector_backend: VectorBackend,
    /// One-shot endpoint only; job submissions leave this unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_limit: Option<usize>,
    /// The disclosure context of the destination surface (#12404),
    /// mirroring atlas-proto's request field: `fleet-internal`,
    /// `hosted-per-user`, `public-surface` or `local-owner`. Absent
    /// = the service's default (`fleet-internal`) (#18936).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// The Launchpad per-user scope (#30921), mirroring
    /// atlas-proto's request field: the signed-in user's graph
    /// identity. Only a client whose service config grants the
    /// Launchpad surface may state one; any other client stating
    /// one is refused, never silently unscoped.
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
            shard_top_k: default_shard_top_k(),
            global_top_k: default_global_top_k(),
            rrf_k: default_rrf_k(),
            group_by_session: false,
            expand: 0,
            with_message: false,
            no_cache: false,
            realtime: false,
            wait: true,
            hydrate: 0,
            raw_mode: RawMode::Off,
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
    /// status/results endpoints; it is not a client credential and
    /// cannot submit work. Never printed or logged.
    pub job_token: String,
    pub status: JobStatus,
    pub effective_ceiling: Sensitivity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user the job runs scoped to (#30921);
    /// absent = unscoped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    #[serde(default)]
    pub queue_depth: usize,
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

/// `GET /v1/search/jobs/{id}`. Required fields mirror atlas-proto
/// exactly (the server always sends them); fields the client does
/// not consume are carried as opaque JSON or defaulted, per
/// atlas-proto's own serde attributes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatusResponse {
    pub job_id: String,
    pub status: JobStatus,
    /// Per-branch execution states; the client does not branch on
    /// them, but the field is required on the wire.
    pub branch_states: Json,
    pub effective_ceiling: Sensitivity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user the job runs scoped to (#30921);
    /// absent = unscoped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    #[serde(default)]
    pub pool: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub submitted_at_ms: u64,
    pub expires_at_ms: u64,
}

/// One immutable page from a completed job. `envelope` is the
/// search envelope with its `results` array replaced by this
/// page's slice; all other envelope fields are identical on every
/// page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchPage {
    pub job_id: String,
    pub status: JobStatus,
    pub effective_ceiling: Sensitivity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effective_corpora: Vec<String>,
    /// The Launchpad user this page was computed scoped to
    /// (#30921); absent = unscoped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_launchpad_user: Option<String>,
    pub envelope: Json,
    pub results: Vec<Json>,
    pub next_cursor: Option<String>,
    pub total_results: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitivity_names_match_atlas_proto() {
        for (name, want) in [
            ("shareable", Sensitivity::Public),
            ("personal", Sensitivity::Internal),
            ("local-only", Sensitivity::Private),
            ("secret-bearing", Sensitivity::Sensitive),
        ] {
            assert_eq!(Sensitivity::from_name(name), Some(want));
            assert_eq!(want.name(), name);
            assert_eq!(serde_json::to_string(&want).unwrap(), format!("\"{name}\""));
        }
        assert_eq!(Sensitivity::from_name("bogus"), None);
    }

    #[test]
    fn search_request_defaults_are_production_defaults() {
        // The oracle is atlas-proto's own defaults test: a bare
        // {"query": ...} body must mean hybrid / personal / k=10 /
        // pool=100 / scan on the wire.
        let req: SearchRequest = serde_json::from_str("{\"query\":\"atlas\"}").unwrap();
        assert_eq!(req.mode, SearchMode::Hybrid);
        assert_eq!(req.ceiling, Sensitivity::Internal);
        assert_eq!(req.k, 10);
        assert_eq!(req.pool, 100);
        assert_eq!(req.vector_backend, VectorBackend::Scan);
    }

    #[test]
    fn realtime_and_context_are_omitted_until_set() {
        // #18936: unset flags stay off the wire, so older services
        // keep parsing the body; set flags round-trip.
        let bare = serde_json::to_value(SearchRequest::new("atlas")).unwrap();
        assert!(bare.get("realtime").is_none());
        assert!(bare.get("context").is_none());
        let set = SearchRequest {
            realtime: true,
            context: Some("public-surface".to_string()),
            ..SearchRequest::new("atlas")
        };
        let value = serde_json::to_value(&set).unwrap();
        assert_eq!(value["realtime"], serde_json::json!(true));
        assert_eq!(value["context"], serde_json::json!("public-surface"));
        let back: SearchRequest = serde_json::from_value(value).unwrap();
        assert!(back.realtime);
        assert_eq!(back.context.as_deref(), Some("public-surface"));
    }

    #[test]
    fn generic_filter_dimensions_match_atlas_proto() {
        let mut filters = FilterSpec::default();
        assert_eq!(filters.dimension_values("kind"), None);
        filters.set_dimension("kind", vec!["message".to_string()]);
        filters.set_dimension("source-app", vec!["mail".to_string()]);
        assert_eq!(
            filters.dimension_values("kind"),
            Some(&["message".to_string()][..])
        );
        assert_eq!(
            filters.dimension_values("source-app"),
            Some(&["mail".to_string()][..])
        );
        filters.set_dimension("source-app", Vec::new());
        assert_eq!(filters.dimension_values("source-app"), None);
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
}
