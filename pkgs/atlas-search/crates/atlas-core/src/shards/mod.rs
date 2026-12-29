//! The atlas core tier as a consumer sees it: a set of TursoDB scan
//! shards (`atlas-core-<tier>-<topic>-<nn>`, issue #5669 shard map)
//! that together replace the monolith for the vector branch
//! (issue #5755, design #5667 section 4.2 / 5).
//!
//! * **Discovery** ([`discover`]): a [`ShardLister`] names candidate
//!   databases, each candidate's `atlas_manifest` table is the
//!   self-description that is read and cross-checked against the
//!   name (manifest fan-out at startup). New shards join by
//!   existing, never by code change. Physical enumeration is
//!   candidate discovery only: with [`DiscoveryOptions::catalog`]
//!   set, the #6057 §6.3 gate serves exactly the committed
//!   generation's manifest list (see [`catalog`]). The registry-of-record
//!   alternative (a registry DB) is deliberately not used: the pilot
//!   registry DB was deleted in the 2026-11-06 spike cleanup and the
//!   staging-tier registry (#5669) tracks *staging units*, not scan
//!   shards. When that registry grows a shard table it becomes one
//!   more [`ShardLister`].
//! * **Tier ceiling is physical**: a [`TierCeiling`] decides which
//!   tiers are connected to at all. A shard above the ceiling (or a
//!   tier the connector holds no credential for) is never
//!   connected, never probed and never scanned. Enforcement points:
//!   [`discover`] (the service's maximum), [`ShardSet::select`]
//!   (the per-caller ceiling) and [`scan::scan_one`] (last line of
//!   defence). See [`TierCeiling`] for the ladder mapping.
//! * **Fan-out** ([`scan`]): exact cosine scan, top-k per shard, in
//!   parallel, merged by distance with internal shards winning ties.

pub mod catalog;
pub mod content;
pub mod embed_store;
pub mod keyword;
pub mod local;
pub mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::filters::Sensitivity;
use crate::turso::{HttpTransport, PipelineTransport};
use crate::types::{Stmt, Value};

pub use catalog::{CATALOG_FORMAT, CommittedCatalog, CommittedShard};
pub use content::{
    ContentStore, ContentStores, content_store_name, discover_content_stores,
    parse_content_store_name,
};
pub use embed_store::ShardEmbeddingStore;
pub use keyword::{
    KeywordStore, KeywordStores, discover_keyword_stores, keyword_store_name,
    parse_keyword_store_name,
};
pub use local::{DirLister, LocalShardTransport, ReplicaHomeLister, replica_home_targets};
pub use scan::{
    FANOUT_CANCELLED, FanoutBranch, FanoutQuery, FanoutResult, MergeProof, MultiFanoutQuery,
    ShardHit, ShardPage, ShardProof, ShardedBackend, fanout_scan, fanout_scan_multi,
    fanout_scan_multi_streaming, fanout_scan_streaming, fuse_model_branches, merge_top_k,
};

/// Name prefix shared by every core-tier database (scan shards and
/// content stores).
pub const SHARD_PREFIX: &str = "atlas-core-";

// ------------------------------------------------------------- tier -----

/// A physical sensitivity level (design 4.2): separate databases,
/// separate credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Public,
    Internal,
    Secret,
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Public, Tier::Internal, Tier::Secret];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Public => "public",
            Tier::Internal => "internal",
            Tier::Secret => "secret",
        }
    }

    pub fn parse(s: &str) -> Option<Tier> {
        match s {
            "public" => Some(Tier::Public),
            "internal" => Some(Tier::Internal),
            "secret" => Some(Tier::Secret),
            _ => None,
        }
    }

    /// Height on the ceiling ladder: a ceiling admits every tier at
    /// or below its own.
    pub fn level(self) -> u8 {
        match self {
            Tier::Public => 0,
            Tier::Internal => 1,
            Tier::Secret => 2,
        }
    }

    /// Merge preference when distances tie: internal (the default
    /// level, the bulk of the corpus) first, then public, then
    /// secret.
    pub fn merge_rank(self) -> u8 {
        match self {
            Tier::Internal => 0,
            Tier::Public => 1,
            Tier::Secret => 2,
        }
    }

    /// The environment variable naming this tier's read-only Turso
    /// token. Secret has its own variable: it is never derived from
    /// another tier's credential.
    pub fn token_env(self) -> &'static str {
        match self {
            Tier::Public => "ATLAS_TURSO_TOKEN_PUBLIC",
            Tier::Internal => "ATLAS_TURSO_TOKEN_INTERNAL",
            Tier::Secret => "ATLAS_TURSO_TOKEN_SECRET",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The highest tier a caller may scan.
///
/// The row-level sensitivity ladder maps onto tiers as in the #5669
/// restore (secret-bearing -> secret; personal and local-only ->
/// internal; shareable -> public):
///
/// | `--max-sensitivity` | ceiling tier |
/// |---|---|
/// | shareable | public |
/// | personal (default), local-only | internal |
/// | secret-bearing | secret |
///
/// So the default fan-out can never include the secret tier; it
/// takes an explicit `secret-bearing` ceiling *and* a secret
/// credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TierCeiling(pub Tier);

impl TierCeiling {
    pub fn from_sensitivity(s: Sensitivity) -> TierCeiling {
        TierCeiling(match s {
            Sensitivity::Public => Tier::Public,
            Sensitivity::Internal | Sensitivity::Private => Tier::Internal,
            Sensitivity::Sensitive => Tier::Secret,
        })
    }

    pub fn admits(self, tier: Tier) -> bool {
        tier.level() <= self.0.level()
    }
}

// ------------------------------------------------------------- names ----

/// `atlas-core-<tier>-<topic>-<nn>` -> (tier, topic, part).
/// Content stores (`atlas-core-<tier>-content`) and anything else do
/// not parse: they are not scan shards.
pub fn parse_shard_name(name: &str) -> Option<(Tier, String, u32)> {
    let rest = name.strip_prefix(SHARD_PREFIX)?;
    let (tier_s, rest) = rest.split_once('-')?;
    let tier = Tier::parse(tier_s)?;
    let (topic, nn) = rest.rsplit_once('-')?;
    if topic.is_empty() || nn.len() < 2 || !nn.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((tier, topic.to_string(), nn.parse().ok()?))
}

// ---------------------------------------------------------- endpoints ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShardLocation {
    /// A hosted Turso database (`<host>`, no scheme).
    Turso { host: String },
    /// A local SQLite/libSQL file (tests, embedded replicas).
    File(PathBuf),
}

/// A candidate database a lister found. Not yet trusted: its
/// manifest has not been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardEndpoint {
    pub name: String,
    pub location: ShardLocation,
}

/// Where candidate shards come from. Implementations only *name*
/// databases; they never open one.
pub trait ShardLister {
    fn list(&self) -> Result<Vec<ShardEndpoint>>;
}

/// A fixed list (service config, tests).
pub struct StaticLister(pub Vec<ShardEndpoint>);

impl ShardLister for StaticLister {
    fn list(&self) -> Result<Vec<ShardEndpoint>> {
        Ok(self.0.clone())
    }
}

/// The Turso platform API database listing
/// (`GET /v1/organizations/{org}/databases`, response
/// `{"databases":[{"Name":..,"Hostname":..},..]}`). The bearer token
/// is a platform API token read from the environment variable named
/// by `token_env`; never logged.
pub struct TursoApiLister {
    pub org: String,
    pub token: String,
}

pub const TURSO_API_TOKEN_ENV: &str = "TURSO_API_TOKEN";

impl TursoApiLister {
    pub fn from_env(org: &str) -> Result<TursoApiLister> {
        match std::env::var(TURSO_API_TOKEN_ENV) {
            Ok(t) if !t.is_empty() => Ok(TursoApiLister {
                org: org.to_string(),
                token: t,
            }),
            _ => Err(Error::fatal(format!(
                "shard discovery: {TURSO_API_TOKEN_ENV} is not set"
            ))),
        }
    }
}

/// Parse the platform API listing into endpoints (only `atlas-core-`
/// names; everything else in the org is none of our business).
pub fn parse_database_list(body: &Json) -> Vec<ShardEndpoint> {
    body.get("databases")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let name = d.get("Name").and_then(Json::as_str)?;
            if !name.starts_with(SHARD_PREFIX) {
                return None;
            }
            let host = d
                .get("Hostname")
                .or_else(|| d.get("hostname"))
                .and_then(Json::as_str)?;
            Some(ShardEndpoint {
                name: name.to_string(),
                location: ShardLocation::Turso {
                    host: host.to_string(),
                },
            })
        })
        .collect()
}

impl ShardLister for TursoApiLister {
    fn list(&self) -> Result<Vec<ShardEndpoint>> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build()
            .into();
        let url = format!(
            "https://api.turso.tech/v1/organizations/{}/databases",
            self.org
        );
        let mut resp = agent
            .get(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(|e| Error::backend(format!("shard discovery: list request failed: {e}")))?;
        let status = resp.status().as_u16();
        let mut text = String::new();
        resp.body_mut()
            .as_reader()
            .read_to_string(&mut text)
            .map_err(|e| Error::backend(format!("shard discovery: list read failed: {e}")))?;
        if status != 200 {
            return Err(Error::fatal(format!(
                "shard discovery: database list returned HTTP {status}"
            )));
        }
        let body: Json = serde_json::from_str(&text)
            .map_err(|e| Error::backend(format!("shard discovery: bad list JSON: {e}")))?;
        Ok(parse_database_list(&body))
    }
}

// ---------------------------------------------------------- connector ---

/// A shard's query channel. The Turso HTTP transport and the local
/// file transport both qualify.
pub trait ShardTransport: PipelineTransport + Send + Sync {}
impl<T: PipelineTransport + Send + Sync> ShardTransport for T {}

/// Opens shards. `can_open` is the credential half of the physical
/// ceiling: a tier without a credential is never connected.
pub trait ShardConnector: Send + Sync {
    fn can_open(&self, tier: Tier) -> bool;
    fn connect(&self, endpoint: &ShardEndpoint, tier: Tier) -> Result<Arc<dyn ShardTransport>>;
}

/// Per-tier read-only Turso tokens. Held as values in memory only;
/// never printed ([`fmt::Debug`] shows tiers, not tokens).
#[derive(Clone, Default)]
pub struct TierCredentials {
    tokens: BTreeMap<Tier, String>,
}

impl fmt::Debug for TierCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TierCredentials")
            .field("tiers", &self.tokens.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl TierCredentials {
    pub fn new() -> TierCredentials {
        TierCredentials::default()
    }

    pub fn with(mut self, tier: Tier, token: impl Into<String>) -> TierCredentials {
        self.tokens.insert(tier, token.into());
        self
    }

    /// One token per tier from [`Tier::token_env`]; unset or empty
    /// variables leave the tier closed.
    pub fn from_env() -> TierCredentials {
        let mut c = TierCredentials::new();
        for tier in Tier::ALL {
            if let Ok(t) = std::env::var(tier.token_env())
                && !t.is_empty()
            {
                c.tokens.insert(tier, t);
            }
        }
        c
    }

    pub fn has(&self, tier: Tier) -> bool {
        self.tokens.contains_key(&tier)
    }

    /// The token source for [`crate::turso::ReplicaTransport::open`]:
    /// the tier's own read-only token. Secret tier is refused here too,
    /// even if a secret token is held, so a replica never receives one.
    pub fn replica_token(&self, tier: Tier) -> Result<String> {
        if tier == Tier::Secret {
            return Err(Error::fatal(crate::turso::REPLICA_SECRET_TIER_REFUSED));
        }
        self.tokens.get(&tier).cloned().ok_or_else(|| {
            Error::fatal(format!(
                "replica: no {tier}-tier credential ({})",
                tier.token_env()
            ))
        })
    }
}

/// The production connector: Turso shards over HTTPS with the
/// tier's own token, local files directly (a file is already on
/// this machine; the tier ceiling still gates it).
pub struct StdConnector {
    pub creds: TierCredentials,
    /// Local files need no credential (they are already on this
    /// machine). The tier ceiling still gates them.
    pub local_files: bool,
}

impl StdConnector {
    pub fn local_files() -> StdConnector {
        StdConnector {
            creds: TierCredentials::new(),
            local_files: true,
        }
    }
}

impl ShardConnector for StdConnector {
    fn can_open(&self, tier: Tier) -> bool {
        self.local_files || self.creds.has(tier)
    }

    fn connect(&self, endpoint: &ShardEndpoint, tier: Tier) -> Result<Arc<dyn ShardTransport>> {
        match &endpoint.location {
            ShardLocation::Turso { host } => {
                let token = self.creds.tokens.get(&tier).ok_or_else(|| {
                    Error::fatal(format!(
                        "shard {}: no {tier}-tier credential ({})",
                        endpoint.name,
                        tier.token_env()
                    ))
                })?;
                Ok(Arc::new(HttpTransport::new(host, token.clone())))
            }
            ShardLocation::File(path) => Ok(Arc::new(LocalShardTransport::open(path)?)),
        }
    }
}

// ----------------------------------------------------------- manifest ---

/// The embedding model + pipeline identity that produced every
/// shard's vectors (#6060 decision record, contract points M1/M2,
/// #7646): one embedding model for every Atlas tier. Recorded per
/// shard in the manifest's `embedding_model` key and checked before
/// fan-out, so vectors embedded by different models are never merged
/// as if they were comparable.
///
/// This is the bare lowercase spelling of the one model; the query
/// path names the same model by its HuggingFace org/name spelling
/// ([`crate::types::DEFAULT_MODEL`]). The two strings never
/// string-equal and are compared only within their own subsystems;
/// no code converts between them (#13284).
pub const EMBEDDING_MODEL_ID: &str = "snowflake-arctic-embed-m-v2.0";

/// A shard's `atlas_manifest` (key/value self-description).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub shard: String,
    pub tier: Tier,
    pub topic: String,
    pub part: Option<u32>,
    pub expected_chunks: Option<u64>,
    pub metric: String,
    /// The `embedding_model` key: model + pipeline identity of the
    /// shard's vectors. `None` when the key is absent (a shard
    /// written before the key existed); discovery refuses `None`
    /// in strict mode (#7646).
    pub embedding_model: Option<String>,
    /// The `source_unit` key: the staging unit (corpus) whose
    /// promotion wrote this shard (#16880). `None` when the key is
    /// absent — a shard no promotion stamped is unattributed, and
    /// corpus scoping treats unattributed as outside every scope
    /// (fail closed), never as part of all of them.
    pub source_unit: Option<String>,
}

impl Manifest {
    pub fn from_pairs(pairs: &BTreeMap<String, String>) -> Result<Manifest> {
        let need = |k: &str| {
            pairs
                .get(k)
                .cloned()
                .ok_or_else(|| Error::fatal(format!("atlas_manifest has no `{k}` key")))
        };
        let tier_s = need("tier")?;
        let tier = Tier::parse(&tier_s)
            .ok_or_else(|| Error::fatal(format!("atlas_manifest tier `{tier_s}` is unknown")))?;
        Ok(Manifest {
            shard: need("shard")?,
            tier,
            topic: need("topic")?,
            part: pairs.get("part").and_then(|p| p.parse().ok()),
            expected_chunks: pairs.get("expected_chunks").and_then(|p| p.parse().ok()),
            metric: need("metric")?,
            embedding_model: pairs.get("embedding_model").cloned(),
            source_unit: pairs.get("source_unit").cloned(),
        })
    }

    /// Read the manifest over a shard transport.
    pub fn read(t: &dyn ShardTransport) -> Result<Manifest> {
        let rows = t
            .pipeline(&[Stmt::new(
                "SELECT \"key\" AS k, value AS v FROM atlas_manifest",
                vec![],
            )])?
            .into_iter()
            .next()
            .unwrap_or_default();
        let pairs: BTreeMap<String, String> = rows
            .iter()
            .filter_map(|r| Some((r.get_text("k")?.to_string(), r.get_text("v")?.to_string())))
            .collect();
        Manifest::from_pairs(&pairs)
    }
}

// ---------------------------------------------------------------- set ---

#[derive(Debug, Clone)]
pub struct ShardInfo {
    pub name: String,
    pub tier: Tier,
    pub topic: String,
    pub part: u32,
    pub expected_chunks: Option<u64>,
    /// The shard's validated `embedding_model` identity (#7646).
    pub embedding_model: String,
    /// The corpus (staging unit) whose promotion wrote this shard,
    /// from the manifest's `source_unit` key (#16880). `None` =
    /// unattributed: corpus scoping excludes such shards whenever
    /// a scope is present.
    pub source_unit: Option<String>,
    /// `count(*)` of `chunks` at discovery time.
    pub chunks: u64,
    /// Whether discovery verified a usable DiskANN index over the
    /// set's vector table on this shard (#32979): the index and its
    /// shadow table are both registered and the shadow's row count
    /// equals the vector table's row count. Index-mode fan-out
    /// queries use the index only on shards where this holds; every
    /// other shard is scanned exactly. (The current tursodb shard
    /// engine cannot create vector indexes at all, so this is false
    /// on every shard until the engine gains index support or a
    /// shard is rebuilt on the libsql engine.)
    pub vec_index: bool,
    /// Whether the shard carries the session-metadata tables
    /// (messages link rows + sessions + session_labels) that the
    /// fan-out's session-filtered statements join against (#34290).
    /// Probed at discovery; a session-filtered query that selects
    /// a shard without them fails loudly, naming the shard.
    pub session_metadata: bool,
    pub endpoint: ShardEndpoint,
}

/// A candidate that did not join the set, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub name: String,
    pub reason: String,
}

/// The discovered scan shards, ordered internal-first
/// (`merge_rank`, then topic, then part).
pub struct ShardSet {
    shards: Vec<ShardInfo>,
    transports: BTreeMap<String, Arc<dyn ShardTransport>>,
    vec_table: String,
    /// The highest tier this set was discovered under (the
    /// service's maximum). Per-caller ceilings can only narrow it.
    discovery_ceiling: TierCeiling,
    pub rejections: Vec<Rejection>,
    /// The committed catalog generation this set is pinned to, if
    /// discovery ran through the #6057 §6.3 visibility gate. `None`
    /// means physical enumeration only (ungated legacy path).
    catalog: Option<CommittedCatalog>,
}

impl ShardSet {
    pub fn shards(&self) -> &[ShardInfo] {
        &self.shards
    }

    pub fn vec_table(&self) -> &str {
        &self.vec_table
    }

    pub fn discovery_ceiling(&self) -> TierCeiling {
        self.discovery_ceiling
    }

    pub(crate) fn transport(&self, name: &str) -> Option<&Arc<dyn ShardTransport>> {
        self.transports.get(name)
    }

    /// The caller-ceiling enforcement point: the shards a caller
    /// with `ceiling` may scan, optionally scoped to `topics`
    /// (manifest topics; `None` = all). Fails closed when the
    /// ceiling's own tier was not part of this set's discovery
    /// (e.g. a secret-bearing caller against a set discovered
    /// without the secret credential) rather than quietly answering
    /// from fewer tiers than the caller asked for.
    pub fn select(
        &self,
        ceiling: TierCeiling,
        topics: Option<&[String]>,
    ) -> Result<Vec<&ShardInfo>> {
        self.select_scoped(ceiling, topics, None)
    }

    /// [`ShardSet::select`] with a corpus scope (#16880): when
    /// `corpora` is present, only shards whose recorded
    /// `source_unit` names one of the scoped corpora are selected.
    /// The scope applies here — at shard selection, before any
    /// branch query runs — exactly where the ceiling applies, so a
    /// scoped caller's branches never touch an out-of-scope shard.
    /// A shard with no `source_unit` is unattributed and is
    /// excluded under any scope: unknown provenance is not
    /// membership (fail closed, the same rule discovery applies to
    /// a missing `embedding_model`).
    pub fn select_scoped(
        &self,
        ceiling: TierCeiling,
        topics: Option<&[String]>,
        corpora: Option<&[String]>,
    ) -> Result<Vec<&ShardInfo>> {
        if !self.discovery_ceiling.admits(ceiling.0) {
            return Err(Error::fatal(format!(
                "shard fan-out: ceiling `{}` is above what this consumer was opened for \
                 (`{}`); a {}-capable credential is required, explicitly",
                ceiling.0, self.discovery_ceiling.0, ceiling.0
            )));
        }
        Ok(self
            .shards
            .iter()
            .filter(|s| ceiling.admits(s.tier))
            .filter(|s| topics.is_none_or(|ts| ts.iter().any(|t| t == &s.topic)))
            .filter(|s| {
                corpora.is_none_or(|cs| s.source_unit.as_ref().is_some_and(|u| cs.contains(u)))
            })
            .collect())
    }

    /// Canonical text naming the shard set and per-shard counts:
    /// the material for the result-cache snapshot id (#5668), so a
    /// re-shard or a promotion batch changes it.
    pub fn snapshot_material(&self) -> String {
        let mut lines: Vec<String> = self
            .shards
            .iter()
            .map(|s| {
                format!(
                    "{}\t{}\t{}\t{}\t{}",
                    s.name,
                    s.tier,
                    s.chunks,
                    s.source_unit.as_deref().unwrap_or(""),
                    s.vec_index as u8
                )
            })
            .collect();
        lines.sort();
        lines.join("\n")
    }

    /// Hex sha256 of [`ShardSet::snapshot_material`].
    pub fn snapshot_id(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.snapshot_material().as_bytes());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The committed generation this set is pinned to (`None` when
    /// discovery ran ungated).
    pub fn catalog_generation(&self) -> Option<u64> {
        self.catalog.as_ref().map(|c| c.generation)
    }

    /// The committed-generation snapshot id (design #6057 §6.3): the
    /// id a fresh fan-out pins at query start and result-cache keying
    /// must consume. `None` when discovery ran ungated, in which case
    /// only the physical [`ShardSet::snapshot_id`] exists.
    pub fn catalog_snapshot_id(&self) -> Option<String> {
        self.catalog.as_ref().map(|c| c.snapshot_id())
    }
}

// ---------------------------------------------------------- discovery ---

#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    /// The service's maximum tier. Shards above it are never
    /// connected.
    pub ceiling: TierCeiling,
    /// The embedding-model identity this consumer embeds queries
    /// with; shards recording a different (or no) identity are
    /// refused at probe (#7646). Defaults to the mandated model.
    pub embedding_model: String,
    /// Mixed-model sets (#18634): when true, a shard recording a
    /// *different* (but present) `embedding_model` is admitted, its
    /// identity recorded on the `ShardInfo`; the query path then
    /// embeds per model and fuses by rank. A missing key is still
    /// refused — provenance unknown is not provenance shared.
    /// Defaults to false: the #7646 single-model refusal stands.
    pub allow_mixed_models: bool,
    pub vec_table: String,
    /// Integrity failures (unreadable manifest, manifest disagreeing
    /// with the shard name, wrong metric) normally abort discovery
    /// so a search never silently covers fewer shards than the
    /// corpus has. `lenient` records them as [`Rejection`]s instead.
    pub lenient: bool,
    /// Opt-in #6057 §6.3 visibility gate: when set, discovery serves
    /// exactly this generation's committed manifest list. A physical
    /// shard absent from the catalog is refused before probing, a
    /// committed shard missing from the listing is reported, and a
    /// manifest disagreeing with its committed entry is refused.
    /// `None` (the default) keeps the legacy physical-enumeration
    /// behavior unchanged.
    pub catalog: Option<CommittedCatalog>,
}

impl DiscoveryOptions {
    pub fn new(ceiling: TierCeiling) -> DiscoveryOptions {
        DiscoveryOptions {
            ceiling,
            embedding_model: EMBEDDING_MODEL_ID.to_string(),
            allow_mixed_models: false,
            vec_table: crate::types::DEFAULT_VEC_TABLE.to_string(),
            lenient: false,
            catalog: None,
        }
    }
}

struct Candidate {
    endpoint: ShardEndpoint,
    tier: Tier,
    topic: String,
    part: u32,
}

fn probe(
    connector: &dyn ShardConnector,
    c: &Candidate,
    expected_embedding_model: &str,
    committed: Option<&CommittedShard>,
    allow_mixed_models: bool,
    vec_table: &str,
) -> Result<(ShardInfo, Arc<dyn ShardTransport>)> {
    let t = connector.connect(&c.endpoint, c.tier)?;
    let m = Manifest::read(t.as_ref())
        .map_err(|e| Error::fatal(format!("shard {}: {e}", c.endpoint.name)))?;
    let mismatch = |what: &str, got: String, want: String| {
        Error::fatal(format!(
            "shard {}: manifest {what} `{got}` disagrees with its name (`{want}`)",
            c.endpoint.name
        ))
    };
    if m.shard != c.endpoint.name {
        return Err(mismatch("shard", m.shard, c.endpoint.name.clone()));
    }
    if m.tier != c.tier {
        return Err(mismatch("tier", m.tier.to_string(), c.tier.to_string()));
    }
    if m.topic != c.topic {
        return Err(mismatch("topic", m.topic, c.topic.clone()));
    }
    if m.metric != "cosine" {
        return Err(Error::fatal(format!(
            "shard {}: metric `{}` is not cosine; this consumer scans with vector_distance_cos",
            c.endpoint.name, m.metric
        )));
    }
    // M1/M2 (#7646): the shard's vectors must have been embedded by
    // the same model + pipeline as this consumer's query vectors.
    // A missing key is a refusal too — provenance unknown is not
    // provenance shared. Errors name the shard and both identities.
    match &m.embedding_model {
        None => {
            return Err(Error::fatal(format!(
                "shard {}: atlas_manifest has no `embedding_model` key; this consumer embeds with `{expected_embedding_model}` and a shard of unknown embedding provenance must not be scanned",
                c.endpoint.name
            )));
        }
        Some(got) if got != expected_embedding_model && !allow_mixed_models => {
            return Err(Error::fatal(format!(
                "shard {}: embedding_model `{got}` does not match this consumer's `{expected_embedding_model}`; vectors from different embedding models are not comparable",
                c.endpoint.name
            )));
        }
        _ => {}
    }
    // #6057 §6.3 gate: the manifest must agree with the committed
    // generation entry. A mismatch means the prepare and the commit
    // disagree, so reconciliation (§6.4) must quarantine first; the
    // shard is refused rather than served or silently dropped.
    if let Some(entry) = committed {
        if entry.expected_chunks != m.expected_chunks {
            return Err(Error::fatal(format!(
                "shard {}: manifest expected_chunks `{}` disagrees with committed generation entry `{}`",
                c.endpoint.name,
                m.expected_chunks
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                entry
                    .expected_chunks
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".to_string()),
            )));
        }
        if entry.embedding_model != m.embedding_model {
            return Err(Error::fatal(format!(
                "shard {}: manifest embedding_model `{}` disagrees with committed generation entry `{}`",
                c.endpoint.name,
                m.embedding_model.as_deref().unwrap_or("-"),
                entry.embedding_model.as_deref().unwrap_or("-"),
            )));
        }
    }
    let n = t
        .pipeline(&[Stmt::new("SELECT COUNT(*) AS n FROM chunks", vec![])])?
        .into_iter()
        .next()
        .and_then(|rows| rows.into_iter().next())
        .and_then(|r| r.get_i64("n"))
        .ok_or_else(|| {
            Error::backend(format!("shard {}: chunk count unreadable", c.endpoint.name))
        })?;
    let vec_index = vec_index_verified(t.as_ref(), vec_table);
    let session_metadata = session_metadata_present(t.as_ref());
    Ok((
        ShardInfo {
            name: c.endpoint.name.clone(),
            tier: c.tier,
            topic: c.topic.clone(),
            part: m.part.unwrap_or(c.part),
            expected_chunks: m.expected_chunks,
            embedding_model: m.embedding_model.clone().unwrap_or_default(),
            source_unit: m.source_unit.clone(),
            chunks: n.max(0) as u64,
            vec_index,
            session_metadata,
            endpoint: c.endpoint.clone(),
        },
        t,
    ))
}

/// Whether the shard carries all three session-metadata tables
/// (#34290): messages, sessions, session_labels. Best-effort like
/// [`vec_index_verified`]: any probe error reads as absent, and
/// the fan-out's session-filter gate fails loudly at query time
/// for a selected shard without them.
fn session_metadata_present(t: &dyn ShardTransport) -> bool {
    let probe = (|| -> Option<bool> {
        let rows = t
            .pipeline(&[Stmt::new(
                "SELECT COUNT(*) AS n FROM sqlite_master WHERE type = 'table' \
                 AND name IN ('messages', 'sessions', 'session_labels')",
                vec![],
            )])
            .ok()?
            .into_iter()
            .next()?;
        Some(rows.into_iter().next()?.get_i64("n")? == 3)
    })();
    probe.unwrap_or(false)
}

/// Whether the shard carries a *verified* DiskANN index over
/// `vec_table` (#32979): the index (`{vec_table}_idx`) and its
/// shadow table are both registered, and the shadow holds exactly
/// the vector table's row count. Anything else — no index, a
/// half-built shadow (an interrupted build leaves the index
/// registered with an empty shadow, which is how the December
/// monolith build false-succeeded), or any probe error — reads as
/// no index, and the fan-out scans the shard exactly. Discovery
/// never fails over this probe: an unverifiable index is simply
/// not used.
fn vec_index_verified(t: &dyn ShardTransport, vec_table: &str) -> bool {
    let idx = format!("{vec_table}_idx");
    let shadow = format!("{idx}_shadow");
    let probe = (|| -> Option<bool> {
        let rows = t
            .pipeline(&[Stmt::new(
                "SELECT name FROM sqlite_master WHERE name IN (?, ?)",
                vec![Value::text(idx.as_str()), Value::text(shadow.as_str())],
            )])
            .ok()?
            .into_iter()
            .next()?;
        let present: Vec<&str> = rows.iter().filter_map(|r| r.get_text("name")).collect();
        if !present.contains(&idx.as_str()) || !present.contains(&shadow.as_str()) {
            return Some(false);
        }
        let counts = t
            .pipeline(&[
                Stmt::new(format!("SELECT COUNT(*) AS n FROM {vec_table}"), vec![]),
                Stmt::new(format!("SELECT COUNT(*) AS n FROM {shadow}"), vec![]),
            ])
            .ok()?;
        let mut it = counts.into_iter();
        let vtab = it.next()?.into_iter().next()?.get_i64("n")?;
        let sh = it.next()?.into_iter().next()?.get_i64("n")?;
        Some(vtab > 0 && vtab == sh)
    })();
    probe.unwrap_or(false)
}

/// Resolve the shard set: list candidates, drop everything that is
/// not a scan shard or sits above the ceiling / without a
/// credential (without connecting), then read each remaining
/// manifest in parallel.
pub fn discover(
    lister: &dyn ShardLister,
    connector: &dyn ShardConnector,
    opts: &DiscoveryOptions,
) -> Result<ShardSet> {
    if !connector.can_open(opts.ceiling.0) {
        return Err(Error::fatal(format!(
            "shard discovery: ceiling `{}` needs a {}-tier credential ({}); none is available",
            opts.ceiling.0,
            opts.ceiling.0,
            opts.ceiling.0.token_env()
        )));
    }
    let mut rejections = Vec::new();
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    for ep in lister.list()? {
        if !ep.name.starts_with(SHARD_PREFIX) {
            continue;
        }
        let Some((tier, topic, part)) = parse_shard_name(&ep.name) else {
            rejections.push(Rejection {
                name: ep.name,
                reason: "not a scan shard name (content store or unknown)".to_string(),
            });
            continue;
        };
        if !seen.insert(ep.name.clone()) {
            continue;
        }
        if !opts.ceiling.admits(tier) {
            rejections.push(Rejection {
                name: ep.name,
                reason: format!("tier {tier} is above the ceiling {}", opts.ceiling.0),
            });
            continue;
        }
        if !connector.can_open(tier) {
            rejections.push(Rejection {
                name: ep.name,
                reason: format!("no {tier}-tier credential"),
            });
            continue;
        }
        candidates.push(Candidate {
            endpoint: ep,
            tier,
            topic,
            part,
        });
    }
    candidates.sort_by(|a, b| {
        (a.tier.merge_rank(), &a.topic, a.part, &a.endpoint.name).cmp(&(
            b.tier.merge_rank(),
            &b.topic,
            b.part,
            &b.endpoint.name,
        ))
    });

    // #6057 §6.3 visibility gate: physical enumeration above is
    // candidate discovery only. When a committed catalog is pinned,
    // an uncommitted physical shard is refused before probing (an
    // incomplete prepare has no commit record and stays invisible),
    // and a committed shard absent from the listing is reported
    // rather than silently skipped (never serve fewer shards than
    // the committed generation names).
    if let Some(cat) = &opts.catalog {
        let mut gated = Vec::with_capacity(candidates.len());
        for c in candidates {
            if cat.lookup(&c.endpoint.name).is_none() {
                let reason = format!(
                    "not in committed catalog generation {}; physical existence is not a visibility commit",
                    cat.generation
                );
                if opts.lenient {
                    rejections.push(Rejection {
                        name: c.endpoint.name.clone(),
                        reason,
                    });
                } else {
                    return Err(Error::fatal(format!("shard {}: {reason}", c.endpoint.name)));
                }
            } else {
                gated.push(c);
            }
        }
        candidates = gated;
        for entry in &cat.shards {
            if !opts.ceiling.admits(entry.tier) || !connector.can_open(entry.tier) {
                continue;
            }
            let seen = candidates.iter().any(|c| c.endpoint.name == entry.name)
                || rejections.iter().any(|r| r.name == entry.name);
            if !seen {
                let reason = format!(
                    "committed in catalog generation {} but not listed; refusing a fan-out over fewer shards than committed",
                    cat.generation
                );
                if opts.lenient {
                    rejections.push(Rejection {
                        name: entry.name.clone(),
                        reason,
                    });
                } else {
                    return Err(Error::fatal(format!("shard {}: {reason}", entry.name)));
                }
            }
        }
    }

    let probed: Vec<Result<(ShardInfo, Arc<dyn ShardTransport>)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = candidates
            .iter()
            .map(|c| {
                scope.spawn(move || {
                    let entry = opts
                        .catalog
                        .as_ref()
                        .and_then(|cat| cat.lookup(&c.endpoint.name));
                    probe(
                        connector,
                        c,
                        &opts.embedding_model,
                        entry,
                        opts.allow_mixed_models,
                        &opts.vec_table,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(Error::backend("shard probe worker panicked")))
            })
            .collect()
    });

    let mut shards = Vec::new();
    let mut transports = BTreeMap::new();
    for (c, res) in candidates.iter().zip(probed) {
        match res {
            Ok((info, t)) => {
                transports.insert(info.name.clone(), t);
                shards.push(info);
            }
            Err(e) if opts.lenient => rejections.push(Rejection {
                name: c.endpoint.name.clone(),
                reason: e.to_string(),
            }),
            Err(e) => return Err(e),
        }
    }
    Ok(ShardSet {
        shards,
        transports,
        vec_table: opts.vec_table.clone(),
        discovery_ceiling: opts.ceiling,
        rejections,
        catalog: opts.catalog.clone(),
    })
}

/// Org slug the hosted core shards live in (the `turso:` spec's
/// default; override with `turso:<org>`).
pub const DEFAULT_TURSO_ORG: &str = "dezren39";

/// Open the shard set named by a flag/env spec, for a caller whose
/// row-level ceiling is `ceiling`:
///
/// * `dir:<path>` — local `atlas-core-*.db` files (no credentials);
/// * `replica:<path>` — a replica home (#11213 slice 3): local
///   replica files named by the shards they replicate, each
///   validated as a [`crate::turso::ReplicaTarget`] before
///   discovery; a secret-tier replica file fails the open with
///   `REPLICA_SECRET_TIER_REFUSED`, whatever the ceiling;
/// * `turso` / `turso:<org>` — hosted shards: names from the Turso
///   platform API (`TURSO_API_TOKEN`), per-tier read-only tokens from
///   `ATLAS_TURSO_TOKEN_{PUBLIC,INTERNAL,SECRET}`.
///
/// Discovery is opened at the caller's own ceiling, so the default
/// (personal) never lists, connects to, or needs a credential for the
/// secret tier.
pub fn open_from_spec(spec: &str, ceiling: TierCeiling, vec_table: &str) -> Result<Arc<ShardSet>> {
    open_from_spec_with_options(spec, ceiling, vec_table, false)
}

/// [`open_from_spec`] with the mixed-model discovery opt-in
/// (#18634): shards recording a different `embedding_model` are
/// admitted with their identity recorded, for the per-model query
/// path in `shards::scan::fanout_scan_multi`.
pub fn open_from_spec_with_options(
    spec: &str,
    ceiling: TierCeiling,
    vec_table: &str,
    allow_mixed_models: bool,
) -> Result<Arc<ShardSet>> {
    let mut opts = DiscoveryOptions::new(ceiling);
    opts.vec_table = vec_table.to_string();
    opts.allow_mixed_models = allow_mixed_models;
    let set = if let Some(dir) = spec.strip_prefix("dir:") {
        discover(
            &DirLister { dir: dir.into() },
            &StdConnector::local_files(),
            &opts,
        )?
    } else if let Some(dir) = spec.strip_prefix("replica:") {
        discover(
            &ReplicaHomeLister {
                dir: dir.into(),
                org: DEFAULT_TURSO_ORG.to_string(),
            },
            &StdConnector::local_files(),
            &opts,
        )?
    } else if spec == "turso" || spec.starts_with("turso:") {
        let org = spec.strip_prefix("turso:").unwrap_or(DEFAULT_TURSO_ORG);
        discover(
            &TursoApiLister::from_env(org)?,
            &StdConnector {
                creds: TierCredentials::from_env(),
                local_files: false,
            },
            &opts,
        )?
    } else {
        return Err(Error::fatal(format!(
            "shard spec `{spec}` is not `dir:<path>`, `replica:<path>` or `turso[:<org>]`"
        )));
    };
    Ok(Arc::new(set))
}

/// Open the tier content stores named by the same spec a shard set
/// was opened with (#34290): the spec grammar is
/// [`open_from_spec`]'s — `dir:<path>` / `replica:<path>` list a
/// directory's databases, `turso[:<org>]` lists the org's — and the
/// content stores among the listed databases are discovered at
/// `ceiling`. Serve wiring attaches the result wherever it attaches
/// shards, so hydration moves off the wrapped monolith together
/// with the vector branch.
pub fn open_content_stores_from_spec(
    spec: &str,
    ceiling: TierCeiling,
) -> Result<Arc<ContentStores>> {
    let stores = if let Some(dir) = spec.strip_prefix("dir:") {
        discover_content_stores(
            &DirLister { dir: dir.into() },
            &StdConnector::local_files(),
            ceiling,
        )?
    } else if let Some(dir) = spec.strip_prefix("replica:") {
        discover_content_stores(
            &ReplicaHomeLister {
                dir: dir.into(),
                org: DEFAULT_TURSO_ORG.to_string(),
            },
            &StdConnector::local_files(),
            ceiling,
        )?
    } else if spec == "turso" || spec.starts_with("turso:") {
        let org = spec.strip_prefix("turso:").unwrap_or(DEFAULT_TURSO_ORG);
        discover_content_stores(
            &TursoApiLister::from_env(org)?,
            &StdConnector {
                creds: TierCredentials::from_env(),
                local_files: false,
            },
            ceiling,
        )?
    } else {
        return Err(Error::fatal(format!(
            "shard spec `{spec}` is not `dir:<path>`, `replica:<path>` or `turso[:<org>]`"
        )));
    };
    Ok(Arc::new(stores))
}

/// Open the tier keyword stores named by the same spec a shard
/// set was opened with (#34290): the spec grammar is
/// [`open_from_spec`]'s, and the keyword stores among the listed
/// databases are discovered at `ceiling`. Serve wiring attaches
/// the result wherever it attaches shards and content stores, so
/// the keyword branch moves off the wrapped monolith together
/// with the vector branch and hydration.
pub fn open_keyword_stores_from_spec(
    spec: &str,
    ceiling: TierCeiling,
) -> Result<Arc<KeywordStores>> {
    let stores = if let Some(dir) = spec.strip_prefix("dir:") {
        discover_keyword_stores(
            &DirLister { dir: dir.into() },
            &StdConnector::local_files(),
            ceiling,
        )?
    } else if let Some(dir) = spec.strip_prefix("replica:") {
        discover_keyword_stores(
            &ReplicaHomeLister {
                dir: dir.into(),
                org: DEFAULT_TURSO_ORG.to_string(),
            },
            &StdConnector::local_files(),
            ceiling,
        )?
    } else if spec == "turso" || spec.starts_with("turso:") {
        let org = spec.strip_prefix("turso:").unwrap_or(DEFAULT_TURSO_ORG);
        discover_keyword_stores(
            &TursoApiLister::from_env(org)?,
            &StdConnector {
                creds: TierCredentials::from_env(),
                local_files: false,
            },
            ceiling,
        )?
    } else {
        return Err(Error::fatal(format!(
            "shard spec `{spec}` is not `dir:<path>`, `replica:<path>` or `turso[:<org>]`"
        )));
    };
    Ok(Arc::new(stores))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shard_names_parse() {
        assert_eq!(
            parse_shard_name("atlas-core-internal-work-engineering-01"),
            Some((Tier::Internal, "work-engineering".to_string(), 1))
        );
        assert_eq!(
            parse_shard_name("atlas-core-secret-main-01"),
            Some((Tier::Secret, "main".to_string(), 1))
        );
        assert_eq!(
            parse_shard_name("atlas-core-internal-misc-12"),
            Some((Tier::Internal, "misc".to_string(), 12))
        );
        for bad in [
            "atlas-core-internal-content",
            "atlas-core-secret-content",
            "atlas-core-bogus-media-01",
            "atlas-core-internal-media",
            "atlas-core-internal-media-1",
            "atlas-core-internal--01",
            "atlas",
            "atlas-ask-ledger",
        ] {
            assert_eq!(parse_shard_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn ceiling_ladder_mapping() {
        let c = |s| TierCeiling::from_sensitivity(Sensitivity::from_name(s).unwrap());
        assert_eq!(c("shareable"), TierCeiling(Tier::Public));
        assert_eq!(c("personal"), TierCeiling(Tier::Internal));
        assert_eq!(c("local-only"), TierCeiling(Tier::Internal));
        assert_eq!(c("secret-bearing"), TierCeiling(Tier::Secret));
        assert!(c("personal").admits(Tier::Public));
        assert!(c("personal").admits(Tier::Internal));
        assert!(!c("personal").admits(Tier::Secret));
        assert!(!c("shareable").admits(Tier::Internal));
        assert!(c("secret-bearing").admits(Tier::Secret));
    }

    #[test]
    fn database_list_shape() {
        let body = json!({"databases": [
            {"Name": "atlas", "Hostname": "atlas-o.turso.io"},
            {"Name": "atlas-core-internal-media-01", "Hostname": "atlas-core-internal-media-01-o.turso.io"},
            {"Name": "atlas-core-secret-content", "Hostname": "atlas-core-secret-content-o.turso.io"},
        ]});
        let eps = parse_database_list(&body);
        assert_eq!(
            eps.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["atlas-core-internal-media-01", "atlas-core-secret-content"]
        );
        assert_eq!(
            eps[0].location,
            ShardLocation::Turso {
                host: "atlas-core-internal-media-01-o.turso.io".into()
            }
        );
        assert!(parse_database_list(&json!({})).is_empty());
    }

    #[test]
    fn credentials_debug_hides_tokens() {
        let c = TierCredentials::new().with(Tier::Internal, "s3cr3t-value");
        let shown = format!("{c:?}");
        assert!(!shown.contains("s3cr3t-value"));
        assert!(shown.contains("Internal"));
        assert!(c.has(Tier::Internal) && !c.has(Tier::Secret));
    }
}
