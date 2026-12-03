//! Shared value/row model: the least common denominator between the
//! Turso hrana pipeline encoding and rusqlite's value types, mirroring
//! what the Python's row dicts carry.

use serde_json::Value as Json;

/// A SQL parameter / column value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    /// Text, preserving Python's `dict.get` semantics: anything that is
    /// not a text column reads as `None`.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
}

/// One result row: ordered (column name, value) pairs, like the
/// Python's `dict` rows.
#[derive(Debug, Clone, Default)]
pub struct Row {
    cols: Vec<(String, Value)>,
}

impl Row {
    pub fn new(cols: Vec<(String, Value)>) -> Row {
        Row { cols }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.cols.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        self.get(name).and_then(Value::as_i64)
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(Value::as_f64)
    }

    pub fn get_text(&self, name: &str) -> Option<&str> {
        self.get(name).and_then(Value::as_text)
    }
}

/// A parametrized SQL statement: the unit both backends execute and
/// the unit the parity fixtures record.
#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub sql: String,
    pub args: Vec<Value>,
}

impl Stmt {
    pub fn new(sql: impl Into<String>, args: Vec<Value>) -> Stmt {
        Stmt {
            sql: sql.into(),
            args,
        }
    }
}

/// One branch hit in rank order. `dist` is the cosine distance for
/// vector hits (`None` for FTS hits; the Python carries `None` raw
/// values for the FTS branch and a possibly-missing distance for
/// index-branch survivors).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchHit {
    pub chunk_id: i64,
    pub dist: Option<f64>,
}

/// The fused pools one search runs over.
#[derive(Debug, Clone, Default)]
pub struct BranchPools {
    pub fts: Vec<BranchHit>,
    pub vector: Vec<BranchHit>,
    /// Per-candidate embedding-model provenance (#7647, M5 of the
    /// #6060 decision): chunk id -> the `embedding_model` recorded
    /// in the `atlas_manifest` of the shard that produced the
    /// candidate, copied at fan-out time. Empty for monolith-served
    /// pools: those candidates carry no shard-manifest provenance
    /// and trace as null (the trace module's null-until-known
    /// convention), never an invented value.
    pub candidate_models: std::collections::HashMap<i64, String>,
    /// Per-candidate corpus provenance (#16880): chunk id -> the
    /// `source_unit` recorded in the manifest of the shard that
    /// produced the candidate, copied at fan-out time — the
    /// branch-level corpus record, mirroring `candidate_models`.
    /// Empty for monolith-served pools (no shard provenance) and
    /// for candidates from unattributed shards.
    pub candidate_corpora: std::collections::HashMap<i64, String>,
    /// The embedding models the vector branch ran, one per model
    /// present in the scanned shard set (#18634), in branch order.
    /// More than one entry means the mixed-embedder path served the
    /// pool (branches fused by rank). Empty for monolith-served
    /// pools and for single-model fan-out exactly as before.
    pub vector_branch_models: Vec<String>,
}

/// The branch inputs, mirroring `run_search`'s per-mode state.
#[derive(Debug, Clone)]
pub struct BranchQuery {
    pub match_expr: Option<String>,
    /// Normalized (and possibly truncated) query vector.
    pub query_vector: Option<Vec<f32>>,
    /// The raw query text and truncation the query vector was
    /// produced with, when the caller can supply them. The shard
    /// fan-out's mixed-embedder path (#18634) needs the text to
    /// embed the query once per additional model present in the
    /// shard set; backends that never fan out ignore both fields.
    pub query_text: Option<String>,
    pub trunc: usize,
    pub pool: usize,
    /// Independent query-time limits for sharded vector fan-out.
    pub shard_top_k: usize,
    pub global_top_k: usize,
    pub vector_backend: crate::VectorBackend,
}

impl BranchQuery {
    /// The vector-pool limit for a single-store (monolith) backend
    /// (#5774). A monolith is a fan-out of one shard: its vector
    /// branch is that shard's scan, so `shard_top_k` bounds it, and
    /// the merged fan-in is the same single pool, so `global_top_k`
    /// bounds it too — the effective limit is `pool` (the per-branch
    /// candidate pool) cut by both knobs. The FTS branch is NOT
    /// bounded by either knob, mirroring the sharded path, where
    /// FTS is monolith-served with `pool` alone and the knobs bind
    /// only the vector fan-out.
    pub fn vector_pool_limit(&self) -> usize {
        self.pool.min(self.shard_top_k).min(self.global_top_k)
    }
}

/// A chunk's detail row (the Python's `fetch_details` output), with
/// effective sensitivity resolved: chunk sensitivity, falling back to
/// the session label's (Python: `chunk_sensitivity or l_sensitivity`).
#[derive(Debug, Clone)]
pub struct ChunkDetail {
    pub chunk_id: i64,
    pub text: String,
    pub chunk_idx: i64,
    pub message_id: String,
    pub m_role: Option<String>,
    pub session_id: String,
    pub s_title: Option<String>,
    pub s_client: Option<String>,
    pub s_created_at: Option<String>,
    pub l_kind: Option<String>,
    pub l_topics: Option<String>,
    pub l_projects: Option<String>,
    pub eff_sensitivity: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NeighborRow {
    pub chunk_id: i64,
    pub chunk_idx: i64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct MessageRow {
    pub id: String,
    pub role: Option<String>,
    pub text: String,
}

/// The Python's `parse_json_list`: non-list / unparsable / empty
/// inputs all read as an empty list.
pub fn parse_json_list(v: Option<&str>) -> Vec<Json> {
    let Some(s) = v else { return Vec::new() };
    if s.is_empty() {
        return Vec::new();
    }
    match serde_json::from_str::<Json>(s) {
        Ok(Json::Array(items)) => items,
        _ => Vec::new(),
    }
}

/// Python's `round(x, 6)`: round the exact binary value to six
/// decimal places (ties to even, as CPython's float round does via
/// correct decimal rounding), then take the nearest f64 — whose
/// shortest repr is the decimal the Python prints.
pub fn round6(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.6}").parse::<f64>().unwrap_or(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: the #5774 knob inventory — on a single-store
    /// backend the vector pool is bounded by every one of `pool`,
    /// `shard_top_k`, and `global_top_k`, i.e. their minimum; any
    /// one of them alone can shrink the pool, none can grow it
    /// past another.
    #[test]
    fn vector_pool_limit_is_the_min_of_pool_and_topk_knobs() {
        let q = |pool, shard_top_k, global_top_k| BranchQuery {
            match_expr: None,
            query_vector: None,
            query_text: None,
            trunc: 0,
            pool,
            shard_top_k,
            global_top_k,
            vector_backend: crate::VectorBackend::Scan,
        };
        // Shipped defaults (query-parameters-v1.json): no change.
        assert_eq!(q(100, 100, 100).vector_pool_limit(), 100);
        assert_eq!(q(100, 5, 100).vector_pool_limit(), 5);
        assert_eq!(q(100, 100, 7).vector_pool_limit(), 7);
        assert_eq!(q(100, 5, 7).vector_pool_limit(), 5);
        // A knob above `pool` never widens the per-branch pool.
        assert_eq!(q(10, 500, 500).vector_pool_limit(), 10);
    }

    #[test]
    fn round6_matches_python() {
        assert_eq!(round6(0.17424242424242425), 0.174242);
        assert_eq!(round6(1.0 / 11.0), 0.090909);
        assert_eq!(round6(0.0), 0.0);
        assert_eq!(round6(2.0), 2.0);
        assert_eq!(round6(0.0018811234), 0.001881);
    }

    #[test]
    fn parse_json_list_shapes() {
        assert_eq!(parse_json_list(None), Vec::<Json>::new());
        assert_eq!(parse_json_list(Some("")), Vec::<Json>::new());
        assert_eq!(parse_json_list(Some("not json")), Vec::<Json>::new());
        assert_eq!(parse_json_list(Some("{\"a\":1}")), Vec::<Json>::new());
        assert_eq!(
            parse_json_list(Some("[\"nixos\", \"backup\"]")),
            vec![Json::from("nixos"), Json::from("backup")]
        );
    }
}

/// Convert one `details_sql` row into a [`ChunkDetail`], resolving
/// effective sensitivity the Python's way (`chunk or label`).
/// Only the chunk id is structurally required; other columns fall
/// back to empty/None the way the Python's dict reads tolerate.
pub fn detail_from_row(r: &Row) -> Option<ChunkDetail> {
    let chunk_sens = r.get_text("chunk_sensitivity").filter(|s| !s.is_empty());
    let eff = chunk_sens
        .or_else(|| r.get_text("l_sensitivity"))
        .map(str::to_string);
    Some(ChunkDetail {
        chunk_id: r.get_i64("chunk_id")?,
        text: r.get_text("text").unwrap_or("").to_string(),
        chunk_idx: r.get_i64("chunk_idx").unwrap_or(0),
        message_id: r.get_text("message_id").unwrap_or("").to_string(),
        m_role: r.get_text("m_role").map(str::to_string),
        session_id: r.get_text("session_id").unwrap_or("").to_string(),
        s_title: r.get_text("s_title").map(str::to_string),
        s_client: r.get_text("s_client").map(str::to_string),
        s_created_at: r.get_text("s_created_at").map(str::to_string),
        l_kind: r.get_text("l_kind").map(str::to_string),
        l_topics: r.get_text("l_topics").map(str::to_string),
        l_projects: r.get_text("l_projects").map(str::to_string),
        eff_sensitivity: eff,
    })
}

impl Row {
    /// The first column's value (for single-column queries).
    pub fn first_value(&self) -> Option<&Value> {
        self.cols.first().map(|(_, v)| v)
    }
}

/// The production vector table (the CLI's `VEC_TABLE`).
pub const DEFAULT_VEC_TABLE: &str = "vec_snowflake_m_v2_768_f32";

/// The production embedder identity (the CLI's `MODEL`): the
/// HuggingFace org/name spelling. Shard and staging manifests
/// stamp a different string for the same model —
/// [`EMBEDDING_MODEL_ID`](crate::shards::EMBEDDING_MODEL_ID), the
/// bare lowercase name — and the two spellings are compared only
/// within their own subsystems; no code converts between them
/// (#13284).
pub const DEFAULT_MODEL: &str = "Snowflake/snowflake-arctic-embed-m-v2.0";

/// How the vector branch gathers its pool. The default stays
/// `Scan` (the current production path) until the #5356
/// golden-parity cutover promotes a winner from the A/B.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VectorBackend {
    #[default]
    Scan,
    IndexFixed,
    IndexFill,
}

impl VectorBackend {
    pub fn as_str(&self) -> &'static str {
        match self {
            VectorBackend::Scan => "scan",
            VectorBackend::IndexFixed => "index-fixed",
            VectorBackend::IndexFill => "index-fill",
        }
    }

    pub fn parse(s: &str) -> Option<VectorBackend> {
        match s {
            "scan" => Some(VectorBackend::Scan),
            "index-fixed" => Some(VectorBackend::IndexFixed),
            "index-fill" => Some(VectorBackend::IndexFill),
            _ => None,
        }
    }
}
