//! Runtime host dispatch for `WANTS_PROTOCOL.md` §6.2 extension capabilities:
//! `graph.query`, `hints.suggest`, `activity.recent`, and `search.atlas`.
//!
//! Every handler reads from genuine host backends (`id-store::GraphIndex` and
//! `app_graph_sync`, host-recorded cache entries, cross-device activity logs,
//! and an optional [`AtlasSearchBackend`]). Optional backends that are absent
//! or empty degrade honestly to empty results — never fabricated items. Every
//! returned item is filtered through the caller's [`GraphReadPolicy`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use id_caps::world_caps::CapError;
use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_store::app_graph_sync::{
    FlagshipApp, app_graph_id, cross_app_vault_bookmark_join, cross_app_vault_issue_join,
    cross_app_vault_page_join, legacy_obsidian_graph_id, query_cross_app_links,
};
use id_store::graph_index::{GraphIndex, IndexError, Pattern};
use serde_json::{Value, json};

/// Default filename for a durable world's local [`GraphIndex`] redb file.
pub const WORLD_GRAPH_INDEX_FILE: &str = "graph-index.redb";

/// Default bounded page/result limit for graph, hint, activity, and search requests.
pub const DEFAULT_HOST_LIMIT: usize = 16;

/// Hard maximum result limit returned in one host response event.
pub const MAX_HOST_LIMIT: usize = 64;

/// Maximum pages (of [`id_store::graph_index::ROW_CEILING`] triples) scanned per
/// app graph during one [`GraphIndexAtlasBackend`] query.
const ATLAS_MAX_PAGES_PER_APP: usize = 4;

/// Maximum character length of a generated Atlas search snippet.
const ATLAS_SNIPPET_MAX_CHARS: usize = 180;

/// Returns all [`LogicalGraphId`]s to scan for `(app, namespace)`, including
/// [`legacy_obsidian_graph_id`] for [`FlagshipApp::Vault`] so pre-rename
/// on-disk `redb` indexes remain readable when policy permits.
fn graph_ids_for_app(app: FlagshipApp, namespace: &str) -> Vec<LogicalGraphId> {
    let mut ids = vec![app_graph_id(app, namespace)];
    if app == FlagshipApp::Vault {
        ids.push(legacy_obsidian_graph_id(namespace));
    }
    ids
}

/// A host-recorded cached object entry accessed by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedHintEntry {
    /// Canonical cross-app reference (e.g. `"issue:ID-42"`, `"page:home"`, `"note:arch"`).
    pub ref_id: String,
    /// Human-readable label shown in auto-hint popups.
    pub label: String,
    /// Optional short detail/status string.
    pub detail: Option<String>,
    /// Last access timestamp in milliseconds since epoch.
    pub accessed_ms: u64,
    /// Owning logical graph used for [`GraphReadPolicy`] filtering.
    pub graph: Option<LogicalGraphId>,
}

/// A persisted/recorded cross-device activity entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityEntry {
    /// Event timestamp in milliseconds since epoch.
    pub ts_ms: u64,
    /// Source app slug (e.g. `"vault"`, `"issue-board"`, `"workspace-pages"`).
    pub app: String,
    /// Canonical cross-app reference touched by this event.
    pub ref_id: String,
    /// Originating device identifier, if known.
    pub device: Option<String>,
    /// Short summary line describing the activity.
    pub summary: String,
    /// Owning logical graph used for [`GraphReadPolicy`] filtering.
    pub graph: Option<LogicalGraphId>,
}

/// One search hit returned by an attached [`AtlasSearchBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasSearchHit {
    /// Canonical cross-app reference.
    pub ref_id: String,
    /// Document/node title.
    pub title: String,
    /// Short matching snippet.
    pub snippet: String,
    /// Index unit or source name.
    pub source: String,
    /// Owning logical graph used for [`GraphReadPolicy`] filtering.
    pub graph: Option<LogicalGraphId>,
}

/// Pluggable Atlas Search backend. Hosts with no attached index pass `None`,
/// causing `search.atlas` to return `{"hits":[],"available":false}`.
pub trait AtlasSearchBackend {
    /// Execute a bounded query against the backing index.
    fn search(&self, query: &str, unit: Option<&str>, limit: usize) -> Vec<AtlasSearchHit>;
}

/// Concrete [`AtlasSearchBackend`] backed directly by an [`id_store::graph_index::GraphIndex`].
///
/// Scans flagship app graphs for `self.namespace`, groups triples by subject,
/// scores case-insensitive full-query and token matches across searchable fields,
/// and returns bounded ranked hits annotated with `graph: Some(gid)` so callers
/// (e.g. [`GraphHostServices::handle_search_atlas`]) enforce [`GraphReadPolicy`].
pub struct GraphIndexAtlasBackend {
    index: Arc<GraphIndex>,
    namespace: String,
}

impl GraphIndexAtlasBackend {
    /// Create a new [`GraphIndexAtlasBackend`] scanning `index` within `namespace`.
    pub fn new(index: Arc<GraphIndex>, namespace: impl Into<String>) -> Self {
        Self {
            index,
            namespace: namespace.into(),
        }
    }

    fn format_field_value(value: Value) -> String {
        match value {
            Value::String(s) => s,
            Value::Array(items) => items
                .into_iter()
                .map(Self::format_field_value)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }

    fn truncate_snippet(raw: &str) -> String {
        let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.chars().count() <= ATLAS_SNIPPET_MAX_CHARS {
            return collapsed;
        }
        let mut out: String = collapsed.chars().take(ATLAS_SNIPPET_MAX_CHARS).collect();
        out.push_str("...");
        out
    }
}

impl AtlasSearchBackend for GraphIndexAtlasBackend {
    fn search(&self, query: &str, unit: Option<&str>, limit: usize) -> Vec<AtlasSearchHit> {
        let bounded_limit = limit.clamp(1, MAX_HOST_LIMIT);
        let q_norm = query.trim().to_lowercase();
        let tokens: Vec<&str> = q_norm.split_whitespace().collect();

        let apps: Vec<FlagshipApp> = match unit.map(str::trim) {
            None | Some("") | Some("all") | Some("any") => FlagshipApp::ALL.to_vec(),
            Some(slug) => match GraphHostServices::app_from_slug(slug) {
                Some(app) => vec![app],
                None => return Vec::new(),
            },
        };

        let mut scored: Vec<(usize, AtlasSearchHit)> = Vec::new();
        for app in apps {
            for gid in graph_ids_for_app(app, &self.namespace) {
                let pattern = Pattern {
                    graph: *gid.as_bytes(),
                    subject: None,
                    predicate: None,
                    object: None,
                };

            let mut docs: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
            let mut cursor = None;
            for _ in 0..ATLAS_MAX_PAGES_PER_APP {
                let Ok(page) =
                    self.index
                        .scan(&pattern, cursor.as_ref(), id_store::graph_index::ROW_CEILING)
                else {
                    break;
                };
                for triple in page.rows {
                    let subj = String::from_utf8_lossy(&triple.subject).into_owned();
                    let pred = String::from_utf8_lossy(&triple.predicate).into_owned();
                    if !matches!(
                        pred.as_str(),
                        "title"
                            | "label"
                            | "detail"
                            | "body"
                            | "text"
                            | "description"
                            | "summary"
                            | "tags"
                            | "status"
                    ) {
                        continue;
                    }
                    let val_str = Self::format_field_value(GraphHostServices::bytes_to_json_value(
                        &triple.object,
                    ));
                    if val_str.trim().is_empty() {
                        continue;
                    }
                    docs.entry(subj)
                        .or_default()
                        .entry(pred)
                        .or_default()
                        .push(val_str);
                }
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }

            for (subj, fields) in docs {
                let ref_id = GraphHostServices::ref_from_subject(&subj).unwrap_or_else(|| subj.clone());
                let title = fields
                    .get("title")
                    .or_else(|| fields.get("label"))
                    .and_then(|v| v.first())
                    .cloned()
                    .unwrap_or_else(|| ref_id.clone());

                let mut haystack_parts: Vec<&str> = Vec::new();
                haystack_parts.push(ref_id.as_str());
                haystack_parts.push(title.as_str());
                for key in [
                    "label",
                    "detail",
                    "body",
                    "text",
                    "description",
                    "summary",
                    "tags",
                    "status",
                ] {
                    if let Some(vals) = fields.get(key) {
                        for v in vals {
                            haystack_parts.push(v.as_str());
                        }
                    }
                }
                let title_lc = title.to_lowercase();
                let ref_lc = ref_id.to_lowercase();
                let haystack_lc = haystack_parts.join(" ").to_lowercase();

                let score = if q_norm.is_empty() {
                    1
                } else {
                    let mut s = 0usize;
                    if title_lc.contains(&q_norm) {
                        s += 100;
                    }
                    if ref_lc.contains(&q_norm) {
                        s += 80;
                    }
                    if haystack_lc.contains(&q_norm) {
                        s += 50;
                    }
                    for tok in &tokens {
                        if title_lc.contains(tok) {
                            s += 20;
                        }
                        if ref_lc.contains(tok) {
                            s += 15;
                        }
                        if haystack_lc.contains(tok) {
                            s += 8;
                        }
                    }
                    s
                };

                if score == 0 {
                    continue;
                }

                let snippet = [
                    "summary",
                    "description",
                    "detail",
                    "body",
                    "text",
                    "status",
                    "tags",
                ]
                    .into_iter()
                    .find_map(|key| {
                        fields
                            .get(key)
                            .map(|vals| vals.join(" "))
                            .filter(|v| !v.trim().is_empty())
                    })
                    .map(|raw| Self::truncate_snippet(&raw))
                    .unwrap_or_else(|| app.as_str().to_owned());

                scored.push((
                    score,
                    AtlasSearchHit {
                        ref_id,
                        title,
                        snippet,
                        source: app.as_str().to_owned(),
                        graph: Some(gid),
                    },
                ));
            }
            }
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.ref_id.cmp(&b.1.ref_id)));
        scored
            .into_iter()
            .take(bounded_limit)
            .map(|(_, hit)| hit)
            .collect()
    }
}

/// Namespace-scoped [`GraphReadPolicy`] admitting all [`FlagshipApp::ALL`]
/// graphs derived for a single world namespace and failing closed for every
/// graph outside that namespace.
#[derive(Debug, Clone)]
pub struct WorldNamespaceReadPolicy {
    namespace: String,
    allowed_graphs: BTreeSet<[u8; 32]>,
}

impl WorldNamespaceReadPolicy {
    /// Construct a read policy permitting all [`FlagshipApp::ALL`] graphs
    /// (plus [`legacy_obsidian_graph_id`] for pre-rename Vault indexes) for
    /// `namespace` and denying any logical graph outside that set.
    #[must_use]
    pub fn new(namespace: impl Into<String>) -> Self {
        let namespace = namespace.into();
        let mut allowed_graphs: BTreeSet<[u8; 32]> = FlagshipApp::ALL
            .into_iter()
            .map(|app| *app_graph_id(app, &namespace).as_bytes())
            .collect();
        allowed_graphs.insert(*legacy_obsidian_graph_id(&namespace).as_bytes());
        Self {
            namespace,
            allowed_graphs,
        }
    }

    /// World namespace admitted by this policy.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }
}

impl GraphReadPolicy for WorldNamespaceReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed_graphs.contains(graph.as_bytes())
    }
}

/// Host-installed owned backing state for `WANTS_PROTOCOL.md` §6.2 requests
/// (`graph.query`, `hints.suggest`, `activity.recent`, `search.atlas`).
///
/// Mirrors [`GraphHostServices`] using owned/`Arc` handles so a world actor can
/// borrow it synchronously and hosts can attach it dynamically via
/// `WorldHandle::attach_graph_services`.
pub struct OwnedGraphHostServices {
    /// Live indexed triples for authorized flagship apps.
    pub index: Arc<GraphIndex>,
    /// Read-authority filter applied to every graph scan, join, hint, activity, and search hit.
    pub policy: Arc<dyn GraphReadPolicy + Send + Sync>,
    /// Active namespace passed to [`app_graph_id`].
    pub namespace: String,
    /// Host cache of recently accessed objects/records.
    pub cached: Vec<CachedHintEntry>,
    /// Recorded cross-device activity entries.
    pub activity: Vec<ActivityEntry>,
    /// Optional Atlas Search backend (`None` degrades cleanly to empty + `available: false`).
    pub atlas: Option<Arc<dyn AtlasSearchBackend + Send + Sync>>,
}

impl fmt::Debug for OwnedGraphHostServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnedGraphHostServices")
            .field("namespace", &self.namespace)
            .field("cached_len", &self.cached.len())
            .field("activity_len", &self.activity.len())
            .field("atlas_attached", &self.atlas.is_some())
            .finish_non_exhaustive()
    }
}

impl OwnedGraphHostServices {
    /// Construct [`OwnedGraphHostServices`] with a [`GraphIndexAtlasBackend`]
    /// mounted over `index` and `namespace`.
    pub fn with_graph_index_atlas(
        index: Arc<GraphIndex>,
        policy: Arc<dyn GraphReadPolicy + Send + Sync>,
        namespace: impl Into<String>,
        cached: Vec<CachedHintEntry>,
        activity: Vec<ActivityEntry>,
    ) -> Self {
        let namespace = namespace.into();
        let atlas = Arc::new(GraphIndexAtlasBackend::new(
            Arc::clone(&index),
            namespace.clone(),
        ));
        Self {
            index,
            policy,
            namespace,
            cached,
            activity,
            atlas: Some(atlas),
        }
    }

    /// Construct durable [`OwnedGraphHostServices`] rooted at `dir` for
    /// `namespace`, opening or initializing `dir.join(WORLD_GRAPH_INDEX_FILE)`
    /// under [`WorldNamespaceReadPolicy`] with [`GraphIndexAtlasBackend`].
    ///
    /// # Errors
    ///
    /// Returns [`IndexError`] if the redb index file cannot be opened or
    /// initialized.
    pub fn for_world_dir(
        dir: impl AsRef<Path>,
        namespace: impl Into<String>,
    ) -> Result<Self, IndexError> {
        let namespace = namespace.into();
        let index_path = dir.as_ref().join(WORLD_GRAPH_INDEX_FILE);
        let index = Arc::new(GraphIndex::open_or_init(&index_path)?);
        let policy = Arc::new(WorldNamespaceReadPolicy::new(namespace.clone()));
        Ok(Self::with_graph_index_atlas(
            index,
            policy,
            namespace,
            Vec::new(),
            Vec::new(),
        ))
    }

    /// Construct ephemeral in-memory [`OwnedGraphHostServices`] for
    /// `namespace`, backed by [`GraphIndex::open_in_memory`],
    /// [`WorldNamespaceReadPolicy`], and [`GraphIndexAtlasBackend`].
    ///
    /// # Errors
    ///
    /// Returns [`IndexError`] if the in-memory graph index cannot be
    /// initialized.
    pub fn for_ephemeral_world(namespace: impl Into<String>) -> Result<Self, IndexError> {
        let namespace = namespace.into();
        let index = Arc::new(GraphIndex::open_in_memory()?);
        let policy = Arc::new(WorldNamespaceReadPolicy::new(namespace.clone()));
        Ok(Self::with_graph_index_atlas(
            index,
            policy,
            namespace,
            Vec::new(),
            Vec::new(),
        ))
    }
}

/// Host services backing `graph.query`, `hints.suggest`, `activity.recent`,
/// and `search.atlas` requests for one caller/policy context.
pub struct GraphHostServices<'a> {
    /// Live indexed triples for authorized flagship apps.
    pub index: &'a GraphIndex,
    /// Read-authority filter applied to every graph scan, join, hint, activity, and search hit.
    pub policy: &'a dyn GraphReadPolicy,
    /// Active namespace passed to [`app_graph_id`].
    pub namespace: &'a str,
    /// Host cache of recently accessed objects/records.
    pub cached: &'a [CachedHintEntry],
    /// Recorded cross-device activity entries.
    pub activity: &'a [ActivityEntry],
    /// Optional Atlas Search backend (`None` degrades cleanly to empty + `available: false`).
    pub atlas: Option<&'a dyn AtlasSearchBackend>,
}

impl GraphHostServices<'_> {
    fn may_read_opt(&self, graph: Option<LogicalGraphId>) -> bool {
        match graph {
            Some(gid) => self.policy.may_read(&gid),
            // Items without an owning graph ID are denied by default so
            // missing classification cannot leak private entries.
            None => false,
        }
    }

    fn bound_limit(args: &Value, default_limit: usize) -> Result<usize, CapError> {
        match args.get("limit") {
            None | Some(Value::Null) => Ok(default_limit.min(MAX_HOST_LIMIT)),
            Some(v) => {
                let n = v.as_u64().ok_or_else(CapError::bad_args)?;
                Ok((n as usize).clamp(1, MAX_HOST_LIMIT))
            }
        }
    }

    fn decode_hex_cursor(args: &Value) -> Result<Option<Vec<u8>>, CapError> {
        let Some(raw) = args.get("after") else {
            return Ok(None);
        };
        if raw.is_null() {
            return Ok(None);
        }
        let s = raw.as_str().ok_or_else(CapError::bad_args)?;
        if s.len() % 2 != 0 {
            return Err(CapError::bad_args_with("invalid_cursor"));
        }
        let mut out = Vec::with_capacity(s.len() / 2);
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let pair = std::str::from_utf8(&bytes[i..i + 2])
                .map_err(|_| CapError::bad_args_with("invalid_cursor"))?;
            let b = u8::from_str_radix(pair, 16)
                .map_err(|_| CapError::bad_args_with("invalid_cursor"))?;
            out.push(b);
            i += 2;
        }
        Ok(Some(out))
    }

    fn encode_hex_cursor(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    }

    fn bytes_to_json_value(bytes: &[u8]) -> Value {
        if let Ok(text) = std::str::from_utf8(bytes) {
            if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                return parsed;
            }
            return Value::String(text.to_owned());
        }
        Value::String(Self::encode_hex_cursor(bytes))
    }

    fn app_from_slug(slug: &str) -> Option<FlagshipApp> {
        match slug {
            "checklist" => Some(FlagshipApp::Checklist),
            "vault" | "obsidian" => Some(FlagshipApp::Vault),
            "notebook" => Some(FlagshipApp::Notebook),
            "bookmarks" => Some(FlagshipApp::Bookmarks),
            "issue-board" | "jira" => Some(FlagshipApp::Issues),
            "workspace-pages" | "notion" => Some(FlagshipApp::Workspace),
            _ => None,
        }
    }

    fn ref_from_subject(subject: &str) -> Option<String> {
        for (prefix, kind) in [
            ("id.issue-board/v1:issue:", "issue"),
            ("id.jira/v1:issue:", "issue"),
            ("id.workspace-pages/v1:page:", "page"),
            ("id.notion/v1:page:", "page"),
            ("id.vault/v1:note:", "note"),
            ("id.obsidian/v1:note:", "note"),
            ("id.bookmarks/v1:bookmark:", "bookmark"),
            ("id.checklist/v1:item:", "item"),
            ("id.notebook/v1:cell:", "cell"),
        ] {
            if let Some(id) = subject.strip_prefix(prefix) {
                return Some(format!("{kind}:{id}"));
            }
        }
        None
    }

    fn kind_matches(ref_id: &str, kind: Option<&str>) -> bool {
        match kind {
            None | Some("") | Some("any") => true,
            Some(k) => ref_id
                .split_once(':')
                .is_some_and(|(ref_kind, _)| ref_kind == k),
        }
    }

    /// Execute `graph.query` against [`GraphIndex`] and `app_graph_sync` joins
    /// under `self.policy`.
    ///
    /// Supports two forms:
    /// - Cross-app join: `{"join":"vault_issue"|"vault_page"|"vault_bookmark","namespace"?:str,"after"?:hex,"limit"?:u64}`
    /// - Pattern scan: `{"app"?:str,"subject"?:str,"predicate"?:str,"limit"?:u64}`
    ///
    /// # Errors
    /// Returns [`CapError`] on malformed arguments or query failure.
    pub fn handle_graph_query(&self, args: &Value) -> Result<Value, CapError> {
        if !args.is_object() {
            return Err(CapError::bad_args_with("args_must_be_object"));
        }
        let limit = Self::bound_limit(args, DEFAULT_HOST_LIMIT)?;
        let ns = args
            .get("namespace")
            .and_then(Value::as_str)
            .unwrap_or(self.namespace);

        if let Some(join_name) = args.get("join") {
            let join_kind = join_name.as_str().ok_or_else(CapError::bad_args)?;
            let clauses = match join_kind {
                "vault_issue" => {
                    let vault = app_graph_id(FlagshipApp::Vault, ns);
                    let issues = app_graph_id(FlagshipApp::Issues, ns);
                    cross_app_vault_issue_join(vault, issues)
                }
                "vault_page" => {
                    let vault = app_graph_id(FlagshipApp::Vault, ns);
                    let pages = app_graph_id(FlagshipApp::Workspace, ns);
                    cross_app_vault_page_join(vault, pages)
                }
                "vault_bookmark" => {
                    let vault = app_graph_id(FlagshipApp::Vault, ns);
                    let bookmarks = app_graph_id(FlagshipApp::Bookmarks, ns);
                    cross_app_vault_bookmark_join(vault, bookmarks)
                }
                _ => return Err(CapError::bad_args_with("unknown_join")),
            };
            let after = Self::decode_hex_cursor(args)?;
            let page = query_cross_app_links(
                self.index,
                self.policy,
                clauses,
                after.as_deref(),
                limit,
            )
            .map_err(|_| CapError::failed_with("graph_query_failed"))?;

            let rows: Vec<Value> = page
                .rows
                .into_iter()
                .map(|binding| {
                    let mut map = serde_json::Map::new();
                    for (k, v) in binding {
                        map.insert(k, Self::bytes_to_json_value(&v));
                    }
                    Value::Object(map)
                })
                .collect();
            let next_cursor = page.next_cursor.as_deref().map(Self::encode_hex_cursor);
            let truncated = next_cursor.is_some();
            return Ok(json!({
                "rows": rows,
                "next_cursor": next_cursor,
                "truncated": truncated,
            }));
        }

        let app_filter = match args.get("app") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let slug = v.as_str().ok_or_else(CapError::bad_args)?;
                Some(Self::app_from_slug(slug).ok_or_else(|| CapError::bad_args_with("unknown_app"))?)
            }
        };
        let subject_filter = args.get("subject").and_then(Value::as_str);
        let predicate_filter = args.get("predicate").and_then(Value::as_str);

        let apps: Vec<FlagshipApp> = match app_filter {
            Some(a) => vec![a],
            None => FlagshipApp::ALL.to_vec(),
        };

        let mut rows = Vec::new();
        let mut truncated = false;
        'apps: for app in apps {
            for gid in graph_ids_for_app(app, ns) {
                if !self.policy.may_read(&gid) {
                    continue;
                }
                let pattern = Pattern {
                    graph: *gid.as_bytes(),
                    subject: subject_filter.map(|s| s.as_bytes().to_vec()),
                    predicate: predicate_filter.map(|p| p.as_bytes().to_vec()),
                    object: None,
                };
                let remaining = limit.saturating_sub(rows.len());
                if remaining == 0 {
                    truncated = true;
                    break 'apps;
                }
                let page = self
                    .index
                    .scan(&pattern, None, remaining)
                    .map_err(|_| CapError::failed_with("graph_scan_failed"))?;
                if page.next.is_some() {
                    truncated = true;
                }
                for item in page.rows {
                    rows.push(json!({
                        "app": app.as_str(),
                        "subject": String::from_utf8_lossy(&item.subject),
                        "predicate": String::from_utf8_lossy(&item.predicate),
                        "object": Self::bytes_to_json_value(&item.object),
                    }));
                }
            }
        }

        Ok(json!({
            "rows": rows,
            "next_cursor": Value::Null,
            "truncated": truncated,
        }))
    }

    /// Execute `hints.suggest`, combining genuine results from:
    /// 1. Cached accessed objects (`self.cached`)
    /// 2. Cross-device activity logs (`self.activity`)
    /// 3. Attached Atlas Search backend (`self.atlas`, empty when absent)
    /// 4. Authorized `GraphIndex` nodes/refs (`self.index`)
    ///
    /// Deduplicates by canonical `ref` and enforces [`GraphReadPolicy`] on every item.
    ///
    /// # Errors
    /// Returns [`CapError`] on malformed arguments.
    pub fn handle_hints_suggest(&self, args: &Value) -> Result<Value, CapError> {
        if !args.is_object() {
            return Err(CapError::bad_args_with("args_must_be_object"));
        }
        let prefix = args
            .get("prefix")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let kind = args.get("kind").and_then(Value::as_str);
        let limit = Self::bound_limit(args, 12)?;

        let mut seen = BTreeSet::new();
        let mut hints = Vec::new();

        // 1. Cached accessed records (newest first).
        let mut cached_sorted: Vec<&CachedHintEntry> = self
            .cached
            .iter()
            .filter(|e| self.may_read_opt(e.graph))
            .collect();
        cached_sorted.sort_by(|a, b| b.accessed_ms.cmp(&a.accessed_ms));
        for entry in cached_sorted {
            if hints.len() >= limit {
                break;
            }
            if !Self::kind_matches(&entry.ref_id, kind) {
                continue;
            }
            let hay_ref = entry.ref_id.to_lowercase();
            let hay_lbl = entry.label.to_lowercase();
            if !prefix.is_empty() && !hay_ref.contains(&prefix) && !hay_lbl.contains(&prefix) {
                continue;
            }
            if seen.insert(entry.ref_id.clone()) {
                let mut obj = json!({
                    "ref": entry.ref_id,
                    "label": entry.label,
                    "source": "cache",
                });
                if let Some(d) = &entry.detail {
                    obj["detail"] = Value::String(d.clone());
                }
                hints.push(obj);
            }
        }

        // 2. Cross-device activity logs (newest first).
        let mut activity_sorted: Vec<&ActivityEntry> = self
            .activity
            .iter()
            .filter(|e| self.may_read_opt(e.graph))
            .collect();
        activity_sorted.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms));
        for entry in activity_sorted {
            if hints.len() >= limit {
                break;
            }
            if !Self::kind_matches(&entry.ref_id, kind) {
                continue;
            }
            let hay_ref = entry.ref_id.to_lowercase();
            let hay_sum = entry.summary.to_lowercase();
            if !prefix.is_empty() && !hay_ref.contains(&prefix) && !hay_sum.contains(&prefix) {
                continue;
            }
            if seen.insert(entry.ref_id.clone()) {
                let mut obj = json!({
                    "ref": entry.ref_id,
                    "label": entry.summary,
                    "source": "activity",
                });
                if let Some(dev) = &entry.device {
                    obj["detail"] = Value::String(format!("{} · {dev}", entry.app));
                } else {
                    obj["detail"] = Value::String(entry.app.clone());
                }
                hints.push(obj);
            }
        }

        // 3. Atlas Search backend (when attached).
        if hints.len() < limit
            && let Some(backend) = self.atlas
        {
            let hits = backend.search(&prefix, None, limit);
            for hit in hits {
                if hints.len() >= limit {
                    break;
                }
                if !self.may_read_opt(hit.graph) || !Self::kind_matches(&hit.ref_id, kind) {
                    continue;
                }
                if seen.insert(hit.ref_id.clone()) {
                    hints.push(json!({
                        "ref": hit.ref_id,
                        "label": hit.title,
                        "source": "atlas",
                        "detail": hit.snippet,
                    }));
                }
            }
        }

        // 4. Authorized GraphIndex subjects across flagship apps.
        if hints.len() < limit {
            for app in FlagshipApp::ALL {
                if hints.len() >= limit {
                    break;
                }
                for gid in graph_ids_for_app(app, self.namespace) {
                    if hints.len() >= limit {
                        break;
                    }
                    if !self.policy.may_read(&gid) {
                        continue;
                    }
                    let pattern = Pattern {
                        graph: *gid.as_bytes(),
                        subject: None,
                        predicate: None,
                        object: None,
                    };
                    if let Ok(page) = self.index.scan(&pattern, None, limit.saturating_mul(4)) {
                    let mut titles: BTreeMap<String, String> = BTreeMap::new();
                    let mut refs: BTreeSet<String> = BTreeSet::new();
                    for triple in page.rows {
                        let subj = String::from_utf8_lossy(&triple.subject);
                        let Some(ref_id) = Self::ref_from_subject(&subj) else {
                            continue;
                        };
                        let pred = String::from_utf8_lossy(&triple.predicate);
                        if pred == "title"
                            && let Value::String(t) = Self::bytes_to_json_value(&triple.object)
                        {
                            titles.insert(ref_id.clone(), t);
                        }
                        refs.insert(ref_id);
                    }
                    for ref_id in refs {
                        if hints.len() >= limit {
                            break;
                        }
                        if !Self::kind_matches(&ref_id, kind) {
                            continue;
                        }
                        let label = titles.get(&ref_id).cloned().unwrap_or_else(|| ref_id.clone());
                        let hay_ref = ref_id.to_lowercase();
                        let hay_lbl = label.to_lowercase();
                        if !prefix.is_empty()
                            && !hay_ref.contains(&prefix)
                            && !hay_lbl.contains(&prefix)
                        {
                            continue;
                        }
                        if seen.insert(ref_id.clone()) {
                            let source = if matches!(app, FlagshipApp::Issues) {
                                "board"
                            } else {
                                "graph"
                            };
                            hints.push(json!({
                                "ref": ref_id,
                                "label": label,
                                "source": source,
                                "detail": app.as_str(),
                            }));
                        }
                    }
                }
                }
            }
        }

        Ok(json!({ "hints": hints }))
    }

    /// Execute `activity.recent` over recorded cross-device activity entries,
    /// filtered by `self.policy`, optional `since_ms`, and optional `app`.
    ///
    /// # Errors
    /// Returns [`CapError`] on malformed arguments.
    pub fn handle_activity_recent(&self, args: &Value) -> Result<Value, CapError> {
        if !args.is_object() {
            return Err(CapError::bad_args_with("args_must_be_object"));
        }
        let limit = Self::bound_limit(args, DEFAULT_HOST_LIMIT)?;
        let since_ms = match args.get("since_ms") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().ok_or_else(CapError::bad_args)?,
        };
        let app_filter = args.get("app").and_then(Value::as_str);

        let mut entries: Vec<&ActivityEntry> = self
            .activity
            .iter()
            .filter(|e| self.may_read_opt(e.graph))
            .filter(|e| e.ts_ms >= since_ms)
            .filter(|e| app_filter.is_none_or(|a| e.app == a))
            .collect();
        entries.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms));

        let events: Vec<Value> = entries
            .into_iter()
            .take(limit)
            .map(|e| {
                let mut obj = json!({
                    "ts_ms": e.ts_ms,
                    "app": e.app,
                    "ref": e.ref_id,
                    "summary": e.summary,
                });
                if let Some(dev) = &e.device {
                    obj["device"] = Value::String(dev.clone());
                }
                obj
            })
            .collect();

        Ok(json!({ "events": events }))
    }

    /// Execute `search.atlas` against the attached [`AtlasSearchBackend`].
    /// Gracefully returns `{"hits":[],"available":false}` when no index exists.
    ///
    /// # Errors
    /// Returns [`CapError`] on malformed arguments.
    pub fn handle_search_atlas(&self, args: &Value) -> Result<Value, CapError> {
        if !args.is_object() {
            return Err(CapError::bad_args_with("args_must_be_object"));
        }
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .ok_or_else(|| CapError::bad_args_with("missing_query"))?;
        let limit = Self::bound_limit(args, DEFAULT_HOST_LIMIT)?;
        let unit = args.get("unit").and_then(Value::as_str);

        let Some(backend) = self.atlas else {
            return Ok(json!({
                "hits": [],
                "available": false,
            }));
        };

        let hits: Vec<Value> = backend
            .search(query, unit, limit)
            .into_iter()
            .filter(|h| self.may_read_opt(h.graph))
            .take(limit)
            .map(|h| {
                json!({
                    "ref": h.ref_id,
                    "title": h.title,
                    "snippet": h.snippet,
                    "source": h.source,
                })
            })
            .collect();

        Ok(json!({
            "hits": hits,
            "available": true,
        }))
    }
}

/// Capability-gated host dispatcher for `graph.query`, `hints.suggest`,
/// `activity.recent`, and `search.atlas`.
///
/// # Errors
/// - Unknown capability name -> [`CapError::unknown`]
/// - Caller lacks grant -> [`CapError::denied`]
/// - Invalid request args -> [`CapError::bad_args`]
pub fn dispatch_host_graph_request(
    cap: &str,
    args: &Value,
    granted: &BTreeSet<String>,
    services: &GraphHostServices<'_>,
) -> Result<Value, CapError> {
    match cap {
        "graph.query" | "hints.suggest" | "activity.recent" | "search.atlas" => {}
        _ => return Err(CapError::unknown()),
    }
    if !granted.contains(cap) && !granted.contains("*") {
        return Err(CapError::denied());
    }
    match cap {
        "graph.query" => services.handle_graph_query(args),
        "hints.suggest" => services.handle_hints_suggest(args),
        "activity.recent" => services.handle_activity_recent(args),
        "search.atlas" => services.handle_search_atlas(args),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::collections::BTreeSet;

    use id_core::graph::query::GraphReadPolicy;
    use id_core::signed_envelope::LogicalGraphId;
    use id_store::app_graph_sync::{
        FlagshipApp, ReplicaSnapshot, app_graph_id, apply_reconciled_to_index_and_bridge,
        parse_app_graph_records, reconcile_app_snapshots,
    };
    use id_store::graph_index::GraphIndex;
    use id_store::graph_live_sub::GraphLiveSubBridge;
    use serde_json::json;

    use super::*;

    struct AllowSet(BTreeSet<[u8; 32]>);
    impl GraphReadPolicy for AllowSet {
        fn may_read(&self, graph: &LogicalGraphId) -> bool {
            self.0.contains(graph.as_bytes())
        }
    }

    struct StubAtlas(Vec<AtlasSearchHit>);
    impl AtlasSearchBackend for StubAtlas {
        fn search(&self, query: &str, _unit: Option<&str>, limit: usize) -> Vec<AtlasSearchHit> {
            let q = query.to_lowercase();
            self.0
                .iter()
                .filter(|h| {
                    q.is_empty()
                        || h.ref_id.to_lowercase().contains(&q)
                        || h.title.to_lowercase().contains(&q)
                        || h.snippet.to_lowercase().contains(&q)
                })
                .take(limit)
                .cloned()
                .collect()
        }
    }

    fn seed_cross_app_index(ns: &str) -> (tempfile::TempDir, GraphIndex, LogicalGraphId, LogicalGraphId, LogicalGraphId) {
        let dir = tempfile::tempdir().expect("tempdir");
        let index = GraphIndex::open(&dir.path().join("idx.redb")).expect("open index");
        index.rebuild(std::iter::empty()).expect("init index");
        let mut bridge = GraphLiveSubBridge::new(id_core::graph::live_sub::HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });

        let vault_gid = app_graph_id(FlagshipApp::Vault, ns);
        let issues_gid = app_graph_id(FlagshipApp::Issues, ns);
        let pages_gid = app_graph_id(FlagshipApp::Workspace, ns);

        let vault_triples = parse_app_graph_records(
            FlagshipApp::Vault,
            concat!(
                "id.vault/v1:note:arch\ttitle\t\"Architecture Zettel\"\n",
                "id.vault/v1:note:arch\tlinks_to\t\"issue:ID-42\"\n",
                "id.vault/v1:note:arch\tlinks_to\t\"page:roadmap\"\n",
            ),
        )
        .expect("vault triples");
        let issue_triples = parse_app_graph_records(
            FlagshipApp::Issues,
            concat!(
                "id.issue-board/v1:issue:ID-42\ttitle\t\"Graph Explorer UI\"\n",
                "id.issue-board/v1:issue:ID-42\tref\t\"issue:ID-42\"\n",
            ),
        )
        .expect("issue triples");
        let page_triples = parse_app_graph_records(
            FlagshipApp::Workspace,
            concat!(
                "id.workspace-pages/v1:page:roadmap\ttitle\t\"Q4 Roadmap\"\n",
                "id.workspace-pages/v1:page:roadmap\tref\t\"page:roadmap\"\n",
            ),
        )
        .expect("page triples");

        for (idx, (app, gid, triples)) in [
            (FlagshipApp::Vault, vault_gid, vault_triples),
            (FlagshipApp::Issues, issues_gid, issue_triples),
            (FlagshipApp::Workspace, pages_gid, page_triples),
        ]
        .into_iter()
        .enumerate()
        {
            let reconciled = reconcile_app_snapshots(
                app,
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples,
                },
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples: vec![],
                },
            );
            apply_reconciled_to_index_and_bridge(
                &index,
                &mut bridge,
                [idx as u8 + 1; 32],
                gid,
                1,
                &[],
                &reconciled,
            )
            .expect("apply");
        }
        (dir, index, vault_gid, issues_gid, pages_gid)
    }

    #[test]
    fn capability_gating_denies_ungranted_and_unknown_caps() {
        let (_dir, index, vault_gid, _, _) = seed_cross_app_index("ws-gate");
        let policy = AllowSet(BTreeSet::from([*vault_gid.as_bytes()]));
        let services = GraphHostServices {
            index: &index,
            policy: &policy,
            namespace: "ws-gate",
            cached: &[],
            activity: &[],
            atlas: None,
        };
        let empty = BTreeSet::new();
        let err = dispatch_host_graph_request("graph.query", &json!({}), &empty, &services)
            .unwrap_err();
        assert_eq!(err, CapError::denied());

        let granted = BTreeSet::from(["graph.query".to_owned()]);
        let unknown =
            dispatch_host_graph_request("graph.delete", &json!({}), &granted, &services)
                .unwrap_err();
        assert_eq!(unknown, CapError::unknown());
    }

    #[test]
    fn graph_query_joins_vault_to_issue_and_page_and_enforces_policy() {
        let (_dir, index, vault_gid, issues_gid, pages_gid) = seed_cross_app_index("ws-join");
        let full_policy = AllowSet(BTreeSet::from([
            *vault_gid.as_bytes(),
            *issues_gid.as_bytes(),
            *pages_gid.as_bytes(),
        ]));
        let services = GraphHostServices {
            index: &index,
            policy: &full_policy,
            namespace: "ws-join",
            cached: &[],
            activity: &[],
            atlas: None,
        };
        let granted = BTreeSet::from(["graph.query".to_owned()]);

        let issue_join = dispatch_host_graph_request(
            "graph.query",
            &json!({"join": "vault_issue", "limit": 10}),
            &granted,
            &services,
        )
        .expect("vault_issue join");
        let rows = issue_join["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["ref"], "issue:ID-42");

        let page_join = dispatch_host_graph_request(
            "graph.query",
            &json!({"join": "vault_page", "limit": 10}),
            &granted,
            &services,
        )
        .expect("vault_page join");
        let prows = page_join["rows"].as_array().expect("rows");
        assert_eq!(prows.len(), 1);
        assert_eq!(prows[0]["ref"], "page:roadmap");

        // Withhold issue graph from policy -> join must be refused.
        let vault_only = AllowSet(BTreeSet::from([*vault_gid.as_bytes()]));
        let restricted = GraphHostServices {
            policy: &vault_only,
            ..services
        };
        let denied_join = dispatch_host_graph_request(
            "graph.query",
            &json!({"join": "vault_issue", "limit": 10}),
            &granted,
            &restricted,
        );
        assert!(denied_join.is_err(), "unauthorized join must be refused");
    }

    #[test]
    fn hints_suggest_ranks_cache_activity_atlas_and_graph_without_fakes() {
        let (_dir, index, vault_gid, issues_gid, pages_gid) = seed_cross_app_index("ws-hints");
        let policy = AllowSet(BTreeSet::from([
            *vault_gid.as_bytes(),
            *issues_gid.as_bytes(),
            *pages_gid.as_bytes(),
        ]));
        let cached = vec![CachedHintEntry {
            ref_id: "issue:ID-42".to_owned(),
            label: "Graph Explorer UI".to_owned(),
            detail: Some("in-progress".to_owned()),
            accessed_ms: 5000,
            graph: Some(issues_gid),
        }];
        let activity = vec![ActivityEntry {
            ts_ms: 4000,
            app: "workspace-pages".to_owned(),
            ref_id: "page:roadmap".to_owned(),
            device: Some("laptop".to_owned()),
            summary: "Edited Q4 Roadmap".to_owned(),
            graph: Some(pages_gid),
        }];
        let atlas = StubAtlas(vec![
            AtlasSearchHit {
                ref_id: "note:atlas-1".to_owned(),
                title: "Atlas Indexed Design".to_owned(),
                snippet: "cross-app graph hints".to_owned(),
                source: "atlas".to_owned(),
                graph: Some(vault_gid),
            },
            AtlasSearchHit {
                ref_id: "note:secret".to_owned(),
                title: "Hidden Note".to_owned(),
                snippet: "unauthorized".to_owned(),
                source: "atlas".to_owned(),
                graph: None,
            },
        ]);
        let services = GraphHostServices {
            index: &index,
            policy: &policy,
            namespace: "ws-hints",
            cached: &cached,
            activity: &activity,
            atlas: Some(&atlas),
        };
        let granted = BTreeSet::from([
            "hints.suggest".to_owned(),
            "activity.recent".to_owned(),
            "search.atlas".to_owned(),
        ]);

        let resp = dispatch_host_graph_request(
            "hints.suggest",
            &json!({"prefix": "", "limit": 10}),
            &granted,
            &services,
        )
        .expect("hints.suggest");
        let hints = resp["hints"].as_array().expect("hints");
        assert_eq!(hints[0]["ref"], "issue:ID-42");
        assert_eq!(hints[0]["source"], "cache");
        assert_eq!(hints[1]["ref"], "page:roadmap");
        assert_eq!(hints[1]["source"], "activity");
        assert_eq!(hints[2]["ref"], "note:atlas-1");
        assert_eq!(hints[2]["source"], "atlas");
        assert!(
            !hints.iter().any(|h| h["ref"] == "note:secret"),
            "unauthorized atlas hit must be filtered"
        );
        // Deduplicated by ref: issue:ID-42 appears once.
        let count_42 = hints.iter().filter(|h| h["ref"] == "issue:ID-42").count();
        assert_eq!(count_42, 1);

        // activity.recent honours since_ms & app filters.
        let recent = dispatch_host_graph_request(
            "activity.recent",
            &json!({"since_ms": 3000, "app": "workspace-pages", "limit": 5}),
            &granted,
            &services,
        )
        .expect("activity.recent");
        assert_eq!(recent["events"].as_array().expect("events").len(), 1);
        assert_eq!(recent["events"][0]["device"], "laptop");

        // Graceful empty Atlas fallback when backend is absent.
        let no_atlas = GraphHostServices {
            atlas: None,
            ..services
        };
        let empty_atlas = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "atlas"}),
            &granted,
            &no_atlas,
        )
        .expect("search.atlas absent");
        assert_eq!(empty_atlas["available"], false);
        assert_eq!(empty_atlas["hits"].as_array().expect("hits").len(), 0);
    }

    #[test]
    fn graph_index_atlas_backend_scores_filters_unit_and_enforces_policy() {
        let (_dir, index, vault_gid, issues_gid, pages_gid) = seed_cross_app_index("ws-atlas-idx");
        let index = Arc::new(index);
        let full_policy = Arc::new(AllowSet(BTreeSet::from([
            *vault_gid.as_bytes(),
            *issues_gid.as_bytes(),
            *pages_gid.as_bytes(),
        ])));
        let owned = OwnedGraphHostServices::with_graph_index_atlas(
            Arc::clone(&index),
            full_policy,
            "ws-atlas-idx",
            vec![],
            vec![],
        );
        let granted = BTreeSet::from(["search.atlas".to_owned()]);

        let services = GraphHostServices {
            index: &owned.index,
            policy: &*owned.policy,
            namespace: &owned.namespace,
            cached: &owned.cached,
            activity: &owned.activity,
            atlas: owned.atlas.as_deref().map(|b| b as &dyn AtlasSearchBackend),
        };

        // Full-query title match ranks first.
        let resp = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "Graph Explorer", "limit": 10}),
            &granted,
            &services,
        )
        .expect("search.atlas with GraphIndexAtlasBackend");
        assert_eq!(resp["available"], true);
        let hits = resp["hits"].as_array().expect("hits");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["ref"], "issue:ID-42");
        assert_eq!(hits[0]["source"], "issue-board");

        // Canonical unit slug alias "vault" restricts to Obsidian graph.
        let vault_only_unit = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "architecture", "unit": "vault", "limit": 10}),
            &granted,
            &services,
        )
        .expect("search.atlas unit=vault");
        let vhits = vault_only_unit["hits"].as_array().expect("hits");
        assert_eq!(vhits.len(), 1);
        assert_eq!(vhits[0]["ref"], "note:arch");

        // Unknown unit returns empty hits honestly with available: true.
        let unknown_unit = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "architecture", "unit": "nonexistent", "limit": 10}),
            &granted,
            &services,
        )
        .expect("search.atlas unknown unit");
        assert_eq!(unknown_unit["available"], true);
        assert_eq!(unknown_unit["hits"].as_array().expect("hits").len(), 0);

        // Policy withholding vault denies note:arch even though backend indexed it.
        let issues_only = AllowSet(BTreeSet::from([*issues_gid.as_bytes()]));
        let restricted = GraphHostServices {
            policy: &issues_only,
            ..services
        };
        let denied = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "architecture", "limit": 10}),
            &granted,
            &restricted,
        )
        .expect("search.atlas policy filtered");
        assert_eq!(denied["available"], true);
        assert_eq!(denied["hits"].as_array().expect("hits").len(), 0);
    }

    #[test]
    fn world_namespace_read_policy_permits_flagship_apps_and_fails_closed_outside() {
        let policy = WorldNamespaceReadPolicy::new("world-alpha");
        assert_eq!(policy.namespace(), "world-alpha");
        for app in FlagshipApp::ALL {
            assert!(
                policy.may_read(&app_graph_id(app, "world-alpha")),
                "expected policy to permit {} in world-alpha",
                app.as_str()
            );
            assert!(
                !policy.may_read(&app_graph_id(app, "world-beta")),
                "expected policy to deny {} in foreign namespace world-beta",
                app.as_str()
            );
        }
        assert!(
            !policy.may_read(&LogicalGraphId::new([0xEE; 32])),
            "expected policy to deny arbitrary logical graph IDs"
        );
    }

    #[test]
    fn owned_graph_host_services_ephemeral_and_world_dir_wire_atlas_and_persist() {
        use id_store::app_graph_sync::{
            ReplicaSnapshot, apply_reconciled_to_index_and_bridge, parse_app_graph_records,
            reconcile_app_snapshots,
        };
        use id_store::graph_live_sub::GraphLiveSubBridge;

        let granted = BTreeSet::from([
            "graph.query".to_owned(),
            "hints.suggest".to_owned(),
            "activity.recent".to_owned(),
            "search.atlas".to_owned(),
        ]);

        // 1. Ephemeral in-memory world starts ready with Atlas available.
        let eph = OwnedGraphHostServices::for_ephemeral_world("eph-world")
            .expect("for_ephemeral_world");
        let eph_borrowed = GraphHostServices {
            index: &eph.index,
            policy: &*eph.policy,
            namespace: &eph.namespace,
            cached: &eph.cached,
            activity: &eph.activity,
            atlas: eph.atlas.as_deref().map(|b| b as &dyn AtlasSearchBackend),
        };
        let atlas_empty =
            dispatch_host_graph_request("search.atlas", &json!({"query": "anything"}), &granted, &eph_borrowed)
                .expect("ephemeral search.atlas");
        assert_eq!(atlas_empty["available"], true);
        assert_eq!(atlas_empty["hits"].as_array().expect("hits").len(), 0);

        // 2. Durable world directory creates graph-index.redb and persists indexed triples across reopen.
        let dir = tempfile::tempdir().expect("tempdir");
        let ns = "durable-world";
        let issue_gid = app_graph_id(FlagshipApp::Issues, ns);
        let foreign_gid = app_graph_id(FlagshipApp::Issues, "other-world");
        {
            let durable =
                OwnedGraphHostServices::for_world_dir(dir.path(), ns).expect("for_world_dir");
            assert!(dir.path().join(WORLD_GRAPH_INDEX_FILE).is_file());
            let mut bridge = GraphLiveSubBridge::new(id_core::graph::live_sub::HostConfig {
                store_epoch: 1,
                retention: 64,
                ring_cap: 16,
            });
            for (i, (gid, raw)) in [
                (
                    issue_gid,
                    "id.issue-board/v1:issue:ID-101\ttitle\t\"Live Production Graph\"\n",
                ),
                (
                    foreign_gid,
                    "id.issue-board/v1:issue:ID-999\ttitle\t\"Foreign Secret Graph\"\n",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let triples = parse_app_graph_records(FlagshipApp::Issues, raw).expect("triples");
                let reconciled = reconcile_app_snapshots(
                    FlagshipApp::Issues,
                    &ReplicaSnapshot {
                        replica_id: "r1".to_owned(),
                        logical_clock: 1,
                        triples,
                    },
                    &ReplicaSnapshot {
                        replica_id: "r1".to_owned(),
                        logical_clock: 1,
                        triples: vec![],
                    },
                );
                apply_reconciled_to_index_and_bridge(
                    &durable.index,
                    &mut bridge,
                    [i as u8 + 1; 32],
                    gid,
                    1,
                    &[],
                    &reconciled,
                )
                .expect("apply");
            }
        }

        // Reopen durable dir and verify persisted data is queryable and foreign namespace stays hidden.
        let reopened = OwnedGraphHostServices::for_world_dir(dir.path(), ns)
            .expect("reopen for_world_dir");
        let borrowed = GraphHostServices {
            index: &reopened.index,
            policy: &*reopened.policy,
            namespace: &reopened.namespace,
            cached: &reopened.cached,
            activity: &reopened.activity,
            atlas: reopened
                .atlas
                .as_deref()
                .map(|b| b as &dyn AtlasSearchBackend),
        };
        let search = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "Graph", "limit": 10}),
            &granted,
            &borrowed,
        )
        .expect("reopened search.atlas");
        assert_eq!(search["available"], true);
        let hits = search["hits"].as_array().expect("hits");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["ref"], "issue:ID-101");

        let query = dispatch_host_graph_request(
            "graph.query",
            &json!({"app": "issue-board", "limit": 10}),
            &granted,
            &borrowed,
        )
        .expect("reopened graph.query");
        assert_eq!(query["rows"].as_array().expect("rows").len(), 1);
        assert_eq!(query["rows"][0]["subject"], "id.issue-board/v1:issue:ID-101");
    }

    #[test]
    fn graph_index_atlas_backend_indexes_productivity_label_and_detail_predicates() {
        let ns = "ws-prod-atlas";
        let services = OwnedGraphHostServices::for_ephemeral_world(ns).expect("ephemeral");
        let gid = app_graph_id(FlagshipApp::Workspace, ns);
        let mut bridge = GraphLiveSubBridge::new(id_core::graph::live_sub::HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });
        let triples = parse_app_graph_records(
            FlagshipApp::Workspace,
            concat!(
                "id.workspace-pages/v1:todo:42\tlabel\t\"Quarterly Budget Review\"\n",
                "id.workspace-pages/v1:todo:42\tdetail\t\"Reconcile cloud compute invoices\"\n",
            ),
        )
        .expect("productivity triples");
        let reconciled = reconcile_app_snapshots(
            FlagshipApp::Workspace,
            &ReplicaSnapshot {
                replica_id: "r1".to_owned(),
                logical_clock: 1,
                triples,
            },
            &ReplicaSnapshot {
                replica_id: "r1".to_owned(),
                logical_clock: 1,
                triples: vec![],
            },
        );
        apply_reconciled_to_index_and_bridge(
            &services.index,
            &mut bridge,
            [9u8; 32],
            gid,
            1,
            &[],
            &reconciled,
        )
        .expect("apply");

        let atlas = services.atlas.as_deref().expect("atlas backend");
        let by_label = atlas.search("Quarterly Budget", None, 10);
        assert_eq!(by_label.len(), 1, "label predicate must be searchable: {by_label:?}");
        assert_eq!(by_label[0].title, "Quarterly Budget Review");
        assert_eq!(by_label[0].snippet, "Reconcile cloud compute invoices");

        let by_detail = atlas.search("compute invoices", None, 10);
        assert_eq!(by_detail.len(), 1, "detail predicate must be searchable: {by_detail:?}");
        assert_eq!(by_detail[0].title, "Quarterly Budget Review");
        assert_eq!(by_detail[0].snippet, "Reconcile cloud compute invoices");
    }

    #[test]
    fn legacy_obsidian_graph_id_entries_surface_alongside_vault_when_policy_permits() {
        let ns = "ws-legacy-obsidian";
        let services = OwnedGraphHostServices::for_ephemeral_world(ns).expect("ephemeral");
        let vault_gid = app_graph_id(FlagshipApp::Vault, ns);
        let legacy_gid = legacy_obsidian_graph_id(ns);
        assert_ne!(vault_gid, legacy_gid);

        // WorldNamespaceReadPolicy must admit both canonical vault and legacy obsidian graph IDs
        // for its namespace while still denying foreign namespaces.
        assert!(services.policy.may_read(&vault_gid));
        assert!(services.policy.may_read(&legacy_gid));
        assert!(!services.policy.may_read(&legacy_obsidian_graph_id("foreign-ns")));

        let mut bridge = GraphLiveSubBridge::new(id_core::graph::live_sub::HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });
        let vault_triples = parse_app_graph_records(
            FlagshipApp::Vault,
            "id.vault/v1:note:new\ttitle\t\"Canonical Vault Note\"\n",
        )
        .expect("vault triples");
        let legacy_triples = parse_app_graph_records(
            FlagshipApp::Vault,
            "id.obsidian/v1:note:old\ttitle\t\"Legacy Obsidian Note\"\n",
        )
        .expect("legacy triples");

        for (i, (gid, triples)) in [(vault_gid, vault_triples), (legacy_gid, legacy_triples)]
            .into_iter()
            .enumerate()
        {
            let reconciled = reconcile_app_snapshots(
                FlagshipApp::Vault,
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples,
                },
                &ReplicaSnapshot {
                    replica_id: "r1".to_owned(),
                    logical_clock: 1,
                    triples: vec![],
                },
            );
            apply_reconciled_to_index_and_bridge(
                &services.index,
                &mut bridge,
                [i as u8 + 11; 32],
                gid,
                1,
                &[],
                &reconciled,
            )
            .expect("apply");
        }

        let granted = BTreeSet::from([
            "graph.query".to_owned(),
            "hints.suggest".to_owned(),
            "search.atlas".to_owned(),
        ]);
        let borrowed = GraphHostServices {
            index: &services.index,
            policy: &*services.policy,
            namespace: &services.namespace,
            cached: &services.cached,
            activity: &services.activity,
            atlas: services
                .atlas
                .as_deref()
                .map(|b| b as &dyn AtlasSearchBackend),
        };

        // 1. search.atlas returns both canonical and legacy notes.
        let atlas_resp = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "Note", "unit": "vault", "limit": 10}),
            &granted,
            &borrowed,
        )
        .expect("search.atlas");
        let hit_refs: BTreeSet<&str> = atlas_resp["hits"]
            .as_array()
            .expect("hits")
            .iter()
            .filter_map(|h| h["ref"].as_str())
            .collect();
        assert!(hit_refs.contains("note:new"), "missing canonical vault note: {hit_refs:?}");
        assert!(hit_refs.contains("note:old"), "missing legacy obsidian note: {hit_refs:?}");

        // 2. graph.query pattern scan returns both canonical and legacy rows.
        let query_resp = dispatch_host_graph_request(
            "graph.query",
            &json!({"app": "vault", "limit": 10}),
            &granted,
            &borrowed,
        )
        .expect("graph.query");
        let row_subjs: BTreeSet<&str> = query_resp["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .filter_map(|r| r["subject"].as_str())
            .collect();
        assert!(row_subjs.contains("id.vault/v1:note:new"));
        assert!(row_subjs.contains("id.obsidian/v1:note:old"));

        // 3. hints.suggest surfaces both canonical and legacy notes.
        let hints_resp = dispatch_host_graph_request(
            "hints.suggest",
            &json!({"prefix": "note", "limit": 10}),
            &granted,
            &borrowed,
        )
        .expect("hints.suggest");
        let hint_refs: BTreeSet<&str> = hints_resp["hints"]
            .as_array()
            .expect("hints")
            .iter()
            .filter_map(|h| h["ref"].as_str())
            .collect();
        assert!(hint_refs.contains("note:new"));
        assert!(hint_refs.contains("note:old"));

        // 4. Policy withholding legacy_obsidian_graph_id hides legacy note while keeping vault note.
        let vault_only_policy = AllowSet(BTreeSet::from([*vault_gid.as_bytes()]));
        let restricted = GraphHostServices {
            policy: &vault_only_policy,
            ..borrowed
        };
        let restricted_atlas = dispatch_host_graph_request(
            "search.atlas",
            &json!({"query": "Note", "unit": "vault", "limit": 10}),
            &granted,
            &restricted,
        )
        .expect("restricted search.atlas");
        let restricted_refs: BTreeSet<&str> = restricted_atlas["hits"]
            .as_array()
            .expect("hits")
            .iter()
            .filter_map(|h| h["ref"].as_str())
            .collect();
        assert!(restricted_refs.contains("note:new"));
        assert!(
            !restricted_refs.contains("note:old"),
            "legacy obsidian note must stay hidden when policy denies legacy_obsidian_graph_id"
        );
    }
}
