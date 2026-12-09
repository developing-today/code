//! Unified Per-Object Talk Page & Changelog (`/api/talk-page/*` and `/api/talk/*`),
//! Collab helpers (`/api/collab/*`), D2 transclusion endpoints (`/api/d2/*`), and
//! D5 graph query (`/api/d5/graph/query`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use ed25519_dalek::{Signature, Signer as _};
use id_core::graph::link_display::{
    FrameError, Graph, MAX_RADIUS, QueryIn, build_frame, floor_lines, sanitise,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_store::talk_page::{
    CHANGELOG_ENTRY_DOMAIN, MAX_BODY_BYTES, MAX_OBJECT_ID_BYTES, TALK_POST_DOMAIN, TALK_POST_KIND,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home::escape_json_for_script;

use super::apps_common::{
    blake3_hex, canonical_json, hex_decode, hex_encode, json_nosniff, parse_ed25519_pubkey,
    sha256_hex, unix_now_ms, verify_ed25519_canonical,
};
use super::apps_knowledge::{CORE_GRAPH_LINK_VERBS, D5FocusAccess, extract_wikilinks};
use super::viewers_media::{pack_idbundle_v1, verify_idbundle_v1};
use super::{NS_KNOWLEDGE, NS_TALK_COLLAB};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClientTalkPost {
    post_id: String,
    object_id: String,
    pinned_version: String,
    parent_post_id: Option<String>,
    supersedes: Option<String>,
    author: String,
    body: Option<String>,
    body_hash: String,
    signature: String,
    pubkey: String,
    tombstone: bool,
    redaction_reason: Option<String>,
}

impl ClientTalkPost {
    fn to_json(&self, viewing_version: Option<&str>) -> Value {
        let carried_from = viewing_version
            .filter(|v| *v != self.pinned_version)
            .map(|_| self.pinned_version.clone());
        let attribution_badge = carried_from.as_deref().map(|pv| format!("Pinned to {pv}"));
        json!({
            "post_id": self.post_id,
            "domain": TALK_POST_DOMAIN,
            "kind": TALK_POST_KIND,
            "object_id": self.object_id,
            "pinned_version": self.pinned_version,
            "parent_post_id": self.parent_post_id,
            "supersedes": self.supersedes,
            "author": self.author,
            "body": self.body,
            "body_hash": self.body_hash,
            "signature": self.signature,
            "pubkey": self.pubkey,
            "tombstone": self.tombstone,
            "redaction_reason": self.redaction_reason,
            "carried_from": carried_from,
            "attribution_badge": attribution_badge,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServerTalkPost {
    id: String,
    object_id: String,
    pinned_version: String,
    author: String,
    body: Option<String>,
    body_hash: String,
    signature: String,
    prev_hash: String,
    entry_hash: String,
    redacted: bool,
    tombstone: Option<Value>,
}

impl ServerTalkPost {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "domain": TALK_POST_DOMAIN,
            "object_id": self.object_id,
            "pinned_version": self.pinned_version,
            "author": self.author,
            "body": self.body,
            "body_hash": self.body_hash,
            "signature": self.signature,
            "prev_hash": self.prev_hash,
            "entry_hash": self.entry_hash,
            "redacted": self.redacted,
            "tombstone": self.tombstone,
        })
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct TalkPageEngine {
    // Client-signed dialect (`/api/talk-page/*`)
    #[serde(default, with = "super::apps_common::serde_pair_key_map")]
    versions: HashMap<(String, String), Option<String>>,
    #[serde(default)]
    client_posts: Vec<ClientTalkPost>,
    #[serde(default)]
    client_changelogs: BTreeMap<String, Vec<Value>>,
    // Server-signed dialect (`/api/talk/*`)
    #[serde(default)]
    server_posts: Vec<ServerTalkPost>,
    #[serde(default)]
    server_changelogs: BTreeMap<String, Vec<ServerTalkPost>>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct CollabState {
    #[serde(default)]
    jira_edges: Vec<(String, String)>,
    #[serde(default)]
    mindmap_parent: HashMap<String, Option<String>>,
}

/// Stateful D2 delegated snapshot transclusion grant record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct D2GrantRecord {
    /// Unique server-minted grant identifier (`d2g-{n}`).
    pub grant_id: String,
    /// Source note ID holding the transclusion embed link (empty = any note embedding `object_id`).
    pub note_id: String,
    /// Target object ID pinned by this grant.
    pub object_id: String,
    /// Exact BLAKE3-256 hex digest of the pinned target snapshot body.
    pub pinned_hash: String,
    /// Exact pinned target version string (e.g. `"v1"`).
    pub pinned_version: String,
    /// Snapshot body captured at grant mint time (immutable even if live target is later edited).
    pub pinned_body: String,
    /// Snapshot title captured at grant mint time.
    pub pinned_title: String,
    /// Embedder identity (owner of the embedding note).
    pub embedder_id: String,
    /// Intended viewer/recipient identity bound to this grant.
    pub recipient_id: String,
    /// Manager who minted the grant.
    pub grantor: String,
    /// Grant creation timestamp (Unix ms).
    pub issued_at_ms: u64,
    /// Hard expiration timestamp (`issued_at_ms + window_days * 86_400_000`, max 7 days).
    pub expires_at_ms: u64,
    /// Always `false` (D2 A8: nested transclusion is strictly forbidden for delegated grants).
    pub nested_allowed: bool,
    /// Real server-side revocation state mutated by `POST /api/d2/revoke`.
    pub revoked: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TalkCollabStateSnap {
    #[serde(default)]
    talk_engine: TalkPageEngine,
    #[serde(default)]
    next_talk_id: u64,
    #[serde(default)]
    collab: CollabState,
    #[serde(default)]
    d2_grants: BTreeMap<String, D2GrantRecord>,
    #[serde(default)]
    next_d2_grant_seq: u64,
    #[serde(default)]
    d2_revoked_access: BTreeSet<(String, String)>,
}

/// Per-`AppState` mutable state for Talk Page engine, Collab DAG/tree checks,
/// and stateful D2 transclusion grants & revocations.
#[derive(Debug, Default)]
pub(crate) struct TalkCollabState {
    talk_engine: RwLock<TalkPageEngine>,
    next_talk_id: AtomicU64,
    collab: RwLock<CollabState>,
    d2_grants: RwLock<BTreeMap<String, D2GrantRecord>>,
    next_d2_grant_seq: AtomicU64,
    /// `(object_id, subject_id)` pairs whose access to `object_id` has been explicitly revoked.
    d2_revoked_access: RwLock<BTreeSet<(String, String)>>,
}

impl TalkCollabState {
    /// Snapshot this state namespace as JSON bytes for ACID persistence.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let talk_engine = self
            .talk_engine
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let next_talk_id = self.next_talk_id.load(Ordering::Acquire);
        let collab = self
            .collab
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let d2_grants = self
            .d2_grants
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let next_d2_grant_seq = self.next_d2_grant_seq.load(Ordering::Acquire);
        let d2_revoked_access = self
            .d2_revoked_access
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&TalkCollabStateSnap {
            talk_engine,
            next_talk_id,
            collab,
            d2_grants,
            next_d2_grant_seq,
            d2_revoked_access,
        })
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snap: TalkCollabStateSnap = serde_json::from_slice(bytes)?;
        Ok(Self {
            talk_engine: RwLock::new(snap.talk_engine),
            next_talk_id: AtomicU64::new(snap.next_talk_id),
            collab: RwLock::new(snap.collab),
            d2_grants: RwLock::new(snap.d2_grants),
            next_d2_grant_seq: AtomicU64::new(snap.next_d2_grant_seq),
            d2_revoked_access: RwLock::new(snap.d2_revoked_access),
        })
    }
}

/// Build the Talk Page, Collab, D2, and D5 router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Client-signed Talk Page (`/api/talk-page/*`)
        .route("/api/talk-page/version", post(api_talk_page_version))
        .route("/api/talk-page/post", post(api_talk_page_post))
        .route("/api/talk-page/redact", post(api_talk_page_redact))
        .route("/api/talk-page/view", get(api_talk_page_view))
        .route(
            "/api/talk-page/verify-chain",
            post(api_talk_page_verify_chain),
        )
        // Server-signed Talk Page (`/api/talk/*`)
        .route("/api/talk/post", post(api_talk_post))
        .route("/api/talk/list", get(api_talk_list))
        .route("/api/talk/supersede", post(api_talk_supersede))
        .route("/api/talk/redact", post(api_talk_redact))
        .route("/api/talk/verify-chain", post(api_talk_verify_chain))
        // Collab (`/api/collab/*`)
        .route("/api/collab/obsidian", post(api_collab_obsidian))
        .route("/api/collab/jira/link", post(api_collab_jira_link))
        .route(
            "/api/collab/mindmap/reparent",
            post(api_collab_mindmap_reparent),
        )
        .route("/api/collab/crosspost", post(api_collab_crosspost))
        // D2 transclusion (`/api/d2/*`)
        .route("/api/d2/render", get(api_d2_render))
        .route("/api/d2/grant", post(api_d2_grant))
        .route("/api/d2/revoke", post(api_d2_revoke))
        // D5 graph query (`/api/d5/graph/query`)
        .route("/api/d5/graph/query", post(api_d5_graph_query))
        // D5 frame over the core graph, built by the shared frame builder
        .route("/api/d5/frame", post(api_d5_frame))
        .route("/api/d5/export", post(api_d5_export))
        .route("/api/d5/import", post(api_d5_import))
        // The core graph app page and its scripts
        .route("/apps/graph", get(d5_graph_page))
        .route("/apps/graph/renderer.js", get(d5_graph_renderer_js))
        .route("/apps/graph/boot.js", get(d5_graph_boot_js))
        .route("/apps/graph/organise.js", get(d5_graph_organise_js))
}

// =============================================================================
// Client-Signed Talk Page (`/api/talk-page/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct TalkPageVersionReq {
    object_id: String,
    version_id: String,
    succeeds: Option<String>,
    author: String,
    role: Option<String>,
    summary: String,
    signature: String,
    pubkey: String,
    received_at: Option<u64>,
}

async fn api_talk_page_version(
    State(state): State<AppState>,
    Json(req): Json<TalkPageVersionReq>,
) -> Response {
    if req.role.as_deref() != Some("maintainer") {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "unauthorized_mutation_proposal" }),
        );
    }
    let signed_payload = json!({
        "domain": CHANGELOG_ENTRY_DOMAIN,
        "object_id": req.object_id,
        "version_id": req.version_id,
        "succeeds": req.succeeds,
        "author": req.author,
        "summary": req.summary,
    });
    if !verify_ed25519_canonical(&signed_payload, &req.signature, &req.pubkey) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_signature" }),
        );
    }

    let full_entry = {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut eng = tc
            .talk_engine
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        eng.versions.insert(
            (req.object_id.clone(), req.version_id.clone()),
            req.succeeds.clone(),
        );

        let received_at = req.received_at.unwrap_or_else(unix_now_ms);
        let prev_hash = eng
            .client_changelogs
            .get(&req.object_id)
            .and_then(|chain| chain.last())
            .and_then(|last| last.get("entry_hash"))
            .and_then(Value::as_str)
            .map_or_else(|| "0".repeat(64), str::to_owned);
        let entry_core = json!({
            "domain": CHANGELOG_ENTRY_DOMAIN,
            "object_id": req.object_id,
            "version_id": req.version_id,
            "succeeds": req.succeeds,
            "author": req.author,
            "summary": req.summary,
            "received_at": received_at,
            "prev_hash": prev_hash,
        });
        let entry_hash = sha256_hex(canonical_json(&entry_core).as_bytes());
        let mut full_entry = entry_core;
        if let Some(obj) = full_entry.as_object_mut() {
            obj.insert("entry_hash".to_owned(), Value::String(entry_hash));
        }
        eng.client_changelogs
            .entry(req.object_id)
            .or_default()
            .push(full_entry.clone());
        full_entry
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "version": req.version_id,
            "changelog_entry": full_entry,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct TalkPagePostReq {
    post_id: Option<String>,
    object_id: String,
    version_id: String,
    parent_post_id: Option<String>,
    supersedes: Option<String>,
    author: String,
    body: String,
    signature: String,
    pubkey: String,
}

async fn api_talk_page_post(
    State(state): State<AppState>,
    Json(req): Json<TalkPagePostReq>,
) -> Response {
    if req.object_id.len() > MAX_OBJECT_ID_BYTES {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "object_id_too_long" }),
        );
    }
    if req.body.len() > MAX_BODY_BYTES {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "body_too_long" }),
        );
    }
    let signed_payload = json!({
        "domain": TALK_POST_DOMAIN,
        "kind": TALK_POST_KIND,
        "object_id": req.object_id,
        "version_id": req.version_id,
        "parent_post_id": req.parent_post_id,
        "supersedes": req.supersedes,
        "author": req.author,
        "body": req.body,
    });
    if !verify_ed25519_canonical(&signed_payload, &req.signature, &req.pubkey) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_talk_post_signature" }),
        );
    }

    let out = {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut eng = tc
            .talk_engine
            .write()
            .unwrap_or_else(PoisonError::into_inner);

        if let Some(ref sup_id) = req.supersedes {
            let req_vk = parse_ed25519_pubkey(&req.pubkey);
            let allowed = req_vk.is_some_and(|vk| {
                eng.client_posts.iter().any(|p| {
                    p.post_id == *sup_id
                        && p.author == req.author
                        && p.object_id == req.object_id
                        && parse_ed25519_pubkey(&p.pubkey).is_some_and(|orig_vk| orig_vk == vk)
                })
            });
            if !allowed {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "check_supersedes_failed" }),
                );
            }
        }

        let post_id = if let Some(custom) = req.post_id.filter(|s| !s.is_empty()) {
            if eng.client_posts.iter().any(|p| p.post_id == custom) {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "post_already_exists" }),
                );
            }
            custom
        } else {
            loop {
                let n = tc.next_talk_id.fetch_add(1, Ordering::Relaxed) + 1;
                let cand = format!("tp-{n}");
                if !eng.client_posts.iter().any(|p| p.post_id == cand) {
                    break cand;
                }
            }
        };
        let body_hash = sha256_hex(req.body.as_bytes());
        let rec = ClientTalkPost {
            post_id,
            object_id: req.object_id,
            pinned_version: req.version_id,
            parent_post_id: req.parent_post_id,
            supersedes: req.supersedes,
            author: req.author,
            body: Some(req.body),
            body_hash,
            signature: req.signature,
            pubkey: req.pubkey,
            tombstone: false,
            redaction_reason: None,
        };
        let out = rec.to_json(None);
        eng.client_posts.push(rec);
        out
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "post": out }))
}

#[derive(Debug, Deserialize)]
struct TalkPageRedactReq {
    post_id: String,
    reason: Option<String>,
}

async fn api_talk_page_redact(
    State(state): State<AppState>,
    Json(req): Json<TalkPageRedactReq>,
) -> Response {
    let out = {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut eng = tc
            .talk_engine
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(post) = eng
            .client_posts
            .iter_mut()
            .find(|p| p.post_id == req.post_id)
        else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        post.body = None;
        post.tombstone = true;
        post.redaction_reason = Some(
            req.reason
                .unwrap_or_else(|| "moderator_redaction".to_owned()),
        );
        post.to_json(None)
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true, "post": out }))
}

#[derive(Debug, Deserialize)]
struct TalkPageViewQuery {
    object_id: String,
    version_id: String,
}

async fn api_talk_page_view(
    State(state): State<AppState>,
    Query(query): Query<TalkPageViewQuery>,
) -> Response {
    let tc = &state.default_home.routes_state().talk_collab;
    let eng = tc
        .talk_engine
        .read()
        .unwrap_or_else(PoisonError::into_inner);

    let mut ancestry = HashSet::new();
    let mut cursor = Some(query.version_id.clone());
    while let Some(v) = cursor {
        if !ancestry.insert(v.clone()) {
            break;
        }
        cursor = eng
            .versions
            .get(&(query.object_id.clone(), v))
            .cloned()
            .flatten();
    }

    let posts: Vec<Value> = eng
        .client_posts
        .iter()
        .filter(|p| p.object_id == query.object_id && ancestry.contains(&p.pinned_version))
        .map(|p| p.to_json(Some(&query.version_id)))
        .collect();

    let changelog: Vec<Value> = eng
        .client_changelogs
        .get(&query.object_id)
        .cloned()
        .unwrap_or_default();

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "version_id": query.version_id,
            "posts": posts,
            "changelog": changelog,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct TalkPageVerifyChainReq {
    changelog: Option<Vec<Value>>,
    object_id: Option<String>,
}

fn verify_client_chain_slice(list: &[Value]) -> Result<usize, (usize, &'static str)> {
    let mut expected_prev = "0".repeat(64);
    for (idx, entry) in list.iter().enumerate() {
        let prev = entry.get("prev_hash").and_then(Value::as_str).unwrap_or("");
        if prev != expected_prev {
            return Err((idx, "prev_hash_mismatch"));
        }
        let Some(entry_hash) = entry.get("entry_hash").and_then(Value::as_str) else {
            return Err((idx, "hash_mismatch"));
        };
        let mut core = entry.clone();
        if let Some(obj) = core.as_object_mut() {
            obj.remove("entry_hash");
        }
        let recomputed = sha256_hex(canonical_json(&core).as_bytes());
        if recomputed != entry_hash {
            return Err((idx, "hash_mismatch"));
        }
        entry_hash.clone_into(&mut expected_prev);
    }
    Ok(list.len())
}

async fn api_talk_page_verify_chain(
    State(state): State<AppState>,
    Json(req): Json<TalkPageVerifyChainReq>,
) -> Response {
    if let Some(list) = req.changelog {
        return match verify_client_chain_slice(&list) {
            Ok(n) => json_nosniff(StatusCode::OK, json!({ "ok": true, "verified_entries": n })),
            Err((idx, reason)) => json_nosniff(
                StatusCode::OK,
                json!({ "ok": false, "broken_index": idx, "reason": reason }),
            ),
        };
    }

    let tc = &state.default_home.routes_state().talk_collab;
    let chains: Vec<Vec<Value>> = {
        let eng = tc
            .talk_engine
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(oid) = req.object_id {
            vec![eng.client_changelogs.get(&oid).cloned().unwrap_or_default()]
        } else {
            eng.client_changelogs.values().cloned().collect()
        }
    };

    let mut total_verified = 0usize;
    for chain in &chains {
        match verify_client_chain_slice(chain) {
            Ok(n) => total_verified += n,
            Err((idx, reason)) => {
                return json_nosniff(
                    StatusCode::OK,
                    json!({ "ok": false, "broken_index": idx, "reason": reason }),
                );
            }
        }
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "verified_entries": total_verified }),
    )
}

// =============================================================================
// Server-Signed Per-Object Talk Page (`/api/talk/*`, T3-13 & J4)
// =============================================================================

fn server_talk_canonical(
    id: &str,
    object_id: &str,
    pinned_version: &str,
    author: &str,
    body_hash: &str,
    prev_hash: &str,
) -> String {
    format!(
        "{TALK_POST_DOMAIN}\0{id}\0{object_id}\0{pinned_version}\0{author}\0{body_hash}\0{prev_hash}"
    )
}

#[derive(Debug, Deserialize)]
struct ServerTalkPostReq {
    object_id: Option<String>,
    pinned_version: Option<String>,
    author: Option<String>,
    body: Option<String>,
}

async fn api_talk_post(
    State(state): State<AppState>,
    Json(req): Json<ServerTalkPostReq>,
) -> Response {
    let Some(object_id) = req
        .object_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "missing_object_id" }),
        );
    };
    let pinned_version = req.pinned_version.unwrap_or_else(|| "v1".to_owned());
    let author = req.author.unwrap_or_else(|| "alice".to_owned());
    let body = req.body.unwrap_or_default();

    if object_id.contains('\0') || pinned_version.contains('\0') || author.contains('\0') {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_talk_field" }),
        );
    }

    let doc_inserted = state
        .default_home
        .routes_state()
        .knowledge
        .ensure_core_graph_doc(&object_id);

    let out = {
        let tc = &state.default_home.routes_state().talk_collab;
        let seq = tc.next_talk_id.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!("talk-{seq}");
        let body_hash = blake3_hex(body.as_bytes());

        let mut eng = tc
            .talk_engine
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let prev_hash = eng
            .server_changelogs
            .get(&object_id)
            .and_then(|chain| chain.last())
            .map_or_else(|| "0".repeat(64), |last| last.entry_hash.clone());

        let canonical = server_talk_canonical(
            &id,
            &object_id,
            &pinned_version,
            &author,
            &body_hash,
            &prev_hash,
        );
        let sig = state
            .default_home
            .carrier_signing_key()
            .sign(canonical.as_bytes());
        let signature = hex_encode(&sig.to_bytes());
        let entry_hash = blake3_hex(format!("{canonical}\0{signature}").as_bytes());

        let post = ServerTalkPost {
            id,
            object_id: object_id.clone(),
            pinned_version,
            author,
            body: Some(body),
            body_hash,
            signature,
            prev_hash,
            entry_hash,
            redacted: false,
            tombstone: None,
        };
        let out = post.to_json();
        eng.server_posts.push(post.clone());
        eng.server_changelogs
            .entry(object_id)
            .or_default()
            .push(post);
        out
    };
    if doc_inserted
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_KNOWLEDGE)
            .await
    {
        return resp;
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "post": out }))
}

#[derive(Debug, Deserialize)]
struct ServerTalkListQuery {
    object_id: Option<String>,
}

async fn api_talk_list(
    State(state): State<AppState>,
    Query(query): Query<ServerTalkListQuery>,
) -> Response {
    let tc = &state.default_home.routes_state().talk_collab;
    let eng = tc
        .talk_engine
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let posts: Vec<Value> = eng
        .server_posts
        .iter()
        .filter(|p| {
            query
                .object_id
                .as_deref()
                .is_none_or(|oid| p.object_id == oid)
        })
        .map(ServerTalkPost::to_json)
        .collect();
    json_nosniff(StatusCode::OK, json!({ "ok": true, "posts": posts }))
}

#[derive(Debug, Deserialize)]
struct ServerTalkSupersedeReq {
    target_post_id: String,
    author: String,
    object_id: String,
}

async fn api_talk_supersede(
    State(state): State<AppState>,
    Json(req): Json<ServerTalkSupersedeReq>,
) -> Response {
    let tc = &state.default_home.routes_state().talk_collab;
    let eng = tc
        .talk_engine
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(orig) = eng.server_posts.iter().find(|p| p.id == req.target_post_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "post_not_found" }),
        );
    };
    if orig.author != req.author || orig.object_id != req.object_id {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "supersede_forbidden" }),
        );
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true, "superseded": orig.id }))
}

#[derive(Debug, Deserialize)]
struct ServerTalkRedactReq {
    post_id: String,
}

async fn api_talk_redact(
    State(state): State<AppState>,
    Json(req): Json<ServerTalkRedactReq>,
) -> Response {
    let out = {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut eng = tc
            .talk_engine
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(post) = eng
            .server_posts
            .iter_mut()
            .find(|p| p.id == req.post_id)
        else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "post_not_found" }),
            );
        };
        post.body = None;
        post.redacted = true;
        post.tombstone = Some(json!({ "reason": "redacted" }));
        let object_id = post.object_id.clone();
        let out = post.to_json();

        if let Some(chain) = eng.server_changelogs.get_mut(&object_id)
            && let Some(chain_entry) = chain.iter_mut().find(|p| p.id == req.post_id)
        {
            chain_entry.body = None;
            chain_entry.redacted = true;
            chain_entry.tombstone = Some(json!({ "reason": "redacted" }));
        }
        out
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "entry": out }))
}

#[derive(Debug, Deserialize)]
struct ServerTalkVerifyReq {
    entries: Option<Vec<Value>>,
    object_id: Option<String>,
}

async fn api_talk_verify_chain(
    State(state): State<AppState>,
    Json(req): Json<ServerTalkVerifyReq>,
) -> Response {
    let tc = &state.default_home.routes_state().talk_collab;
    let entries: Vec<Value> = if let Some(list) = req.entries {
        list
    } else {
        let Some(oid) = req
            .object_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "missing_object_id" }),
            );
        };
        tc.talk_engine
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .server_changelogs
            .get(oid)
            .map(|c| c.iter().map(ServerTalkPost::to_json).collect())
            .unwrap_or_default()
    };

    let vk = state.default_home.carrier_signing_key().verifying_key();
    let mut expected_prev = "0".repeat(64);
    for entry in &entries {
        let prev = entry.get("prev_hash").and_then(Value::as_str).unwrap_or("");
        if prev != expected_prev {
            return json_nosniff(
                StatusCode::OK,
                json!({ "ok": false, "error": "chain_gap_or_tamper" }),
            );
        }
        let id = entry.get("id").and_then(Value::as_str).unwrap_or("");
        let object_id = entry.get("object_id").and_then(Value::as_str).unwrap_or("");
        let pinned = entry
            .get("pinned_version")
            .and_then(Value::as_str)
            .unwrap_or("");
        let author = entry.get("author").and_then(Value::as_str).unwrap_or("");
        let body_hash = entry.get("body_hash").and_then(Value::as_str).unwrap_or("");
        if [id, object_id, pinned, author, body_hash, prev]
            .iter()
            .any(|f| f.contains('\0'))
        {
            return json_nosniff(
                StatusCode::OK,
                json!({ "ok": false, "error": "chain_tamper_detected" }),
            );
        }
        let is_redacted = entry.get("redacted").and_then(Value::as_bool) == Some(true);
        let body_ok = match entry.get("body") {
            Some(Value::String(b)) => blake3_hex(b.as_bytes()) == body_hash,
            Some(Value::Null) | None => is_redacted,
            Some(_) => false,
        };
        if !body_ok {
            return json_nosniff(
                StatusCode::OK,
                json!({ "ok": false, "error": "chain_tamper_detected" }),
            );
        }
        let sig_hex = entry.get("signature").and_then(Value::as_str).unwrap_or("");
        let entry_hash = entry
            .get("entry_hash")
            .and_then(Value::as_str)
            .unwrap_or("");

        let canonical = server_talk_canonical(id, object_id, pinned, author, body_hash, prev);
        let sig_ok = hex_decode(sig_hex)
            .and_then(|bytes| <[u8; 64]>::try_from(bytes).ok())
            .is_some_and(|arr| {
                let sig = Signature::from_bytes(&arr);
                vk.verify_strict(canonical.as_bytes(), &sig).is_ok()
            });
        let expected_entry_hash = blake3_hex(format!("{canonical}\0{sig_hex}").as_bytes());
        if !sig_ok || expected_entry_hash != entry_hash {
            return json_nosniff(
                StatusCode::OK,
                json!({ "ok": false, "error": "chain_tamper_detected" }),
            );
        }
        entry_hash.clone_into(&mut expected_prev);
    }

    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "verified_count": entries.len() }),
    )
}

// =============================================================================
// Collab (`/api/collab/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct CollabObsidianReq {
    markdown: String,
}

async fn api_collab_obsidian(Json(req): Json<CollabObsidianReq>) -> Response {
    let lines: Vec<&str> = req.markdown.split('\n').collect();
    let (has_frontmatter, frontmatter, body) = if lines
        .first()
        .is_some_and(|l| l.trim_end_matches('\r') == "---")
    {
        let closing = lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| l.trim_end_matches('\r') == "---")
            .map(|(i, _)| i);
        if let Some(end_idx) = closing {
            (
                true,
                Some(lines[1..end_idx].join("\n")),
                lines[end_idx + 1..].join("\n"),
            )
        } else {
            (false, None, req.markdown.clone())
        }
    } else {
        (false, None, req.markdown.clone())
    };
    let wikilinks = extract_wikilinks(&body);
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "has_frontmatter": has_frontmatter,
            "frontmatter": frontmatter,
            "body": body,
            "wikilinks": wikilinks,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CollabJiraLinkReq {
    from: String,
    to: String,
}

async fn api_collab_jira_link(
    State(state): State<AppState>,
    Json(req): Json<CollabJiraLinkReq>,
) -> Response {
    let inserted = {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut collab = tc.collab.write().unwrap_or_else(PoisonError::into_inner);
        if req.from == req.to {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({ "ok": false, "error": "dag_cycle_detected" }),
            );
        }
        // Iterative DFS from `to` checking if `from` is reachable
        let mut stack = vec![req.to.as_str()];
        let mut visited = HashSet::new();
        while let Some(cur) = stack.pop() {
            if cur == req.from {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "dag_cycle_detected" }),
                );
            }
            if !visited.insert(cur) {
                continue;
            }
            for (src, dst) in &collab.jira_edges {
                if src == cur {
                    stack.push(dst.as_str());
                }
            }
        }
        let exists = collab
            .jira_edges
            .iter()
            .any(|(src, dst)| src == &req.from && dst == &req.to);
        if !exists {
            collab.jira_edges.push((req.from.clone(), req.to.clone()));
        }
        !exists
    };
    if inserted
        && let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_TALK_COLLAB)
            .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "linked": [req.from, req.to] }),
    )
}

#[derive(Debug, Deserialize)]
struct CollabMindmapReparentReq {
    node: String,
    new_parent: String,
}

async fn api_collab_mindmap_reparent(
    State(state): State<AppState>,
    Json(req): Json<CollabMindmapReparentReq>,
) -> Response {
    {
        let tc = &state.default_home.routes_state().talk_collab;
        let mut collab = tc.collab.write().unwrap_or_else(PoisonError::into_inner);
        if req.node == req.new_parent {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({ "ok": false, "error": "mindmap_cycle_detected" }),
            );
        }
        let mut cursor = Some(req.new_parent.as_str());
        let mut visited = HashSet::new();
        while let Some(cur) = cursor {
            if cur == req.node {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "mindmap_cycle_detected" }),
                );
            }
            if !visited.insert(cur) {
                break;
            }
            cursor = collab
                .mindmap_parent
                .get(cur)
                .and_then(Option::as_deref);
        }
        collab
            .mindmap_parent
            .insert(req.node.clone(), Some(req.new_parent.clone()));
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "node": req.node, "parent": req.new_parent }),
    )
}

#[derive(Debug, Deserialize)]
struct CollabCrosspostReq {
    target_app: String,
    quote_text: String,
}

async fn api_collab_crosspost(Json(req): Json<CollabCrosspostReq>) -> Response {
    let digest = ContentId::of_bytes(HashProfile::RawBlake3_256, req.quote_text.as_bytes())
        .map_or_else(
            |_err| format!("raw-blake3-256.{}", blake3_hex(req.quote_text.as_bytes())),
            |cid| {
                let rendered = cid.to_string();
                rendered
                    .strip_prefix("content/")
                    .unwrap_or(&rendered)
                    .to_owned()
            },
        );
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "target_app": req.target_app,
            "verb": "quote",
            "snapshot": { "digest": digest },
        }),
    )
}

// =============================================================================
// Stateful D2 Transclusion API (`/api/d2/render`, `/api/d2/grant`, `/api/d2/revoke`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct D2RenderQuery {
    note: Option<String>,
    viewer: Option<String>,
    nested: Option<String>,
    grant_id: Option<String>,
    pinned_hash: Option<String>,
}

async fn api_d2_render(
    State(state): State<AppState>,
    Query(query): Query<D2RenderQuery>,
) -> Response {
    let Some(note) = query
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "note_unavailable" }),
        );
    };
    let viewer = query.viewer.as_deref().unwrap_or("outsider");
    let is_nested = query.nested.as_deref() == Some("true");

    let routes = state.default_home.routes_state();
    let Some((note_owner, slot_contexts)) = routes.knowledge.d2_inspect_note_embeds(&note, viewer)
    else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "note_unavailable" }),
        );
    };

    let tc = &routes.talk_collab;
    let grants = tc
        .d2_grants
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let revoked_access = tc
        .d2_revoked_access
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let now_ms = unix_now_ms();
    let mut transclusions = Vec::with_capacity(slot_contexts.len());
    let mut embedder_revoked_unaffected = false;

    for slot in &slot_contexts {
        if is_nested {
            // D2 A8: delegated grants are NEVER honored for nested transclusions.
            let outer_readable = slot.target.as_ref().is_some_and(|t| {
                slot.viewer_can_read
                    && !revoked_access.contains(&(t.id.clone(), viewer.to_owned()))
            });
            if !outer_readable || slot.nested_targets.is_empty() {
                transclusions.push(json!({ "state": "unavailable" }));
                continue;
            }
            for (inner_opt, inner_can_read) in &slot.nested_targets {
                if let Some(inner) = inner_opt
                    && *inner_can_read
                    && !revoked_access.contains(&(inner.id.clone(), viewer.to_owned()))
                {
                    transclusions.push(json!({
                        "state": "available",
                        "target": inner.id,
                        "title": inner.title,
                        "body": inner.body,
                        "pinned_hash": inner.pinned_hash,
                        "access": "direct",
                    }));
                } else {
                    transclusions.push(json!({ "state": "unavailable" }));
                }
            }
            continue;
        }

        let Some(ref target) = slot.target else {
            transclusions.push(json!({ "state": "unavailable" }));
            continue;
        };

        let viewer_revoked_on_target =
            revoked_access.contains(&(target.id.clone(), viewer.to_owned()));
        let embedder_revoked_on_target = revoked_access
            .contains(&(target.id.clone(), note_owner.clone()))
            || grants.values().any(|g| {
                g.object_id == target.id
                    && g.embedder_id == note_owner
                    && g.recipient_id == note_owner
                    && g.revoked
            });

        if slot.viewer_can_read && !viewer_revoked_on_target {
            if embedder_revoked_on_target {
                embedder_revoked_unaffected = true;
            }
            transclusions.push(json!({
                "state": "available",
                "target": target.id,
                "title": target.title,
                "body": target.body,
                "pinned_hash": target.pinned_hash,
                "access": "direct",
            }));
            continue;
        }

        if let Some(gid) = query.grant_id.as_deref()
            && let Some(grant) = grants.get(gid)
            && !grant.revoked
            && now_ms <= grant.expires_at_ms
            && !grant.nested_allowed
            && grant.object_id == target.id
            && (grant.note_id.is_empty() || grant.note_id == note)
            && grant.recipient_id == viewer
            && !viewer_revoked_on_target
            && query
                .pinned_hash
                .as_deref()
                .is_none_or(|ph| ph == grant.pinned_hash)
        {
            if embedder_revoked_on_target {
                embedder_revoked_unaffected = true;
            }
            transclusions.push(json!({
                "state": "available",
                "target": grant.object_id,
                "title": grant.pinned_title,
                "body": grant.pinned_body,
                "pinned_hash": grant.pinned_hash,
                "pinned_version": grant.pinned_version,
                "grant_id": grant.grant_id,
                "grantor": grant.grantor,
                "issued_at_ms": grant.issued_at_ms,
                "access": "delegated_snapshot",
            }));
            continue;
        }

        transclusions.push(json!({ "state": "unavailable" }));
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "note": note,
            "grants_off_by_default": true,
            "embedder_revoked_unaffected": embedder_revoked_unaffected,
            "transclusions": transclusions,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct D2GrantReq {
    mode: String,
    grantor_role: String,
    window_days: i64,
    note_id: Option<String>,
    #[serde(alias = "target_id")]
    object_id: Option<String>,
    pinned_hash: Option<String>,
    pinned_version: Option<String>,
    embedder_id: Option<String>,
    #[serde(alias = "viewer")]
    recipient_id: Option<String>,
    grantor: Option<String>,
}

async fn api_d2_grant(State(state): State<AppState>, Json(req): Json<D2GrantReq>) -> Response {
    if req.mode == "live" {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "live_embed_grant_forbidden" }),
        );
    }
    if req.mode != "snapshot" {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_grant_mode" }),
        );
    }
    if req.grantor_role != "manager" {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "grantor_not_manager" }),
        );
    }
    if req.window_days > 7 {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "grant_window_exceeds_7_days" }),
        );
    }
    if req.window_days < 1 {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "grant_window_invalid" }),
        );
    }

    let routes = state.default_home.routes_state();
    let req_object_id = req
        .object_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_grantor = req
        .grantor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_pinned_hash = req
        .pinned_hash
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (object_id, pinned_hash, pinned_version, pinned_body, pinned_title, grantor) =
        if let Some(oid) = req_object_id {
            let Some(target) = routes.knowledge.d2_lookup_object(oid) else {
                return json_nosniff(
                    StatusCode::NOT_FOUND,
                    json!({ "ok": false, "error": "target_not_found" }),
                );
            };
            if let Some(g) = req_grantor
                && g != target.owner
                && !target.managers.iter().any(|m| m == g)
            {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "grantor_not_manager" }),
                );
            }
            if let Some(ph) = req_pinned_hash
                && ph != target.pinned_hash
            {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "pin_hash_mismatch" }),
                );
            }
            let version = req
                .pinned_version
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or(target.version);
            let grantor_name = req_grantor.map_or(target.owner, str::to_owned);
            (
                target.id,
                target.pinned_hash,
                version,
                target.pinned_snapshot_body,
                target.title,
                grantor_name,
            )
        } else {
            let ph = req_pinned_hash.map_or_else(|| blake3_hex(b""), str::to_owned);
            let version = req
                .pinned_version
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "v1".to_owned());
            let grantor_name = req_grantor.unwrap_or("manager").to_owned();
            (
                String::new(),
                ph,
                version,
                String::new(),
                String::new(),
                grantor_name,
            )
        };

    let tc = &routes.talk_collab;
    let seq = tc.next_d2_grant_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let grant_id = format!("d2g-{seq}");
    let issued_at_ms = unix_now_ms();
    let window_ms = u64::try_from(req.window_days)
        .unwrap_or(1)
        .saturating_mul(86_400_000);
    let expires_at_ms = issued_at_ms.saturating_add(window_ms);
    let note_id = req.note_id.unwrap_or_default().trim().to_owned();
    let embedder_id = req.embedder_id.unwrap_or_default().trim().to_owned();
    let recipient_id = req.recipient_id.unwrap_or_default().trim().to_owned();

    let record = D2GrantRecord {
        grant_id: grant_id.clone(),
        note_id: note_id.clone(),
        object_id: object_id.clone(),
        pinned_hash: pinned_hash.clone(),
        pinned_version: pinned_version.clone(),
        pinned_body,
        pinned_title,
        embedder_id: embedder_id.clone(),
        recipient_id: recipient_id.clone(),
        grantor,
        issued_at_ms,
        expires_at_ms,
        nested_allowed: false,
        revoked: false,
    };

    {
        tc.d2_grants
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(grant_id.clone(), record);
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "granted": true,
            "grant_id": grant_id,
            "note_id": note_id,
            "object_id": object_id,
            "pinned_hash": pinned_hash,
            "pinned_version": pinned_version,
            "embedder_id": embedder_id,
            "recipient_id": recipient_id,
            "exact_pin_only": true,
            "nested_allowed": false,
            "expires_at_ms": expires_at_ms,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct D2RevokeReq {
    grant_id: Option<String>,
    object_id: Option<String>,
    subject: Option<String>,
}

async fn api_d2_revoke(State(state): State<AppState>, Json(req): Json<D2RevokeReq>) -> Response {
    let tc = &state.default_home.routes_state().talk_collab;
    let gid_opt = req
        .grant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let oid_opt = req
        .object_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let subj_opt = req
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if gid_opt.is_none() && (oid_opt.is_none() || subj_opt.is_none()) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "missing_revoke_target" }),
        );
    }

    let mut revoked_grants = 0usize;
    {
        let mut grants = tc
            .d2_grants
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(gid) = gid_opt {
            let Some(record) = grants.get_mut(gid) else {
                return json_nosniff(
                    StatusCode::NOT_FOUND,
                    json!({ "ok": false, "error": "grant_not_found" }),
                );
            };
            record.revoked = true;
            revoked_grants += 1;
        }
        if let (Some(oid), Some(subj)) = (oid_opt, subj_opt) {
            for record in grants.values_mut() {
                if record.object_id == oid && record.recipient_id == subj && !record.revoked {
                    record.revoked = true;
                    revoked_grants += 1;
                }
            }
        }
    }
    if let (Some(oid), Some(subj)) = (oid_opt, subj_opt) {
        tc.d2_revoked_access
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((oid.to_owned(), subj.to_owned()));
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_TALK_COLLAB)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "revoked": true,
            "grant_id": gid_opt,
            "object_id": oid_opt,
            "subject": subj_opt,
            "revoked_grants": revoked_grants,
        }),
    )
}

// =============================================================================
// D5 Graph Query (`/api/d5/graph/query`)
// =============================================================================

#[derive(Debug, Deserialize, Clone)]
struct D5NodeIn {
    id: String,
    ring: u32,
    label: String,
}

#[derive(Debug, Deserialize, Clone)]
struct D5EdgeIn {
    src: String,
    dst: String,
    verb: String,
    authorized: Option<bool>,
    author: Option<String>,
    target_author: Option<String>,
}

#[derive(Debug, Deserialize)]
struct D5GraphQueryReq {
    focus: String,
    viewer: Option<String>,
    radius: Option<i64>,
    budget: Option<i64>,
    verbs: Option<Vec<String>>,
    since: Option<String>,
    until: Option<String>,
    nodes: Option<Vec<D5NodeIn>>,
    edges: Option<Vec<D5EdgeIn>>,
}

/// Labels go through the D5 floor sanitiser, so C0/C1 controls, line and
/// paragraph separators, and bidi controls never reach a renderer.
fn sanitize_d5_label(raw: &str) -> String {
    sanitise(raw)
}

async fn api_d5_graph_query(
    State(state): State<AppState>,
    Json(req): Json<D5GraphQueryReq>,
) -> Response {
    if req.radius.is_some_and(|r| !(0..=4).contains(&r)) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "radius_out_of_range" }),
        );
    }
    if req.budget.is_some_and(|b| !(1..=2000).contains(&b)) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "budget_out_of_range" }),
        );
    }
    if req
        .verbs
        .as_ref()
        .is_some_and(|vs| vs.iter().any(|v| v == "supersede"))
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "verb_not_drawable" }),
        );
    }

    let viewer = req.viewer.as_deref().unwrap_or("outsider");
    let mut candidate_ids: Vec<&str> = req
        .nodes
        .as_ref()
        .map(|ns| ns.iter().map(|n| n.id.as_str()).collect())
        .unwrap_or_default();
    if let Some(ref edges) = req.edges {
        for edge in edges {
            candidate_ids.push(edge.src.as_str());
            candidate_ids.push(edge.dst.as_str());
        }
    }
    let (focus_access, denied_ids) = state
        .default_home
        .routes_state()
        .knowledge
        .d5_resolve_query(&req.focus, viewer, &candidate_ids);

    let has_inline_focus = req
        .nodes
        .as_ref()
        .is_some_and(|ns| ns.iter().any(|n| n.id == req.focus));

    let mut nodes: Vec<D5NodeIn> = match focus_access {
        D5FocusAccess::Denied => {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "focus_unavailable" }),
            );
        }
        D5FocusAccess::NotFound if !has_inline_focus => {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "focus_unavailable" }),
            );
        }
        D5FocusAccess::NotFound => req
            .nodes
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !denied_ids.contains(&n.id))
            .collect(),
        D5FocusAccess::Readable {
            title,
            readable_neighbors,
        } => {
            if let Some(inline) = req.nodes {
                inline
                    .into_iter()
                    .filter(|n| !denied_ids.contains(&n.id))
                    .collect()
            } else {
                let mut derived = vec![D5NodeIn {
                    id: req.focus.clone(),
                    ring: 0,
                    label: title,
                }];
                for (nid, ntitle) in readable_neighbors {
                    derived.push(D5NodeIn {
                        id: nid,
                        ring: 1,
                        label: ntitle,
                    });
                }
                derived
            }
        }
    };

    if let Some(max_r) = req.radius {
        let max_r_u32 = u32::try_from(max_r).unwrap_or(0);
        nodes.retain(|n| n.ring <= max_r_u32);
    }
    nodes.sort_by(|a, b| (a.ring, a.id.as_str()).cmp(&(b.ring, b.id.as_str())));
    if let Some(max_b) = req.budget {
        let max_b_usize = usize::try_from(max_b).unwrap_or(0);
        nodes.truncate(max_b_usize);
    }
    let kept_ids: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();

    let mut by_ring: BTreeMap<u32, Vec<D5NodeIn>> = BTreeMap::new();
    for node in nodes {
        by_ring.entry(node.ring).or_default().push(node);
    }

    let mut out_nodes = Vec::new();
    for (ring, ring_nodes) in by_ring {
        let len = ring_nodes.len().max(1);
        for (idx, node) in ring_nodes.into_iter().enumerate() {
            let angle = if ring == 0 {
                0usize
            } else {
                (idx * 65_536) / len
            };
            out_nodes.push(json!({
                "id": node.id,
                "ring": ring,
                "angle": angle,
                "label": sanitize_d5_label(&node.label),
            }));
        }
    }

    let mut ignored_supersedes = 0usize;
    let mut skipped_unknown_verbs = 0usize;
    let mut valid_edges: Vec<(String, String, String)> = Vec::new();
    let enforce_kept = req.radius.is_some() || req.budget.is_some();
    for edge in req.edges.unwrap_or_default() {
        match edge.verb.as_str() {
            "mention" | "reply" | "nest" | "attach" | "quote" | "embed" => {
                if denied_ids.contains(&edge.src) || denied_ids.contains(&edge.dst) {
                    continue;
                }
                if enforce_kept && (!kept_ids.contains(&edge.src) || !kept_ids.contains(&edge.dst))
                {
                    continue;
                }
                if let Some(ref allowed_verbs) = req.verbs
                    && !allowed_verbs.iter().any(|v| v == &edge.verb)
                {
                    continue;
                }
                valid_edges.push((edge.src, edge.dst, edge.verb));
            }
            "supersede" => {
                if edge.authorized == Some(false)
                    || (edge.author.is_some()
                        && edge.target_author.is_some()
                        && edge.author != edge.target_author)
                {
                    ignored_supersedes += 1;
                }
            }
            _ => {
                skipped_unknown_verbs += 1;
            }
        }
    }
    valid_edges.sort();
    let out_edges: Vec<Value> = valid_edges
        .into_iter()
        .map(|(src, dst, verb)| json!({ "src": src, "dst": dst, "verb": verb }))
        .collect();

    let claims_untrusted = req.since.is_some() || req.until.is_some();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "focus": req.focus,
            "nodes": out_nodes,
            "edges": out_edges,
            "ignored_supersedes": ignored_supersedes,
            "skipped_unknown_verbs": skipped_unknown_verbs,
            "claims_untrusted": claims_untrusted,
        }),
    )
}

// =============================================================================
// D5 Frame (`/api/d5/frame`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct D5FrameReq {
    viewer: Option<String>,
    #[serde(flatten)]
    query: QueryIn,
}

/// Build a D5 frame over the core graph with `id_core`'s frame builder: the
/// same layout, cuts and floor lines as the design's reference. A focus the
/// viewer can't read answers exactly like a missing one.
async fn api_d5_frame(State(state): State<AppState>, Json(req): Json<D5FrameReq>) -> Response {
    let viewer = req.viewer.as_deref().unwrap_or("outsider");
    let data = state
        .default_home
        .routes_state()
        .knowledge
        .d5_link_graph(viewer);
    let graph = Graph::new(data);
    match build_frame(&graph, viewer, &req.query) {
        Ok(mut frame) => {
            let floor = floor_lines(&frame);
            for node in &mut frame.nodes {
                node.label = sanitise(&node.label);
            }
            json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "frame": frame, "floor": floor }),
            )
        }
        Err(err) => {
            let status = if err == FrameError::FocusUnavailable {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            json_nosniff(status, json!({ "ok": false, "error": err.code() }))
        }
    }
}

// =============================================================================
// D4 export of what a viewer sees (`/api/d5/export`)
// =============================================================================

/// D4 entry kinds the core app carries (the PoC's `CONTENT, LINK = 1, 2`).
const D4_KIND_CONTENT: u8 = 1;
const D4_KIND_LINK: u8 = 2;

#[derive(Debug, Deserialize)]
struct D5ExportReq {
    viewer: Option<String>,
    focus: String,
    creator_identity: Option<String>,
    created_at: Option<u64>,
}

/// Carry what `viewer` sees around `focus` as one signed D4 `IDBUNDLE` v1.
///
/// The subgraph is the PoC's (`core_app.export_bundle`): every object behind
/// the frame's nodes at the widest radius, every link behind its edges, and
/// the readable supersede chains that join them. Each entry is the object's
/// canonical JSON. Nothing the viewer cannot read is carried, because the
/// frame never names it; a focus the viewer can't read answers like a
/// missing one.
async fn api_d5_export(State(state): State<AppState>, Json(req): Json<D5ExportReq>) -> Response {
    let viewer = req.viewer.as_deref().unwrap_or("outsider");
    let data = state
        .default_home
        .routes_state()
        .knowledge
        .d5_link_graph(viewer);
    let graph = Graph::new(data.clone());
    let query = QueryIn {
        focus: req.focus,
        radius: Some(i64::from(MAX_RADIUS)),
        ..QueryIn::default()
    };
    let frame = match build_frame(&graph, viewer, &query) {
        Ok(frame) => frame,
        Err(err) => {
            let status = if err == FrameError::FocusUnavailable {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            return json_nosniff(status, json!({ "ok": false, "error": err.code() }));
        }
    };
    let mut carried: HashSet<String> = HashSet::new();
    for node in &frame.nodes {
        carried.insert(node.id.clone());
        carried.insert(node.shows.clone());
    }
    for edge in &frame.edges {
        let link = edge
            .id
            .rsplit_once('/')
            .map_or(edge.id.as_str(), |(link, _)| link);
        carried.insert(link.to_owned());
    }
    // Whole readable supersede chains, and the supersede links that join them.
    loop {
        let mut grew = false;
        for link in &data.links {
            if link.verb != "supersede" || !graph.readable(viewer, &link.object_id) {
                continue;
            }
            let ends = [&link.source, &link.target];
            if !ends.iter().any(|end| carried.contains(end.as_str())) {
                continue;
            }
            for id in [&link.object_id, &link.source, &link.target] {
                if graph.readable(viewer, id) && carried.insert(id.clone()) {
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    let mut entries: Vec<(String, u8, Value)> = Vec::new();
    for object in &data.objects {
        if carried.contains(&object.object_id) && graph.readable(viewer, &object.object_id) {
            let mut item = json!({
                "object_id": object.object_id,
                "kind": object.kind,
                "author": object.author,
                "area": object.area,
                "created_claim": object.created_claim,
            });
            if let Some(title) = &object.title {
                item["title"] = json!(title);
            }
            if let Some(body) = &object.body {
                item["body"] = json!(body);
            }
            entries.push((object.object_id.clone(), D4_KIND_CONTENT, item));
        }
    }
    for link in &data.links {
        if carried.contains(&link.object_id)
            && graph.readable(viewer, &link.object_id)
            && carried.contains(&link.source)
            && carried.contains(&link.target)
        {
            let item = json!({
                "object_id": link.object_id,
                "verb": link.verb,
                "source": link.source,
                "target": link.target,
                "author": link.author,
                "area": link.area,
                "created_claim": link.created_claim,
            });
            entries.push((link.object_id.clone(), D4_KIND_LINK, item));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.dedup_by(|a, b| a.0 == b.0);
    let object_ids: Vec<&str> = entries.iter().map(|(id, _, _)| id.as_str()).collect();
    let payloads: Vec<(u8, Vec<u8>)> = entries
        .iter()
        .map(|(_, kind, item)| (*kind, canonical_json(item).into_bytes()))
        .collect();
    let creator = req
        .creator_identity
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("did:id:local");
    let created_at = req.created_at.unwrap_or_else(unix_now_ms);
    match pack_idbundle_v1(
        state.default_home.carrier_signing_key(),
        creator,
        created_at,
        &payloads,
        &[],
    ) {
        Ok(packed) => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "bundle_b64": BASE64_STD.encode(&packed.bytes),
                "bundle_uri": packed.bundle_uri,
                "manifest_digest": packed.manifest_digest,
                "object_count": packed.object_digests.len(),
                "object_ids": object_ids,
            }),
        ),
        Err(code) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": code }),
        ),
    }
}

// =============================================================================
// D4 import into the core graph (`/api/d5/import`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct D5ImportReq {
    bundle_b64: String,
    /// Who is importing; everything imported becomes theirs alone.
    actor: Option<String>,
}

/// Check one carried entry has the string fields the core graph needs, and
/// that any other field it names is the type the core graph would read.
fn d5_import_entry(kind: u8, payload: &[u8]) -> Option<Value> {
    let value: Value = serde_json::from_slice(payload).ok()?;
    let is_text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    let text_or_absent = |key: &str| value.get(key).is_none_or(Value::is_string);
    let ok = match kind {
        D4_KIND_CONTENT => {
            is_text("object_id") && ["kind", "title", "body"].into_iter().all(text_or_absent)
        }
        D4_KIND_LINK => ["object_id", "verb", "source", "target"]
            .into_iter()
            .all(is_text),
        _ => false,
    };
    ok.then_some(value)
}

/// Take a signed D4 `IDBUNDLE` v1 into the core graph as `actor`'s own.
///
/// The bundle is verified first, and every content and link entry is
/// checked, before anything changes: a bad signature, a broken digest or one
/// malformed entry imports nothing. Entries of other kinds are counted and
/// left out. `KnowledgeState::import_d5_entries` says what is taken in and
/// what is kept or left out.
async fn api_d5_import(State(state): State<AppState>, Json(req): Json<D5ImportReq>) -> Response {
    let Some(actor) = req
        .actor
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "actor_required" }),
        );
    };
    let Ok(bytes) = BASE64_STD.decode(req.bundle_b64.as_bytes()) else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_base64" }),
        );
    };
    let verified = match verify_idbundle_v1(&bytes) {
        Ok(verified) => verified,
        Err(code) => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": code }),
            );
        }
    };
    let mut objects = Vec::new();
    let mut links = Vec::new();
    let mut other_entries = 0usize;
    for (kind, payload) in &verified.payloads {
        if !matches!(*kind, D4_KIND_CONTENT | D4_KIND_LINK) {
            other_entries += 1;
            continue;
        }
        let Some(entry) = d5_import_entry(*kind, payload) else {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "entry_malformed" }),
            );
        };
        if *kind == D4_KIND_CONTENT {
            objects.push(entry);
        } else {
            links.push(entry);
        }
    }
    let kn = &state.default_home.routes_state().knowledge;
    let mut body = kn.import_d5_entries(actor, &objects, &links);
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_KNOWLEDGE)
        .await
    {
        return resp;
    }
    body["ok"] = json!(true);
    body["bundle_uri"] = json!(verified.bundle_uri);
    body["creator_identity"] = json!(verified.creator_identity);
    body["other_entries"] = json!(other_entries);
    json_nosniff(StatusCode::OK, body)
}

// =============================================================================
// Core graph app page (`/apps/graph`)
// =============================================================================

const D5_GRAPH_RENDERER_JS: &str = include_str!("d5_graph_renderer.js");
const D5_GRAPH_BOOT_JS: &str = include_str!("d5_graph_boot.js");
const D5_GRAPH_ORGANISE_JS: &str = include_str!("d5_graph_organise.js");
const D5_GRAPH_PAGE_CSP: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; \
                                 style-src 'unsafe-inline'; frame-ancestors 'none'; \
                                 base-uri 'none'; form-action 'none'";
const D5_GRAPH_WIDTH: u32 = 640;
const D5_GRAPH_HEIGHT: u32 = 480;

#[derive(Debug, Deserialize)]
struct D5GraphPageQuery {
    focus: Option<String>,
    viewer: Option<String>,
}

/// The organising and discovery panel under the graph (#14037): what the
/// selection links from, the collection and link controls, and the change
/// list. It is static markup; `organise.js` binds it to the core-graph API.
/// There is no `<form>`, because the page's CSP posts no forms: every
/// control is a `type="button"` the script handles.
fn d5_graph_organise_panel() -> String {
    let verbs = CORE_GRAPH_LINK_VERBS
        .iter()
        .fold(String::new(), |mut out, verb| {
            let _ = write!(out, "<option value=\"{verb}\">{verb}</option>");
            out
        });
    format!(
        "<section id=\"organise\" aria-label=\"organise\">\
         <h2>Selected</h2><p id=\"selected\">Nothing selected.</p>\
         <h2>What links here</h2><ul id=\"backlinks\"></ul>\
         <h2>Composed view</h2><div id=\"composed\"></div>\
         <h2>Organise</h2>\
         <p><label>Collection <input id=\"collection-id\" autocomplete=\"off\"></label> \
         <button type=\"button\" id=\"collect\">Add to collection</button> \
         <button type=\"button\" id=\"new-collection\">Start collection</button></p>\
         <p><label>Link as <select id=\"link-verb\">{verbs}</select></label> \
         <label>to <input id=\"link-target\" autocomplete=\"off\"></label> \
         <button type=\"button\" id=\"link\">Link</button></p>\
         <p id=\"organise-status\" role=\"status\" aria-live=\"polite\"></p>\
         <h2>Carry</h2>\
         <p><button type=\"button\" id=\"export\">Export as bundle</button> \
         <button type=\"button\" id=\"import\">Import bundle</button></p>\
         <p><label>Bundle <textarea id=\"bundle\" rows=\"3\" cols=\"60\" \
         spellcheck=\"false\"></textarea></label></p>\
         <h2>What changed</h2>\
         <p><button type=\"button\" id=\"changes-more\">Check for changes</button></p>\
         <ol id=\"changes\"></ol></section>"
    )
}

/// The core graph app: the shared D5 renderer over frames from
/// `/api/d5/frame`, with the organising panel under it. The page itself
/// carries only the focus and viewer; its scripts are same-origin files,
/// so the CSP allows no inline script.
async fn d5_graph_page(Query(query): Query<D5GraphPageQuery>) -> Response {
    let data = json!({
        "focus": query.focus.unwrap_or_else(|| "pub-focus".to_owned()),
        "viewer": query.viewer.unwrap_or_else(|| "outsider".to_owned()),
        "width": D5_GRAPH_WIDTH,
        "height": D5_GRAPH_HEIGHT,
    });
    let data = escape_json_for_script(&data.to_string());
    let panel = d5_graph_organise_panel();
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Graph</title>\
         <style>svg{{max-width:100%;height:auto}}line{{stroke:#888}}\
         g.selected circle{{stroke:#000;stroke-width:2}}circle{{fill:#36c}}\
         g.focus circle{{fill:#c63}}</style></head><body><h1>Graph</h1>\
         <svg id=\"graph\" viewBox=\"0 0 {D5_GRAPH_WIDTH} {D5_GRAPH_HEIGHT}\" tabindex=\"0\" \
         role=\"application\" aria-label=\"graph: arrow keys move, Enter opens, f focuses\" \
         aria-describedby=\"floor\"></svg>\
         <p id=\"status\" role=\"status\" aria-live=\"polite\"></p><pre id=\"floor\"></pre>\
         {panel}\
         <script id=\"graph-data\" type=\"application/json\">{data}</script>\
         <script src=\"/apps/graph/renderer.js\"></script>\
         <script src=\"/apps/graph/organise.js\"></script>\
         <script src=\"/apps/graph/boot.js\"></script></body></html>\n"
    );
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, D5_GRAPH_PAGE_CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        html,
    )
        .into_response()
}

fn d5_graph_script(body: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

async fn d5_graph_renderer_js() -> Response {
    d5_graph_script(D5_GRAPH_RENDERER_JS)
}

async fn d5_graph_boot_js() -> Response {
    d5_graph_script(D5_GRAPH_BOOT_JS)
}

async fn d5_graph_organise_js() -> Response {
    d5_graph_script(D5_GRAPH_ORGANISE_JS)
}
