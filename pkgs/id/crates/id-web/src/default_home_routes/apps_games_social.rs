//! Playable board games, board game lifecycle, IRC chat, and phpBB forum HTTP routes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use id_core::freshness::FreshnessVerdict;
use id_core::social_object::{DEFAULT_MAX_DEPTH, SOCIAL_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::templates::html_escape;

use super::NS_GAMES_SOCIAL;
use super::apps_common::{
    html_nosniff, issue_freshness_token_json, json_nosniff, parse_ed25519_pubkey,
    parse_form_urlencoded, sha256_hex, verify_ed25519_canonical, verify_freshness_token_json,
};

const fn default_counter_one() -> u64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoardParticipant {
    author: String,
    role: String,
    pubkey: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavePointRec {
    author: String,
    pubkey: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoardGameRecord {
    id: String,
    post: Value,
    author: String,
    author_pubkey: String,
    package_hash: String,
    package_version: String,
    #[serde(default)]
    participants: Vec<BoardParticipant>,
    #[serde(default)]
    accepted_by: Option<String>,
    #[serde(default)]
    accepted_pubkey: Option<String>,
    #[serde(default)]
    turns: Vec<Value>,
    #[serde(default)]
    save_points: HashMap<String, SavePointRec>,
    #[serde(default)]
    handoffs: Vec<Value>,
    #[serde(default)]
    forks: Vec<Value>,
    #[serde(default)]
    host_outcomes: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IrcMessage {
    object_id: String,
    author: String,
    text: String,
    #[serde(default)]
    verb: Option<String>,
    #[serde(default)]
    link: Option<Value>,
    #[serde(default)]
    attachment_render: Option<Value>,
    root: String,
    causal_depth: usize,
    created_claim: u64,
}

impl IrcMessage {
    fn to_json(&self) -> Value {
        json!({
            "object_id": self.object_id,
            "author": self.author,
            "text": self.text,
            "verb": self.verb,
            "link": self.link,
            "attachment_render": self.attachment_render,
            "root": self.root,
            "causal_depth": self.causal_depth,
            "created_claim": self.created_claim,
        })
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct IrcChannel {
    #[serde(default)]
    members: BTreeSet<String>,
    #[serde(default)]
    store: Vec<IrcMessage>,
    #[serde(default)]
    messages: Vec<IrcMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PhpbbBoard {
    id: String,
    name: String,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    themes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PhpbbPost {
    object_id: String,
    post_number: usize,
    author: String,
    created_claim: u64,
    #[serde(default)]
    parent_ref: Option<String>,
    #[serde(default)]
    succeeds_ref: Option<String>,
    #[serde(default)]
    quote_digest: Option<String>,
    body: String,
    #[serde(default)]
    tombstoned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PhpbbTopic {
    object_id: String,
    board: String,
    author: String,
    created_claim: u64,
    title: String,
    body: String,
    content_ref: String,
    version: u64,
    #[serde(default)]
    tombstone_rev: u64,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    posts: Vec<PhpbbPost>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PhpbbState {
    #[serde(default)]
    boards: BTreeMap<String, PhpbbBoard>,
    #[serde(default)]
    themes: BTreeSet<String>,
    #[serde(default)]
    topics: BTreeMap<String, PhpbbTopic>,
    #[serde(default)]
    audit_log: Vec<Value>,
    #[serde(default)]
    seq: u64,
}

impl Default for PhpbbState {
    fn default() -> Self {
        let mut boards = BTreeMap::new();
        boards.insert(
            "general".to_owned(),
            PhpbbBoard {
                id: "general".to_owned(),
                name: "General Discussion".to_owned(),
                parent: None,
                themes: vec!["default".to_owned()],
            },
        );
        let mut themes = BTreeSet::new();
        themes.insert("default".to_owned());
        themes.insert("classic-blue".to_owned());
        Self {
            boards,
            themes,
            topics: BTreeMap::new(),
            audit_log: Vec::new(),
            seq: 0,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct GamesSocialStateSnap {
    #[serde(default)]
    board_games: BTreeMap<String, BoardGameRecord>,
    #[serde(default = "default_counter_one")]
    next_gp: u64,
    #[serde(default = "default_counter_one")]
    next_sp: u64,
    #[serde(default = "default_counter_one")]
    next_turn: u64,
    #[serde(default)]
    irc_channels: BTreeMap<String, IrcChannel>,
    #[serde(default = "default_counter_one")]
    next_irc_seq: u64,
    #[serde(default)]
    phpbb: PhpbbState,
}

/// Per-`AppState` mutable state for board games, IRC chat, and phpBB forums.
#[derive(Debug)]
pub(crate) struct GamesSocialState {
    board_games: RwLock<HashMap<String, BoardGameRecord>>,
    next_gp: AtomicU64,
    next_sp: AtomicU64,
    next_turn: AtomicU64,
    irc_channels: RwLock<HashMap<String, IrcChannel>>,
    next_irc_seq: AtomicU64,
    phpbb: RwLock<PhpbbState>,
}

impl Default for GamesSocialState {
    fn default() -> Self {
        let mut channels = HashMap::new();
        channels.insert("#general".to_owned(), IrcChannel::default());
        Self {
            board_games: RwLock::new(HashMap::new()),
            next_gp: AtomicU64::new(1),
            next_sp: AtomicU64::new(1),
            next_turn: AtomicU64::new(1),
            irc_channels: RwLock::new(channels),
            next_irc_seq: AtomicU64::new(1),
            phpbb: RwLock::new(PhpbbState::default()),
        }
    }
}

impl GamesSocialState {
    /// Snapshot this state namespace as deterministic JSON bytes for ACID persistence.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let board_games: BTreeMap<String, BoardGameRecord> = self
            .board_games
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let next_game_post = self.next_gp.load(Ordering::Acquire);
        let next_save_point = self.next_sp.load(Ordering::Acquire);
        let next_turn = self.next_turn.load(Ordering::Acquire);
        let irc_channels: BTreeMap<String, IrcChannel> = self
            .irc_channels
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let next_irc_seq = self.next_irc_seq.load(Ordering::Acquire);
        let phpbb = self
            .phpbb
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&GamesSocialStateSnap {
            board_games,
            next_gp: next_game_post,
            next_sp: next_save_point,
            next_turn,
            irc_channels,
            next_irc_seq,
            phpbb,
        })
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snap: GamesSocialStateSnap = serde_json::from_slice(bytes)?;
        let board_games: HashMap<String, BoardGameRecord> = snap.board_games.into_iter().collect();
        let mut irc_channels: HashMap<String, IrcChannel> = snap.irc_channels.into_iter().collect();
        irc_channels.entry("#general".to_owned()).or_default();
        Ok(Self {
            board_games: RwLock::new(board_games),
            next_gp: AtomicU64::new(snap.next_gp.max(1)),
            next_sp: AtomicU64::new(snap.next_sp.max(1)),
            next_turn: AtomicU64::new(snap.next_turn.max(1)),
            irc_channels: RwLock::new(irc_channels),
            next_irc_seq: AtomicU64::new(snap.next_irc_seq.max(1)),
            phpbb: RwLock::new(snap.phpbb),
        })
    }
}

/// Build the board games, IRC, and phpBB router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Playable board games
        .route("/api/boards/games/post", post(api_boards_games_post))
        .route("/api/boards/games/accept", post(api_boards_games_accept))
        .route("/api/boards/games/turn", post(api_boards_games_turn))
        .route(
            "/api/boards/games/save-point",
            post(api_boards_games_save_point),
        )
        .route("/api/boards/games/handoff", post(api_boards_games_handoff))
        .route("/api/boards/games/fork", post(api_boards_games_fork))
        .route(
            "/api/boards/games/host-outcome",
            post(api_boards_games_host_outcome),
        )
        .route("/api/boards/games/{id}", get(api_boards_games_get))
        // T3-14 lifecycle endpoint
        .route(
            "/api/boards/game/lifecycle",
            post(api_boards_game_lifecycle),
        )
        // IRC / ID Chat
        .route("/api/irc/command", post(api_irc_command))
        .route("/api/irc/view", get(api_irc_view))
        // Forums (canonical) + phpBB (compatibility alias)
        .route("/forums/board/general", get(phpbb_board_general_html))
        .route("/api/forums/board", post(api_phpbb_board))
        .route(
            "/api/forums/theme",
            get(api_phpbb_theme_get).post(api_phpbb_theme_post),
        )
        .route("/api/forums/topic", post(api_phpbb_topic))
        .route("/api/forums/post", post(api_phpbb_post))
        .route("/api/forums/moderate", post(api_phpbb_moderate))
        .route("/api/forums/view", get(api_phpbb_view))
        .route("/api/forums/poll", post(api_phpbb_poll))
        .route("/phpbb/board/general", get(phpbb_board_general_html))
        .route("/api/phpbb/board", post(api_phpbb_board))
        .route(
            "/api/phpbb/theme",
            get(api_phpbb_theme_get).post(api_phpbb_theme_post),
        )
        .route("/api/phpbb/topic", post(api_phpbb_topic))
        .route("/api/phpbb/post", post(api_phpbb_post))
        .route("/api/phpbb/moderate", post(api_phpbb_moderate))
        .route("/api/phpbb/view", get(api_phpbb_view))
        .route("/api/phpbb/poll", post(api_phpbb_poll))
}

// =============================================================================
// Playable Board Games (`/api/boards/games/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct SignedPostReq {
    post: Value,
    signature: String,
    pubkey: String,
}

/// Cryptographically compare two Ed25519 public key representations (PEM, hex, or base64).
/// Returns `false` if either key is empty or fails to parse.
fn pubkeys_match(a: &str, b: &str) -> bool {
    matches!(
        (parse_ed25519_pubkey(a), parse_ed25519_pubkey(b)),
        (Some(ka), Some(kb)) if ka == kb
    )
}

fn extract_participants(val: &Value) -> Vec<BoardParticipant> {
    val.get("participants")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|p| BoardParticipant {
                    author: p
                        .get("author")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    role: p
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    pubkey: p
                        .get("pubkey")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn api_boards_games_post(
    State(state): State<AppState>,
    Json(req): Json<SignedPostReq>,
) -> Response {
    if !verify_ed25519_canonical(&req.post, &req.signature, &req.pubkey) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_signature" }),
        );
    }
    let author = req
        .post
        .get("author")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let package_hash = req
        .post
        .pointer("/package/hash")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let package_version = req
        .post
        .pointer("/package/version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let participants = extract_participants(&req.post);
    if participants
        .iter()
        .any(|p| p.author == author && !pubkeys_match(&req.pubkey, &p.pubkey))
    {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "author_pubkey_mismatch" }),
        );
    }

    let id = {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let requested_id = req
            .post
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let id = if let Some(explicit) = requested_id {
            if games.contains_key(explicit) {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "game_already_exists" }),
                );
            }
            explicit.to_owned()
        } else {
            loop {
                let n = gs.next_gp.fetch_add(1, Ordering::Relaxed);
                let candidate = format!("gp-{n}");
                if !games.contains_key(&candidate) {
                    break candidate;
                }
            }
        };

        let rec = BoardGameRecord {
            id: id.clone(),
            post: req.post.clone(),
            author,
            author_pubkey: req.pubkey,
            package_hash,
            package_version,
            participants,
            accepted_by: None,
            accepted_pubkey: None,
            turns: Vec::new(),
            save_points: HashMap::new(),
            handoffs: Vec::new(),
            forks: Vec::new(),
            host_outcomes: Vec::new(),
        };
        games.insert(id.clone(), rec);
        id
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "id": id, "post": req.post }),
    )
}

#[derive(Debug, Deserialize)]
struct AcceptChallengeReq {
    game_post: String,
    challenger: String,
    signature: String,
    pubkey: String,
}

async fn api_boards_games_accept(
    State(state): State<AppState>,
    Json(req): Json<AcceptChallengeReq>,
) -> Response {
    {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(&req.game_post) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        if req.challenger == game.author || pubkeys_match(&req.pubkey, &game.author_pubkey) {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "cannot_accept_own_challenge" }),
            );
        }
        if game.accepted_by.is_some() || game.accepted_pubkey.is_some() {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({ "ok": false, "error": "challenge_already_accepted" }),
            );
        }
        if game.participants.iter().any(|p| p.author != game.author) {
            let Some(seat) = game
                .participants
                .iter()
                .find(|p| p.author == req.challenger)
            else {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "challenger_not_participant" }),
                );
            };
            if !pubkeys_match(&req.pubkey, &seat.pubkey) {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "challenger_pubkey_mismatch" }),
                );
            }
        }
        let payload = json!({
            "game_post": req.game_post,
            "challenger": req.challenger,
        });
        if !verify_ed25519_canonical(&payload, &req.signature, &req.pubkey) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_signature" }),
            );
        }
        game.accepted_by = Some(req.challenger.clone());
        game.accepted_pubkey = Some(req.pubkey);
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "acceptedBy": req.challenger }),
    )
}

#[derive(Debug, Deserialize)]
struct SignedTurnReq {
    turn: Value,
    signature: String,
    pubkey: String,
}

async fn api_boards_games_turn(
    State(state): State<AppState>,
    Json(req): Json<SignedTurnReq>,
) -> Response {
    let game_post_id = req
        .turn
        .get("game_post")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (stored, competing_forks, total_turns) = {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(game_post_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        if game.participants.is_empty() {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "no_participants" }),
            );
        }
        let turn_index = usize::try_from(
            req.turn
                .get("turn_index")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        )
        .unwrap_or(0);
        let expected = &game.participants[turn_index % game.participants.len()];
        let author = req.turn.get("author").and_then(Value::as_str).unwrap_or("");
        let role = req.turn.get("role").and_then(Value::as_str).unwrap_or("");
        if author != expected.author || role != expected.role {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "wrong_turn_signer" }),
            );
        }
        if !pubkeys_match(&req.pubkey, &expected.pubkey)
            || !verify_ed25519_canonical(&req.turn, &req.signature, &expected.pubkey)
        {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "forged_turn_signature" }),
            );
        }
        let prev_turn = req
            .turn
            .get("prev_turn")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if turn_index > 0
            && let Some(ref prev_id) = prev_turn
            && !game
                .turns
                .iter()
                .any(|t| t.get("id").and_then(Value::as_str) == Some(prev_id.as_str()))
        {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "unknown_prev_turn" }),
            );
        }

        let mut stored = req.turn.clone();
        let turn_id = stored
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    let n = gs.next_turn.fetch_add(1, Ordering::Relaxed);
                    format!("turn-{n}")
                },
                str::to_owned,
            );
        if let Some(obj) = stored.as_object_mut() {
            obj.insert("id".to_owned(), Value::String(turn_id));
            obj.insert("signature".to_owned(), Value::String(req.signature));
        }
        game.turns.push(stored.clone());

        let competing_forks = game
            .turns
            .iter()
            .filter(|t| {
                let ti = t.get("turn_index").and_then(Value::as_u64).unwrap_or(0);
                let pt = t.get("prev_turn").and_then(Value::as_str);
                ti == u64::try_from(turn_index).unwrap_or(0) && pt == prev_turn.as_deref()
            })
            .count();
        (stored, competing_forks, game.turns.len())
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "turn": stored,
            "competing_forks": competing_forks,
            "total_turns": total_turns,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct SignedSavePointReq {
    save_point: Value,
    signature: String,
    pubkey: String,
}

async fn api_boards_games_save_point(
    State(state): State<AppState>,
    Json(req): Json<SignedSavePointReq>,
) -> Response {
    let game_post_id = req
        .save_point
        .get("game_post")
        .and_then(Value::as_str)
        .unwrap_or("");
    let sp_id = {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(game_post_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        if req.save_point.get("raw_state_blob").is_some() {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "raw_state_blob_forbidden" }),
            );
        }
        let sp_hash = req
            .save_point
            .pointer("/package/hash")
            .and_then(Value::as_str)
            .unwrap_or("");
        let sp_ver = req
            .save_point
            .pointer("/package/version")
            .and_then(Value::as_str)
            .unwrap_or("");
        if sp_hash != game.package_hash || sp_ver != game.package_version {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "unverified_package_mismatch" }),
            );
        }
        let sp_author = req
            .save_point
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let Some(participant) = game.participants.iter().find(|p| p.author == sp_author) else {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "save_point_author_not_participant" }),
            );
        };
        if !pubkeys_match(&req.pubkey, &participant.pubkey) {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "forged_save_point_signature" }),
            );
        }
        let bound_pubkey = participant.pubkey.clone();
        if !verify_ed25519_canonical(&req.save_point, &req.signature, &bound_pubkey) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_signature" }),
            );
        }
        let sp_id = req
            .save_point
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    let n = gs.next_sp.fetch_add(1, Ordering::Relaxed);
                    format!("sp-{n}")
                },
                str::to_owned,
            );
        if game.save_points.contains_key(&sp_id) {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({ "ok": false, "error": "save_point_already_exists" }),
            );
        }
        game.save_points.insert(
            sp_id.clone(),
            SavePointRec {
                author: sp_author,
                pubkey: bound_pubkey,
            },
        );
        sp_id
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "id": sp_id }))
}

#[derive(Debug, Deserialize)]
struct SignedHandoffReq {
    handoff: Value,
    signature: String,
    pubkey: String,
}

async fn api_boards_games_handoff(
    State(state): State<AppState>,
    Json(req): Json<SignedHandoffReq>,
) -> Response {
    let game_post_id = req
        .handoff
        .get("game_post")
        .and_then(Value::as_str)
        .unwrap_or("");
    {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(game_post_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        let sp_id = req
            .handoff
            .get("save_point")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(sp) = game.save_points.get(sp_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "save_point_not_found" }),
            );
        };
        let author = req
            .handoff
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("");
        let participant_matches = game
            .participants
            .iter()
            .any(|p| p.author == author && pubkeys_match(&req.pubkey, &p.pubkey));
        if author != sp.author || !pubkeys_match(&req.pubkey, &sp.pubkey) || !participant_matches {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "only_save_point_author_may_handoff" }),
            );
        }
        let recipient = req
            .handoff
            .get("recipient")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !game.participants.iter().any(|p| p.author == recipient) {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "recipient_not_participant" }),
            );
        }
        if !verify_ed25519_canonical(&req.handoff, &req.signature, &sp.pubkey) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_signature" }),
            );
        }
        game.handoffs.push(req.handoff.clone());
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "handoff": req.handoff }),
    )
}

#[derive(Debug, Deserialize)]
struct SignedForkReq {
    fork: Value,
    signature: String,
    pubkey: String,
}

async fn api_boards_games_fork(
    State(state): State<AppState>,
    Json(req): Json<SignedForkReq>,
) -> Response {
    let game_post_id = req
        .fork
        .get("game_post")
        .and_then(Value::as_str)
        .unwrap_or("");
    {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(game_post_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        let author = req.fork.get("author").and_then(Value::as_str).unwrap_or("");
        let Some(participant) = game
            .participants
            .iter()
            .find(|p| p.author == author && pubkeys_match(&req.pubkey, &p.pubkey))
        else {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "fork_author_not_seated" }),
            );
        };
        let fork_parts = req
            .fork
            .get("participants")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if fork_parts != game.participants.len() {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "seat_count_mismatch" }),
            );
        }
        if !verify_ed25519_canonical(&req.fork, &req.signature, &participant.pubkey) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_signature" }),
            );
        }
        game.forks.push(req.fork.clone());
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true, "fork": req.fork }))
}

#[derive(Debug, Deserialize)]
struct HostOutcomeReq {
    game_post: String,
    outcome: String,
    summary: String,
}

async fn api_boards_games_host_outcome(
    State(state): State<AppState>,
    Json(req): Json<HostOutcomeReq>,
) -> Response {
    let record = {
        let gs = &state.default_home.routes_state().games_social;
        let mut games = gs
            .board_games
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(game) = games.get_mut(&req.game_post) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "not_found" }),
            );
        };
        let record = json!({
            "game_post": req.game_post,
            "outcome": req.outcome,
            "summary": req.summary,
            "attested": false,
            "badge": "unattested",
        });
        game.host_outcomes.push(record.clone());
        record
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true, "record": record }))
}

async fn api_boards_games_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let gs = &state.default_home.routes_state().games_social;
    let games = gs
        .board_games
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(game) = games.get(&id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "id": game.id,
            "post": game.post,
            "acceptedBy": game.accepted_by,
            "turns": game.turns,
            "forks": game.forks,
            "handoffs": game.handoffs,
            "hostOutcomes": game.host_outcomes,
        }),
    )
}

// =============================================================================
// Board Game Lifecycle (`POST /api/boards/game/lifecycle`, T3-14)
// =============================================================================

async fn api_boards_game_lifecycle(Json(body): Json<Value>) -> Response {
    let op = body.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "create_post" => {
            let board = body
                .get("board")
                .and_then(Value::as_str)
                .unwrap_or("games/asteroids");
            let package = body.get("package").cloned().unwrap_or_else(|| json!({}));
            let participants = body
                .get("participants")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let genesis = body
                .get("genesis")
                .cloned()
                .unwrap_or_else(|| json!({ "seed": 1337 }));
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "auto_executed": false,
                    "game_post": {
                        "board": board,
                        "package": package,
                        "mode": "async-turns",
                        "participants": participants,
                        "genesis": genesis,
                    },
                }),
            )
        }
        "accept_challenge" => {
            let post_author = body
                .get("post_author")
                .and_then(Value::as_str)
                .unwrap_or("");
            let acceptor = body.get("acceptor").and_then(Value::as_str).unwrap_or("");
            if acceptor == post_author {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "self_accept_forbidden" }),
                );
            }
            json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "accepted_by": acceptor }),
            )
        }
        "submit_turn" => {
            let participants = body
                .get("participants")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if participants.is_empty() {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "empty_participants" }),
                );
            }
            let turn_index =
                usize::try_from(body.get("turn_index").and_then(Value::as_u64).unwrap_or(0))
                    .unwrap_or(0);
            let signer = body.get("signer").and_then(Value::as_str).unwrap_or("");
            let expected = participants[turn_index % participants.len()]
                .get("author")
                .and_then(Value::as_str)
                .unwrap_or("");
            if signer != expected {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "wrong_turn_signer",
                        "expected": expected,
                        "actual": signer,
                    }),
                );
            }
            let prev_turn = body.get("prev_turn").cloned().unwrap_or(Value::Null);
            let action = body.get("action").and_then(Value::as_str).unwrap_or("step");
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "turn_index": turn_index,
                    "signer": signer,
                    "prev_turn": prev_turn,
                    "branch_id": format!("branch-{turn_index}-{action}"),
                }),
            )
        }
        "save_point" => {
            let pkg_hash = body
                .pointer("/package/hash")
                .and_then(Value::as_str)
                .unwrap_or("");
            let pkg_ver = body
                .pointer("/package/version")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exp_hash = body
                .pointer("/expected_package/hash")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exp_ver = body
                .pointer("/expected_package/version")
                .and_then(Value::as_str)
                .unwrap_or("");
            if pkg_hash != exp_hash || pkg_ver != exp_ver {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "package_mismatch" }),
                );
            }
            if body.get("raw_state_blob").is_some() {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "raw_state_blob_forbidden" }),
                );
            }
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "save_point": {
                        "id": "sp-1",
                        "author": body.get("author").cloned().unwrap_or(Value::Null),
                        "package": body.get("package").cloned().unwrap_or_else(|| json!({})),
                        "frontier": body.get("frontier").cloned().unwrap_or(Value::Null),
                        "state_hash": body.get("state_hash").cloned().unwrap_or(Value::Null),
                    },
                }),
            )
        }
        "handoff" => {
            let actor = body.get("actor").and_then(Value::as_str).unwrap_or("");
            let sp_author = body
                .get("save_point_author")
                .and_then(Value::as_str)
                .unwrap_or("");
            if actor != sp_author {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "only_save_author_may_handoff" }),
                );
            }
            let recipient = body.get("recipient").and_then(Value::as_str).unwrap_or("");
            json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "handoff_id": "ho-1", "recipient": recipient }),
            )
        }
        "accept_handoff" => {
            let actor = body.get("actor").and_then(Value::as_str).unwrap_or("");
            let named = body
                .get("named_recipient")
                .and_then(Value::as_str)
                .unwrap_or("");
            if actor != named {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "only_named_recipient_may_accept" }),
                );
            }
            json_nosniff(StatusCode::OK, json!({ "ok": true, "accepted": true }))
        }
        "fork" => {
            let fork_author = body
                .get("fork_author")
                .and_then(Value::as_str)
                .unwrap_or("");
            let orig = body
                .get("original_participants")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let fork_parts = body
                .get("fork_participants")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let seated = orig
                .iter()
                .any(|p| p.get("author").and_then(Value::as_str) == Some(fork_author));
            if !seated {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "fork_author_must_hold_seat" }),
                );
            }
            if fork_parts.is_empty() || fork_parts.len() != orig.len() {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "seat_layout_mismatch" }),
                );
            }
            let turn_index =
                usize::try_from(body.get("turn_index").and_then(Value::as_u64).unwrap_or(0))
                    .unwrap_or(0);
            let next_signer = fork_parts[turn_index % fork_parts.len()]
                .get("author")
                .and_then(Value::as_str)
                .unwrap_or("");
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "fork": {
                        "save_point": body.get("save_point").cloned().unwrap_or(Value::Null),
                        "participants": fork_parts,
                        "next_signer": next_signer,
                    },
                }),
            )
        }
        _ => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "unknown_board_op" }),
        ),
    }
}

// =============================================================================
// IRC / ID Chat (`/api/irc/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct IrcCommandReq {
    channel: Option<String>,
    author: Option<String>,
    #[serde(default)]
    cap_write: bool,
    verb: Option<String>,
    text: Option<String>,
    link: Option<Value>,
    history_count: Option<i64>,
    object_id: Option<String>,
    created_claim: Option<u64>,
}

async fn api_irc_command(
    State(state): State<AppState>,
    Json(req): Json<IrcCommandReq>,
) -> Response {
    let gs = &state.default_home.routes_state().games_social;
    let author = req.author.unwrap_or_else(|| "alice".to_owned());
    let text = req.text.unwrap_or_default();
    let trimmed = text.trim();

    // Parse `/join <channel>` (strict word boundary)
    if let Some(rest) = trimmed.strip_prefix("/join")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        let target_ch = rest
            .split_whitespace()
            .next()
            .filter(|s| !s.is_empty())
            .map_or_else(
                || req.channel.clone().unwrap_or_else(|| "#general".to_owned()),
                str::to_owned,
            );
        let roster: Vec<String> = {
            let mut channels = gs
                .irc_channels
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let ch = channels.entry(target_ch.clone()).or_default();
            ch.members.insert(author);
            ch.members.iter().cloned().collect()
        };
        if let Err(resp) = state
            .default_home
            .persist_route_namespace(NS_GAMES_SOCIAL)
            .await
        {
            return resp;
        }
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "channel": target_ch, "roster": roster }),
        );
    }

    let channel_name = req.channel.unwrap_or_else(|| "#general".to_owned());

    // Parse `/hist N` (strict word boundary) or explicit `history_count`
    let requested_hist: Option<i64> = req.history_count.or_else(|| {
        let rest = trimmed.strip_prefix("/hist")?;
        (rest.is_empty() || rest.starts_with(char::is_whitespace))
            .then(|| rest.trim().parse::<i64>().unwrap_or(0))
    });

    if let Some(count) = requested_hist {
        if !(1..=64).contains(&count) {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": "bad_args",
                    "detail": "history count must be 1..64",
                }),
            );
        }
        let channels = gs
            .irc_channels
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let msgs: Vec<Value> = channels
            .get(&channel_name)
            .map(|ch| {
                let n = usize::try_from(count).unwrap_or(1);
                let start = ch.messages.len().saturating_sub(n);
                ch.messages[start..]
                    .iter()
                    .map(IrcMessage::to_json)
                    .collect()
            })
            .unwrap_or_default();
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "count": count, "messages": msgs }),
        );
    }

    if !req.cap_write {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "cap_denied" }),
        );
    }

    let link_verb = req
        .link
        .as_ref()
        .and_then(|l| l.get("verb"))
        .and_then(Value::as_str);
    if req.verb.as_deref() == Some("supersede") || link_verb == Some("supersede") {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "verb_not_allowed_in_chat" }),
        );
    }
    let effective_verb: Option<String> = req.verb.clone().or_else(|| link_verb.map(str::to_owned));

    let seq = gs.next_irc_seq.fetch_add(1, Ordering::Relaxed);
    let object_id = req
        .object_id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("irc-msg-{seq}"));
    let created_claim = req.created_claim.unwrap_or(seq);

    let attachment_render = req.link.as_ref().and_then(|l| {
        (l.get("verb").and_then(Value::as_str) == Some("attach")
            && l.get("fetched").and_then(Value::as_bool) == Some(false))
        .then(|| {
            json!({
                "status": "placeholder",
                "ref": l.get("target").cloned().unwrap_or(Value::Null),
            })
        })
    });

    let root = req
        .link
        .as_ref()
        .and_then(|l| l.pointer("/context/root"))
        .and_then(Value::as_str)
        .unwrap_or(object_id.as_str())
        .to_owned();

    let (stored_json, view_count, store_count) = {
        let mut channels = gs
            .irc_channels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let ch = channels.entry(channel_name).or_default();
        ch.members.insert(author.clone());

        let causal_depth = req
            .link
            .as_ref()
            .and_then(|l| l.pointer("/context/previous"))
            .and_then(Value::as_array)
            .map_or(0, |prevs| {
                let max_parent = prevs
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|pid| {
                        ch.messages
                            .iter()
                            .find(|m| m.object_id == pid)
                            .map(|m| m.causal_depth)
                    })
                    .max();
                max_parent.map_or(prevs.len(), |d| d + 1)
            });

        let known_verb = matches!(
            effective_verb.as_deref(),
            None | Some("reply" | "mention" | "quote" | "attach" | "nest")
        ) && matches!(
            link_verb,
            None | Some("reply" | "mention" | "quote" | "attach" | "nest")
        );
        let msg = IrcMessage {
            object_id,
            author,
            text,
            verb: effective_verb,
            link: req.link,
            attachment_render,
            root,
            causal_depth,
            created_claim,
        };
        ch.store.push(msg.clone());
        if known_verb {
            ch.messages.push(msg.clone());
            ch.messages.sort_by(|a, b| {
                (
                    a.root.as_str(),
                    a.causal_depth,
                    a.created_claim,
                    a.object_id.as_str(),
                )
                    .cmp(&(
                        b.root.as_str(),
                        b.causal_depth,
                        b.created_claim,
                        b.object_id.as_str(),
                    ))
            });
        }
        (msg.to_json(), ch.messages.len(), ch.store.len())
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "stored": stored_json,
            "view_count": view_count,
            "store_count": store_count,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct IrcViewQuery {
    channel: Option<String>,
}

async fn api_irc_view(
    State(state): State<AppState>,
    Query(query): Query<IrcViewQuery>,
) -> Response {
    let channel_name = query.channel.unwrap_or_else(|| "#general".to_owned());
    let gs = &state.default_home.routes_state().games_social;
    let channels = gs
        .irc_channels
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(ch) = channels.get(&channel_name) {
        let roster: Vec<String> = ch.members.iter().cloned().collect();
        let messages: Vec<Value> = ch.messages.iter().map(IrcMessage::to_json).collect();
        json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "channel": channel_name,
                "roster": roster,
                "messages": messages,
                "store_count": ch.store.len(),
            }),
        )
    } else {
        json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "channel": channel_name,
                "roster": [],
                "messages": [],
                "store_count": 0,
            }),
        )
    }
}

// =============================================================================
// phpBB Forums (`/phpbb/board/general`, `/api/phpbb/*`)
// =============================================================================

async fn phpbb_board_general_html(State(state): State<AppState>) -> Response {
    let gs = &state.default_home.routes_state().games_social;
    let phpbb = gs.phpbb.read().unwrap_or_else(PoisonError::into_inner);
    let mut boards_nav = String::new();
    for board in phpbb.boards.values() {
        let parent_attr = board.parent.as_deref().unwrap_or("root");
        let theme_attr = board.themes.first().map_or("default", String::as_str);
        let _ = writeln!(
            boards_nav,
            "    <a href=\"/forums/board/{}\" data-parent=\"{}\" data-theme=\"{}\">{}</a>",
            html_escape(&board.id),
            html_escape(parent_attr),
            html_escape(theme_attr),
            html_escape(&board.name),
        );
    }
    let mut topics_html = String::new();
    for topic in phpbb.topics.values() {
        let _ = writeln!(
            topics_html,
            "      <article><h2>{}</h2><p>By {}</p><p>{}</p></article>",
            html_escape(&topic.title),
            html_escape(&topic.author),
            html_escape(&topic.body),
        );
    }
    if topics_html.is_empty() {
        topics_html.push_str(
            "      <article><h2>Welcome to General Board</h2><p>Post topics registration-free with zero JavaScript required.</p></article>\n",
        );
    }
    let html = format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>Forums — General Board</title>\n\
</head>\n\
<body>\n\
  <header><h1>Forums — General Board</h1></header>\n\
  <nav aria-label=\"Board Navigation\">\n\
    <a href=\"/\">Default View</a>\n\
{boards_nav}  </nav>\n\
  <main>\n\
{topics_html}    <form method=\"post\" action=\"/api/forums/topic\">\n\
      <label for=\"forums-title\">Title</label>\n\
      <input id=\"forums-title\" name=\"title\" type=\"text\">\n\
      <label for=\"forums-body\">Body</label>\n\
      <input id=\"forums-body\" name=\"body\" type=\"text\">\n\
      <button type=\"submit\">Create Topic</button>\n\
    </form>\n\
  </main>\n\
</body>\n\
</html>\n"
    );
    html_nosniff(StatusCode::OK, html)
}

#[derive(Debug, Deserialize)]
struct PhpbbBoardReq {
    id: String,
    name: String,
    parent: Option<String>,
}

async fn api_phpbb_board(
    State(state): State<AppState>,
    Json(req): Json<PhpbbBoardReq>,
) -> Response {
    {
        let gs = &state.default_home.routes_state().games_social;
        let board = PhpbbBoard {
            id: req.id.clone(),
            name: req.name.clone(),
            parent: req.parent.clone(),
            themes: vec!["default".to_owned()],
        };
        gs.phpbb
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .boards
            .insert(req.id.clone(), board);
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "board": {
                "id": req.id,
                "name": req.name,
                "parent": req.parent,
                "themes": ["default"],
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbThemeReq {
    name: String,
    tokens: Option<Value>,
    layout: Option<String>,
    assets: Option<Value>,
}

/// Detect inline HTML/DOM event handler attributes (`on<alpha{2,}>[\s/]*=`) on a
/// raw lowercase string, requiring a non-identifier boundary (including HTML5
/// whitespace `' '`, `'\t'`, `'\n'`, `'\r'`, `'\x0C'`, or `'/'`) before `on` so
/// benign CSS tokens like `font=serif` or `read-only=1` do not false-positive.
const fn has_inline_event_handler(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i + 4 < bytes.len() {
        if bytes[i] == b'o' && bytes[i + 1] == b'n' {
            let boundary_ok = i == 0 || {
                let prev = bytes[i - 1];
                !(prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'-')
            };
            if boundary_ok {
                let mut j = i + 2;
                while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                    j += 1;
                }
                if j >= i + 4 {
                    let mut k = j;
                    while k < bytes.len()
                        && matches!(bytes[k], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C' | b'/')
                    {
                        k += 1;
                    }
                    if k < bytes.len() && bytes[k] == b'=' {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

fn phpbb_str_is_executable(raw: &str) -> bool {
    const NEEDLES: &[&str] = &[
        "<script",
        "<svg",
        "<style",
        "<iframe",
        "<object",
        "<embed",
        "javascript:",
        "vbscript:",
        "data:text/html",
        "data:image/svg+xml",
        "expression(",
        "@import",
    ];
    const COMPACT_NEEDLES: &[&str] = &[
        "javascript:",
        "vbscript:",
        "data:text/html",
        "data:image/svg+xml",
        "expression(",
    ];
    let lower = raw.to_ascii_lowercase();
    if NEEDLES.iter().any(|needle| lower.contains(needle)) || has_inline_event_handler(&lower) {
        return true;
    }
    let compact: String = lower
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C' | '\0'))
        .collect();
    COMPACT_NEEDLES
        .iter()
        .any(|needle| compact.contains(needle))
}

fn phpbb_value_is_executable(val: &Value) -> bool {
    match val {
        Value::String(s) => phpbb_str_is_executable(s),
        Value::Array(items) => items.iter().any(phpbb_value_is_executable),
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| phpbb_str_is_executable(k) || phpbb_value_is_executable(v)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

async fn api_phpbb_theme_post(
    State(state): State<AppState>,
    Json(req): Json<PhpbbThemeReq>,
) -> Response {
    let tokens = req.tokens.unwrap_or_else(|| json!({}));
    let layout = req.layout.unwrap_or_else(|| "classic".to_owned());
    let assets = req.assets.unwrap_or_else(|| json!([]));

    if phpbb_str_is_executable(&req.name)
        || phpbb_str_is_executable(&layout)
        || phpbb_value_is_executable(&tokens)
        || phpbb_value_is_executable(&assets)
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "executable_theme_rejected" }),
        );
    }

    {
        let gs = &state.default_home.routes_state().games_social;
        gs.phpbb
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .themes
            .insert(req.name.clone());
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "theme": {
                "name": req.name,
                "tokens": tokens,
                "layout": layout,
                "assets": assets,
                "executable": false,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbThemeQuery {
    name: Option<String>,
}

async fn api_phpbb_theme_get(
    State(state): State<AppState>,
    Query(query): Query<PhpbbThemeQuery>,
) -> Response {
    let requested = query.name.unwrap_or_else(|| "default".to_owned());
    let gs = &state.default_home.routes_state().games_social;
    let known = gs
        .phpbb
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .themes
        .contains(&requested);
    let (active, degraded) = if known {
        (requested.clone(), false)
    } else {
        ("default".to_owned(), true)
    };
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "requested": requested,
            "active": active,
            "degraded": degraded,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbTopicReq {
    object_id: Option<String>,
    board: Option<String>,
    author: Option<String>,
    created_claim: Option<u64>,
    title: Option<String>,
    body: Option<String>,
}

async fn api_phpbb_topic(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let req: PhpbbTopicReq =
        if content_type.contains("application/json") || raw.first() == Some(&b'{') {
            match serde_json::from_slice(&raw) {
                Ok(v) => v,
                Err(_err) => {
                    return json_nosniff(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": "invalid_json" }),
                    );
                }
            }
        } else {
            let form = parse_form_urlencoded(&raw);
            PhpbbTopicReq {
                object_id: form.get("object_id").cloned(),
                board: form.get("board").cloned(),
                author: form.get("author").cloned(),
                created_claim: None,
                title: form.get("title").cloned(),
                body: form.get("body").cloned(),
            }
        };

    let (object_id, board, author, created_claim, title, body, content_ref) = {
        let gs = &state.default_home.routes_state().games_social;
        let mut phpbb = gs.phpbb.write().unwrap_or_else(PoisonError::into_inner);
        phpbb.seq += 1;
        let seq = phpbb.seq;
        let object_id = req
            .object_id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("topic-{seq}"));
        let board = req.board.unwrap_or_else(|| "general".to_owned());
        let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
        let title = req.title.unwrap_or_else(|| "Untitled Topic".to_owned());
        let body = req.body.unwrap_or_default();
        let content_ref = sha256_hex(body.as_bytes());
        let created_claim = req.created_claim.unwrap_or(seq);

        let topic = PhpbbTopic {
            object_id: object_id.clone(),
            board: board.clone(),
            author: author.clone(),
            created_claim,
            title: title.clone(),
            body: body.clone(),
            content_ref: content_ref.clone(),
            version: 1,
            tombstone_rev: 0,
            pinned: false,
            locked: false,
            posts: Vec::new(),
        };
        phpbb.topics.insert(object_id.clone(), topic);
        (
            object_id,
            board,
            author,
            created_claim,
            title,
            body,
            content_ref,
        )
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "topic": {
                "object_id": object_id,
                "board": board,
                "author": author,
                "created_claim": created_claim,
                "title": title,
                "body": body,
                "profile": "topic",
                "schema_version": SOCIAL_SCHEMA_VERSION,
                "content_ref": content_ref,
                "version": 1,
                "pinned": false,
                "locked": false,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbPostReq {
    topic_id: String,
    object_id: Option<String>,
    author: String,
    created_claim: Option<u64>,
    parent_ref: Option<String>,
    succeeds_ref: Option<String>,
    quote_digest: Option<String>,
    body: String,
}

async fn api_phpbb_post(State(state): State<AppState>, Json(req): Json<PhpbbPostReq>) -> Response {
    let (object_id, post_number, created_claim) = {
        let gs = &state.default_home.routes_state().games_social;
        let mut phpbb = gs.phpbb.write().unwrap_or_else(PoisonError::into_inner);
        phpbb.seq += 1;
        let seq = phpbb.seq;
        let Some(topic) = phpbb.topics.get_mut(&req.topic_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "topic_not_found" }),
            );
        };
        let post_number = topic.posts.len() + 1;
        let object_id = req
            .object_id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("post-{seq}"));
        let created_claim = req.created_claim.unwrap_or(seq);
        let post = PhpbbPost {
            object_id: object_id.clone(),
            post_number,
            author: req.author.clone(),
            created_claim,
            parent_ref: req.parent_ref.clone(),
            succeeds_ref: req.succeeds_ref.clone(),
            quote_digest: req.quote_digest.clone(),
            body: req.body.clone(),
            tombstoned: false,
        };
        topic.posts.push(post);
        topic.version += 1;
        (object_id, post_number, created_claim)
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "post": {
                "object_id": object_id,
                "topic_id": req.topic_id,
                "post_number": post_number,
                "author": req.author,
                "created_claim": created_claim,
                "parent_ref": req.parent_ref,
                "succeeds_ref": req.succeeds_ref,
                "quote_digest": req.quote_digest,
                "body": req.body,
                "profile": "comment",
                "tombstoned": false,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbModerateReq {
    topic_id: String,
    post_id: Option<String>,
    action: String,
    moderator: String,
    role: String,
    signature: String,
    pubkey: String,
}

async fn api_phpbb_moderate(
    State(state): State<AppState>,
    Json(req): Json<PhpbbModerateReq>,
) -> Response {
    let audit = {
        let gs = &state.default_home.routes_state().games_social;
        let mut phpbb = gs.phpbb.write().unwrap_or_else(PoisonError::into_inner);
        if !phpbb.topics.contains_key(&req.topic_id) {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "topic_not_found" }),
            );
        }
        if req.role != "moderator" {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "moderator_role_required" }),
            );
        }
        let payload = json!({
            "topic_id": req.topic_id,
            "post_id": req.post_id,
            "action": req.action,
            "moderator": req.moderator,
        });
        if !verify_ed25519_canonical(&payload, &req.signature, &req.pubkey) {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "invalid_moderator_signature" }),
            );
        }

        phpbb.seq += 1;
        let seq = phpbb.seq;
        if let Some(topic) = phpbb.topics.get_mut(&req.topic_id) {
            match req.action.as_str() {
                "hide" => {
                    if let Some(ref pid) = req.post_id
                        && let Some(p) = topic.posts.iter_mut().find(|p| p.object_id == *pid)
                    {
                        p.tombstoned = true;
                    }
                    topic.tombstone_rev += 1;
                }
                "pin" => topic.pinned = true,
                "lock" => topic.locked = true,
                _ => {}
            }
            topic.version += 1;
        }

        let audit = json!({
            "seq": seq,
            "topic_id": req.topic_id,
            "post_id": req.post_id,
            "action": req.action,
            "moderator": req.moderator,
        });
        phpbb.audit_log.push(audit.clone());
        audit
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_GAMES_SOCIAL)
        .await
    {
        return resp;
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true, "audit": audit }))
}

#[derive(Debug, Deserialize)]
struct PhpbbViewQuery {
    topic_id: String,
}

async fn api_phpbb_view(
    State(state): State<AppState>,
    Query(query): Query<PhpbbViewQuery>,
) -> Response {
    let gs = &state.default_home.routes_state().games_social;
    let phpbb = gs.phpbb.read().unwrap_or_else(PoisonError::into_inner);
    let Some(topic) = phpbb.topics.get(&query.topic_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "topic_not_found" }),
        );
    };

    let parent_map: HashMap<&str, Option<&str>> = topic
        .posts
        .iter()
        .map(|p| (p.object_id.as_str(), p.parent_ref.as_deref()))
        .collect();

    let visible: Vec<Value> = topic
        .posts
        .iter()
        .filter(|p| !p.tombstoned)
        .map(|p| {
            let mut depth = 0usize;
            let mut cycle_back_ref: Option<String> = None;
            let mut visited = HashSet::new();
            visited.insert(p.object_id.as_str());
            let mut cursor = p.parent_ref.as_deref();
            while let Some(par) = cursor {
                if !visited.insert(par) {
                    cycle_back_ref = Some(par.to_owned());
                    break;
                }
                depth += 1;
                if depth >= DEFAULT_MAX_DEPTH {
                    depth = DEFAULT_MAX_DEPTH;
                    break;
                }
                cursor = parent_map.get(par).copied().flatten();
            }
            json!({
                "object_id": p.object_id,
                "post_number": p.post_number,
                "author": p.author,
                "created_claim": p.created_claim,
                "parent_ref": p.parent_ref,
                "succeeds_ref": p.succeeds_ref,
                "quote_digest": p.quote_digest,
                "body": p.body,
                "display_depth": depth.min(DEFAULT_MAX_DEPTH),
                "cycle_back_ref": cycle_back_ref,
            })
        })
        .collect();

    let view_name = format!("forums:{}", topic.object_id);
    let freshness_token = issue_freshness_token_json(
        &view_name,
        topic.version,
        topic.tombstone_rev,
        state.default_home.carrier_signing_key(),
    );

    let audit_log: Vec<Value> = phpbb
        .audit_log
        .iter()
        .filter(|a| a.get("topic_id").and_then(Value::as_str) == Some(topic.object_id.as_str()))
        .cloned()
        .collect();

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "topic": {
                "object_id": topic.object_id,
                "board": topic.board,
                "author": topic.author,
                "created_claim": topic.created_claim,
                "title": topic.title,
                "body": topic.body,
                "profile": "topic",
                "schema_version": SOCIAL_SCHEMA_VERSION,
                "content_ref": topic.content_ref,
                "version": topic.version,
                "pinned": topic.pinned,
                "locked": topic.locked,
            },
            "posts": visible,
            "freshness_token": freshness_token,
            "audit_log": audit_log,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct PhpbbPollReq {
    token: Option<Value>,
}

async fn api_phpbb_poll(State(state): State<AppState>, Json(req): Json<PhpbbPollReq>) -> Response {
    let gs = &state.default_home.routes_state().games_social;
    let phpbb = gs.phpbb.read().unwrap_or_else(PoisonError::into_inner);
    let topics_summary: Vec<Value> = phpbb
        .topics
        .values()
        .map(|t| {
            json!({
                "object_id": t.object_id,
                "title": t.title,
                "version": t.version,
                "post_count": t.posts.len(),
            })
        })
        .collect();

    let Some(token_val) = req.token.as_ref() else {
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "resync", "topics": topics_summary }),
        );
    };
    let Some(view_name) = token_val.get("view_id").and_then(Value::as_str) else {
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "resync", "topics": topics_summary }),
        );
    };
    let Some(topic_id) = view_name
        .strip_prefix("forums:")
        .or_else(|| view_name.strip_prefix("phpbb:"))
    else {
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "resync", "topics": topics_summary }),
        );
    };
    let Some(topic) = phpbb.topics.get(topic_id) else {
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "resync", "topics": topics_summary }),
        );
    };

    let vk = state.default_home.carrier_signing_key().verifying_key();
    let (verdict, verified_frontier) = verify_freshness_token_json(
        Some(token_val),
        view_name,
        topic.version,
        topic.tombstone_rev,
        &vk,
    );
    match verdict {
        FreshnessVerdict::NothingNew => json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "nothing-new", "frontier": topic.version }),
        ),
        FreshnessVerdict::Delta { .. } => {
            let old_frontier = verified_frontier.unwrap_or(topic.version);
            let delta_count = topic.version.saturating_sub(old_frontier);
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "status": "delta",
                    "frontier": topic.version,
                    "count": delta_count,
                }),
            )
        }
        FreshnessVerdict::NoToken | FreshnessVerdict::Resync => json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "resync", "topics": topics_summary }),
        ),
    }
}
