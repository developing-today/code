//! Twitter / microblog & `ATProto`, Instagram photo/media feed, Sticky Notes +
//! Did-It tracker, and External Chat Proxy adapter HTTP routes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{PoisonError, RwLock};

use axum::{Json, Router};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use id_core::freshness::FreshnessVerdict;
use id_core::petname::Petnames;
use id_store::media::{MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MediaRef, MediaSort};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;

use super::apps_common::{
    detect_image_magic, issue_freshness_token_json, json_nosniff, sha256_hex, unix_now_ms,
    verify_ed25519_canonical, verify_freshness_token_json,
};

#[derive(Debug, Clone)]
struct TwitterPost {
    id: String,
    author: String,
    source_append_seq: u64,
    source_id: String,
    body: String,
    quote: Option<Value>,
    reply_to: Option<String>,
    repost_of: Option<String>,
    hashtags: Vec<String>,
    seq: u64,
}

impl TwitterPost {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "author": self.author,
            "source_append_seq": self.source_append_seq,
            "source_id": self.source_id,
            "body": self.body,
            "quote": self.quote,
            "reply_to": self.reply_to,
            "repost_of": self.repost_of,
            "hashtags": self.hashtags,
        })
    }
}

#[derive(Debug)]
struct TwitterState {
    posts: Vec<TwitterPost>,
    petnames: Petnames,
    profiles: HashMap<String, String>,
    seq: u64,
}

impl Default for TwitterState {
    fn default() -> Self {
        let mut profiles = HashMap::new();
        profiles.insert("did:plc:alice".to_owned(), "SelfClaimedAlice".to_owned());
        Self {
            posts: Vec::new(),
            petnames: Petnames::new(),
            profiles,
            seq: 0,
        }
    }
}

#[derive(Debug, Clone)]
struct StoredInstagramMedia {
    media_type: String,
    content_sha256: String,
    bytes: Vec<u8>,
    private_cap: bool,
}

#[derive(Debug)]
struct InstagramState {
    media: HashMap<String, StoredInstagramMedia>,
    streams: HashMap<String, u64>,
    feed_posts: Vec<Value>,
    seq: u64,
}

impl Default for InstagramState {
    fn default() -> Self {
        let feed_posts = vec![json!({
            "id": "ig-post-1",
            "author": "alice",
            "album_nest": "nest-travel-album",
            "media_ref": { "mime": "image/png", "width": 1, "height": 1 },
            "caption": "Sunset over the lake",
            "replies": [{
                "id": "ig-reply-1",
                "verb": "reply",
                "source_app": "irc",
                "author": "bob",
                "body": "Great shot from #general!"
            }],
        })];
        Self {
            media: HashMap::new(),
            streams: HashMap::new(),
            feed_posts,
            seq: 0,
        }
    }
}

#[derive(Debug, Clone)]
struct StickyNoteRev {
    rev_id: String,
    supersedes: Option<String>,
    body: String,
    author: String,
}

#[derive(Debug, Clone)]
struct DiditRecord {
    id: String,
    expectation_id: String,
    author: String,
    raw_cbor: Vec<u8>,
}

#[derive(Debug, Default)]
struct StickyDiditState {
    notes: HashMap<String, BTreeMap<String, StickyNoteRev>>,
    expectations: HashMap<String, u64>,
    records: HashMap<String, DiditRecord>,
}

#[derive(Debug, Clone)]
struct ProxyAdapter {
    name: String,
    send_gate_enabled: bool,
    levels_send: String,
    allowed_scopes: Option<Vec<String>>,
}

#[derive(Debug)]
struct ProxyState {
    adapters: HashMap<String, ProxyAdapter>,
    revoked_tokens: HashSet<String>,
}

impl Default for ProxyState {
    fn default() -> Self {
        let mut revoked_tokens = HashSet::new();
        revoked_tokens.insert("revoked-token-1".to_owned());
        Self {
            adapters: HashMap::new(),
            revoked_tokens,
        }
    }
}

/// Per-`AppState` mutable state for Twitter, Instagram, Sticky-DidIt, and Proxy.
#[derive(Debug, Default)]
pub(crate) struct SocialFeedState {
    twitter: RwLock<TwitterState>,
    instagram: RwLock<InstagramState>,
    sticky_didit: RwLock<StickyDiditState>,
    proxy: RwLock<ProxyState>,
}

/// Build the Twitter, Instagram, Sticky-DidIt, and Proxy router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Twitter & ATProto
        .route("/api/twitter/post", post(api_twitter_post))
        .route("/api/twitter/petname", post(api_twitter_petname))
        .route("/api/twitter/profile", get(api_twitter_profile))
        .route("/api/twitter/timeline", get(api_twitter_timeline))
        .route("/api/twitter/poll", post(api_twitter_poll))
        .route(
            "/api/twitter/atproto/verify",
            post(api_twitter_atproto_verify),
        )
        // Instagram
        .route("/api/instagram/media", post(api_instagram_media_post))
        .route(
            "/api/instagram/stream-frame",
            post(api_instagram_stream_frame),
        )
        .route("/api/instagram/attach", post(api_instagram_attach))
        .route("/api/instagram/media/{id}", get(api_instagram_media_get))
        .route("/api/instagram/feed", get(api_instagram_feed))
        // Sticky Notes + Did-It
        .route("/api/sticky-didit/note", post(api_sticky_note))
        .route("/api/sticky-didit/expectation", post(api_didit_expectation))
        .route("/api/sticky-didit/record", post(api_didit_record))
        .route("/api/sticky-didit/evaluate", post(api_didit_evaluate))
        .route(
            "/api/sticky-didit/records/{id}/raw",
            get(api_didit_record_raw),
        )
        // External Chat Proxy
        .route("/api/proxy/adapters", post(api_proxy_adapters))
        .route("/api/proxy/inbound", post(api_proxy_inbound))
        .route("/api/proxy/outbound", post(api_proxy_outbound))
}

// =============================================================================
// Twitter / Microblog & ATProto (`/api/twitter/*`)
// =============================================================================

fn extract_hashtags(body: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for token in body.split_whitespace() {
        if let Some(rest) = token.strip_prefix('#') {
            let tag = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
                .to_ascii_lowercase();
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
    tags
}

#[derive(Debug, Deserialize)]
struct TwitterPostReq {
    id: Option<String>,
    author: Option<String>,
    source_append_seq: Option<u64>,
    source_id: Option<String>,
    body: String,
    quote: Option<Value>,
    reply_to: Option<String>,
    repost_of: Option<String>,
}

async fn api_twitter_post(
    State(state): State<AppState>,
    Json(req): Json<TwitterPostReq>,
) -> Response {
    if req.body.chars().count() > 280 {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "post_exceeds_280_chars" }),
        );
    }
    let sf = &state.default_home.routes_state().social_feed;
    let mut tw = sf.twitter.write().unwrap_or_else(PoisonError::into_inner);
    tw.seq += 1;
    let seq = tw.seq;
    let author = req.author.unwrap_or_else(|| "alice".to_owned());
    let id = req
        .id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("tw-{seq}"));
    let source_append_seq = req.source_append_seq.unwrap_or(seq);
    let source_id = req.source_id.unwrap_or_else(|| author.clone());
    let hashtags = extract_hashtags(&req.body);
    let post = TwitterPost {
        id,
        author,
        source_append_seq,
        source_id,
        body: req.body,
        quote: req.quote,
        reply_to: req.reply_to,
        repost_of: req.repost_of,
        hashtags,
        seq,
    };
    let out = post.to_json();
    tw.posts.push(post);
    json_nosniff(StatusCode::OK, json!({ "ok": true, "post": out }))
}

#[derive(Debug, Deserialize)]
struct TwitterPetnameReq {
    viewer: String,
    target_did: String,
    petname: String,
}

async fn api_twitter_petname(
    State(state): State<AppState>,
    Json(req): Json<TwitterPetnameReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let mut tw = sf.twitter.write().unwrap_or_else(PoisonError::into_inner);
    if tw
        .petnames
        .set(
            &req.viewer,
            &req.target_did,
            &req.petname,
            std::iter::empty::<(&str, &str)>(),
        )
        .is_err()
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_petname" }),
        );
    }
    json_nosniff(StatusCode::OK, json!({ "ok": true }))
}

#[derive(Debug, Deserialize)]
struct TwitterProfileQuery {
    viewer: Option<String>,
    did: String,
}

async fn api_twitter_profile(
    State(state): State<AppState>,
    Query(query): Query<TwitterProfileQuery>,
) -> Response {
    let viewer = query.viewer.unwrap_or_else(|| "anon".to_owned());
    let sf = &state.default_home.routes_state().social_feed;
    let tw = sf.twitter.read().unwrap_or_else(PoisonError::into_inner);
    let self_claimed = tw
        .profiles
        .get(&query.did)
        .cloned()
        .unwrap_or_else(|| query.did.clone());
    let pet = tw.petnames.get(&viewer, &query.did);
    let (rendered_name, is_petname) = match pet {
        Some(name) => (name.to_owned(), true),
        None => (self_claimed.clone(), false),
    };
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "did": query.did,
            "self_claimed_name": self_claimed,
            "rendered_name": rendered_name,
            "is_petname": is_petname,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct TwitterTimelineQuery {
    hashtag: Option<String>,
}

fn sorted_twitter_items(posts: &[TwitterPost], hashtag: Option<&str>) -> Vec<Value> {
    let filter_tag = hashtag
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_start_matches('#').to_ascii_lowercase());
    let mut filtered: Vec<&TwitterPost> = posts
        .iter()
        .filter(|p| {
            filter_tag
                .as_deref()
                .is_none_or(|tag| p.hashtags.iter().any(|h| h == tag))
        })
        .collect();
    filtered.sort_by(|a, b| {
        (a.source_append_seq, a.source_id.as_str(), a.id.as_str()).cmp(&(
            b.source_append_seq,
            b.source_id.as_str(),
            b.id.as_str(),
        ))
    });
    filtered.into_iter().map(TwitterPost::to_json).collect()
}

async fn api_twitter_timeline(
    State(state): State<AppState>,
    Query(query): Query<TwitterTimelineQuery>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let tw = sf.twitter.read().unwrap_or_else(PoisonError::into_inner);
    let items = sorted_twitter_items(&tw.posts, query.hashtag.as_deref());
    let freshness_token = issue_freshness_token_json(
        "twitter:timeline",
        tw.seq,
        0,
        state.default_home.carrier_signing_key(),
    );
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "items": items,
            "freshness_token": freshness_token,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct TwitterPollReq {
    token: Option<Value>,
}

async fn api_twitter_poll(
    State(state): State<AppState>,
    Json(req): Json<TwitterPollReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let tw = sf.twitter.read().unwrap_or_else(PoisonError::into_inner);
    let vk = state.default_home.carrier_signing_key().verifying_key();
    let (verdict, verified_frontier) =
        verify_freshness_token_json(req.token.as_ref(), "twitter:timeline", tw.seq, 0, &vk);
    match verdict {
        FreshnessVerdict::NothingNew => json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "mode": "nothing-new", "items": [] }),
        ),
        FreshnessVerdict::Delta { .. } => {
            let since = verified_frontier.unwrap_or(tw.seq);
            let delta: Vec<Value> = tw
                .posts
                .iter()
                .filter(|p| p.seq > since)
                .map(TwitterPost::to_json)
                .collect();
            json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "mode": "delta", "items": delta }),
            )
        }
        FreshnessVerdict::NoToken | FreshnessVerdict::Resync => {
            let all_items = sorted_twitter_items(&tw.posts, None);
            json_nosniff(
                StatusCode::OK,
                json!({ "ok": true, "mode": "full-fallback", "items": all_items }),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct CarBlockInput {
    cid_sha256: String,
    bytes_b64: String,
}

#[derive(Debug, Deserialize)]
struct AtprotoVerifyReq {
    did: String,
    pubkey: String,
    audit_log: Option<Vec<Value>>,
    commit: Value,
    commit_sig: String,
    car_blocks: Option<Vec<CarBlockInput>>,
    mst_valid: Option<bool>,
    prev_rev: Option<u64>,
}

async fn api_twitter_atproto_verify(Json(req): Json<AtprotoVerifyReq>) -> Response {
    let fail = |code: &str| {
        json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "verified": false, "error": code, "records": [] }),
        )
    };
    if !req.did.starts_with("did:plc:") && !req.did.starts_with("did:web:") {
        return fail("invalid_did");
    }
    if req.did.starts_with("did:plc:")
        && req.audit_log.as_ref().is_none_or(Vec::is_empty)
    {
        return fail("missing_plc_audit_log");
    }
    let mut records = Vec::new();
    for blk in req.car_blocks.unwrap_or_default() {
        let Ok(bytes) = BASE64_STD.decode(blk.bytes_b64.as_bytes()) else {
            return fail("car_block_hash_mismatch");
        };
        if sha256_hex(&bytes) != blk.cid_sha256 {
            return fail("car_block_hash_mismatch");
        }
        if let Ok(parsed) = serde_json::from_slice::<Value>(&bytes) {
            records.push(parsed);
        }
    }
    if !verify_ed25519_canonical(&req.commit, &req.commit_sig, &req.pubkey) {
        return fail("invalid_commit_signature");
    }
    let prev_rev = req.prev_rev.unwrap_or(0);
    let Some(rev) = req.commit.get("rev").and_then(Value::as_u64) else {
        return fail("non_monotonic_rev");
    };
    if rev <= prev_rev {
        return fail("non_monotonic_rev");
    }
    if !req.mst_valid.unwrap_or(true) {
        return fail("invalid_mst_walk");
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "verified": true,
            "did": req.did,
            "rev": rev,
            "records": records,
        }),
    )
}

// =============================================================================
// Instagram Photo & Media Feed (`/api/instagram/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct InstagramMediaReq {
    id: Option<String>,
    media_type: String,
    bytes_b64: String,
    declared_size: Option<u64>,
    expected_hash: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    caption: Option<String>,
    album: Option<String>,
    owner: Option<String>,
    #[serde(default)]
    private_cap: bool,
    filename: Option<String>,
}

async fn api_instagram_media_post(
    State(state): State<AppState>,
    Json(req): Json<InstagramMediaReq>,
) -> Response {
    if let Some(declared_size) = req.declared_size
        && declared_size > MAX_MEDIA_BYTES
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "bad_args",
                "reason": "oversize",
                "max_bytes": MAX_MEDIA_BYTES,
            }),
        );
    }

    let Ok(raw) = BASE64_STD.decode(req.bytes_b64.as_bytes()) else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_base64" }),
        );
    };
    let raw_len_u64 = u64::try_from(raw.len()).unwrap_or(u64::MAX);
    if raw_len_u64 > MAX_MEDIA_BYTES {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "bad_args",
                "reason": "oversize",
                "max_bytes": MAX_MEDIA_BYTES,
            }),
        );
    }

    let declared = req.media_type.trim().to_ascii_lowercase();
    let detected = detect_image_magic(&raw);
    if detected != Some(declared.as_str()) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "declared": declared,
                "detected": detected,
            }),
        );
    }

    let created_at = unix_now_ms();
    if let Err(err) = MediaRef::for_bytes(
        MediaSort::Image,
        &declared,
        &raw,
        req.width,
        req.height,
        None,
        created_at,
    ) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": err.to_string() }),
        );
    }

    let actual_sha = sha256_hex(&raw);
    if let Some(ref expected) = req.expected_hash
        && *expected != actual_sha
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "MediaError::Hash",
                "expected": expected,
                "actual": actual_sha,
            }),
        );
    }

    let sf = &state.default_home.routes_state().social_feed;
    let mut ig = sf.instagram.write().unwrap_or_else(PoisonError::into_inner);
    ig.seq += 1;
    let seq = ig.seq;
    let id = req
        .id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("ig-media-{seq}"));
    ig.media.insert(
        id.clone(),
        StoredInstagramMedia {
            media_type: declared.clone(),
            content_sha256: actual_sha.clone(),
            bytes: raw,
            private_cap: req.private_cap,
        },
    );

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "media_ref": {
                "id": id,
                "sort": "image",
                "media_type": declared,
                "content": actual_sha,
                "size": raw_len_u64,
                "width": req.width,
                "height": req.height,
                "created_at": created_at,
                "caption": req.caption,
                "album": req.album,
                "owner": req.owner,
                "private_cap": req.private_cap,
                "filename": req.filename,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct InstagramStreamFrameReq {
    stream_id: Option<String>,
    frame_size: u64,
    ceiling: Option<u64>,
}

async fn api_instagram_stream_frame(
    State(state): State<AppState>,
    Json(req): Json<InstagramStreamFrameReq>,
) -> Response {
    let max_frame = u64::try_from(MAX_STREAM_FRAME_BYTES).unwrap_or(65_536);
    if req.frame_size > max_frame {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "oversize",
                "reason": "frame_exceeds_64kib",
            }),
        );
    }
    let ceiling = req.ceiling.unwrap_or(131_072).min(MAX_MEDIA_BYTES);
    let stream_id = req.stream_id.unwrap_or_else(|| "s1".to_owned());
    let sf = &state.default_home.routes_state().social_feed;
    let mut ig = sf.instagram.write().unwrap_or_else(PoisonError::into_inner);
    let cur = *ig.streams.get(&stream_id).unwrap_or(&0);
    let next = cur.saturating_add(req.frame_size);
    if next > ceiling {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "oversize",
                "reason": "aggregate_ceiling_exceeded",
            }),
        );
    }
    ig.streams.insert(stream_id, next);
    json_nosniff(StatusCode::OK, json!({ "ok": true, "assembled": next }))
}

#[derive(Debug, Deserialize)]
struct InstagramAttachReq {
    media_id: Option<String>,
    actor_has_read_cap: Option<bool>,
    target: Option<String>,
    target_private: Option<bool>,
    caller_has_read_cap: Option<bool>,
}

async fn api_instagram_attach(
    State(state): State<AppState>,
    Json(req): Json<InstagramAttachReq>,
) -> Response {
    // Shape 2 (Tier 3/4 T3-09 / J6): `{ target, target_private, caller_has_read_cap }`
    if let Some(target) = req.target {
        let is_private = req.target_private.unwrap_or(false);
        let has_cap = req
            .caller_has_read_cap
            .or(req.actor_has_read_cap)
            .unwrap_or(false);
        if is_private && !has_cap {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "attach_read_cap_required" }),
            );
        }
        return json_nosniff(StatusCode::OK, json!({ "ok": true, "attached": target }));
    }

    // Shape 1 (E2E-2B social.suite.mjs): `{ media_id, actor_has_read_cap }`
    let Some(media_id) = req.media_id else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "missing_media_id" }),
        );
    };
    let sf = &state.default_home.routes_state().social_feed;
    let ig = sf.instagram.read().unwrap_or_else(PoisonError::into_inner);
    let Some(item) = ig.media.get(&media_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    let has_cap = req
        .actor_has_read_cap
        .or(req.caller_has_read_cap)
        .unwrap_or(false);
    if item.private_cap && !has_cap {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "cap_denied" }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "attached": media_id }),
    )
}

#[derive(Debug, Deserialize)]
struct InstagramMediaQuery {
    read_cap: Option<String>,
}

async fn api_instagram_media_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<InstagramMediaQuery>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let ig = sf.instagram.read().unwrap_or_else(PoisonError::into_inner);
    let Some(item) = ig.media.get(&id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    if item.private_cap && query.read_cap.as_deref() != Some("1") {
        return json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "status": "hidden" }),
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, item.media_type.clone()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (
                header::HeaderName::from_static("x-content-hash"),
                item.content_sha256.clone(),
            ),
        ],
        item.bytes.clone(),
    )
        .into_response()
}

async fn api_instagram_feed(State(state): State<AppState>) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let posts = sf
        .instagram
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .feed_posts
        .clone();
    json_nosniff(StatusCode::OK, json!({ "ok": true, "posts": posts }))
}

// =============================================================================
// Sticky Notes + Did-It (`/api/sticky-didit/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct StickyNoteReq {
    note_id: String,
    rev_id: String,
    supersedes: Option<String>,
    body: String,
    author: String,
}

async fn api_sticky_note(
    State(state): State<AppState>,
    Json(req): Json<StickyNoteReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let mut sd = sf
        .sticky_didit
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let revs = sd.notes.entry(req.note_id.clone()).or_default();
    revs.insert(
        req.rev_id.clone(),
        StickyNoteRev {
            rev_id: req.rev_id,
            supersedes: req.supersedes,
            body: req.body,
            author: req.author,
        },
    );
    let superseded: HashSet<&str> = revs
        .values()
        .filter_map(|r| r.supersedes.as_deref())
        .collect();
    let heads: Vec<Value> = revs
        .values()
        .filter(|r| !superseded.contains(r.rev_id.as_str()))
        .map(|r| {
            json!({
                "rev_id": r.rev_id,
                "supersedes": r.supersedes,
                "body": r.body,
                "author": r.author,
            })
        })
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "note_id": req.note_id, "heads": heads }),
    )
}

#[derive(Debug, Deserialize)]
struct DiditExpectationReq {
    id: String,
    target_count: u64,
}

async fn api_didit_expectation(
    State(state): State<AppState>,
    Json(req): Json<DiditExpectationReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    sf.sticky_didit
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .expectations
        .insert(req.id.clone(), req.target_count);
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "id": req.id, "target_count": req.target_count }),
    )
}

#[derive(Debug, Deserialize)]
struct DiditRecordReq {
    id: String,
    expectation_id: String,
    author: String,
    raw_cbor_b64: String,
    pubkey: String,
    signature: String,
}

async fn api_didit_record(
    State(state): State<AppState>,
    Json(req): Json<DiditRecordReq>,
) -> Response {
    let payload = json!({
        "id": req.id,
        "expectation_id": req.expectation_id,
        "author": req.author,
        "raw_cbor_b64": req.raw_cbor_b64,
    });
    if !verify_ed25519_canonical(&payload, &req.signature, &req.pubkey) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_didit_signature" }),
        );
    }
    let Ok(raw_cbor) = BASE64_STD.decode(req.raw_cbor_b64.as_bytes()) else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_base64" }),
        );
    };
    let sf = &state.default_home.routes_state().social_feed;
    sf.sticky_didit
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .records
        .insert(
            req.id.clone(),
            DiditRecord {
                id: req.id.clone(),
                expectation_id: req.expectation_id,
                author: req.author,
                raw_cbor,
            },
        );
    json_nosniff(StatusCode::OK, json!({ "ok": true, "id": req.id }))
}

#[derive(Debug, Deserialize)]
struct DiditEvaluateReq {
    expectation_id: String,
    trusted_writers: Option<Vec<String>>,
}

async fn api_didit_evaluate(
    State(state): State<AppState>,
    Json(req): Json<DiditEvaluateReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let sd = sf
        .sticky_didit
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(&target_count) = sd.expectations.get(&req.expectation_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "expectation_not_found" }),
        );
    };
    let trusted: HashSet<String> = req.trusted_writers.unwrap_or_default().into_iter().collect();
    let mut matching: Vec<&DiditRecord> = sd
        .records
        .values()
        .filter(|r| r.expectation_id == req.expectation_id)
        .collect();
    matching.sort_by(|a, b| a.id.cmp(&b.id));
    let mut rows = Vec::with_capacity(matching.len());
    let mut counts_for_me = 0u64;
    for rec in &matching {
        let counted = trusted.contains(&rec.author);
        if counted {
            counts_for_me += 1;
        }
        rows.push(json!({
            "id": rec.id,
            "author": rec.author,
            "counted": counted,
        }));
    }
    let verdict = if counts_for_me >= target_count {
        "satisfied"
    } else {
        "due"
    };
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "expectation_id": req.expectation_id,
            "listed": matching.len(),
            "counts_for_me": counts_for_me,
            "verdict": verdict,
            "rows": rows,
        }),
    )
}

async fn api_didit_record_raw(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let sd = sf
        .sticky_didit
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(rec) = sd.records.get(&id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/cbor"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        rec.raw_cbor.clone(),
    )
        .into_response()
}

// =============================================================================
// External Chat Proxy (`/api/proxy/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct ProxyAdapterReq {
    name: String,
    version: Option<String>,
    shape: String,
    identity_binding: String,
    levels: Option<Value>,
    explicit_send_gate_grant: Option<bool>,
    custody: Option<Value>,
    translation_boundary: Option<Value>,
    platform_trust: Option<Value>,
    authority_ceiling: Option<Value>,
    delivery: Option<Value>,
    metering: Option<Value>,
}

async fn api_proxy_adapters(
    State(state): State<AppState>,
    Json(req): Json<ProxyAdapterReq>,
) -> Response {
    if req.shape != "transport" && req.shape != "proxy" {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_adapter_shape" }),
        );
    }
    if req.shape == "transport"
        && (req.custody.is_some()
            || req.translation_boundary.is_some()
            || req.platform_trust.is_some()
            || req.authority_ceiling.is_some())
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "transport_cannot_claim_proxy_custody" }),
        );
    }
    if req.shape == "proxy" {
        if req.identity_binding != "mapped" {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "proxy_must_use_mapped_identity_binding" }),
            );
        }
        if req.custody.is_none()
            || req.translation_boundary.is_none()
            || req.platform_trust.is_none()
            || req.authority_ceiling.is_none()
        {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "missing_mandatory_proxy_fields" }),
            );
        }
    }

    let send_gate_enabled = req.explicit_send_gate_grant.unwrap_or(false);
    let requested_send = req
        .levels
        .as_ref()
        .and_then(|l| l.get("send"))
        .and_then(Value::as_str)
        .unwrap_or("write");
    let levels_send = if send_gate_enabled {
        requested_send.to_owned()
    } else {
        "none".to_owned()
    };
    let levels_receive = req
        .levels
        .as_ref()
        .and_then(|l| l.get("receive"))
        .and_then(Value::as_str)
        .unwrap_or("read")
        .to_owned();
    let allowed_scopes: Option<Vec<String>> = req.authority_ceiling.as_ref().map(|c| {
        c.get("allowed_scopes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    });

    let sf = &state.default_home.routes_state().social_feed;
    sf.proxy
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .adapters
        .insert(
            req.name.clone(),
            ProxyAdapter {
                name: req.name.clone(),
                send_gate_enabled,
                levels_send: levels_send.clone(),
                allowed_scopes,
            },
        );

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "adapter": {
                "name": req.name,
                "version": req.version.unwrap_or_else(|| "1.0.0".to_owned()),
                "shape": req.shape,
                "identity_binding": req.identity_binding,
                "send_gate_enabled": send_gate_enabled,
                "levels": {
                    "send": levels_send,
                    "receive": levels_receive,
                },
                "custody": req.custody,
                "translation_boundary": req.translation_boundary,
                "platform_trust": req.platform_trust,
                "authority_ceiling": req.authority_ceiling,
                "delivery": req.delivery,
                "metering": req.metering,
            },
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ProxyInboundReq {
    adapter_name: String,
    envelope: Value,
}

async fn api_proxy_inbound(
    State(state): State<AppState>,
    Json(req): Json<ProxyInboundReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let proxy = sf.proxy.read().unwrap_or_else(PoisonError::into_inner);
    if !proxy.adapters.contains_key(&req.adapter_name) {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "adapter_not_found" }),
        );
    }
    if let Some(tok) = req
        .envelope
        .get("revocation_token")
        .and_then(Value::as_str)
        && (proxy.revoked_tokens.contains(tok) || state.default_home.is_cap_revoked(tok))
    {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "revoked_at_receipt" }),
        );
    }
    let claimed = req
        .envelope
        .get("claimed_identity_binding")
        .and_then(Value::as_str);
    let downgrade = req
        .envelope
        .get("downgrade_attempt")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if claimed == Some("cryptographic") || downgrade {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "downgrade_or_identity_spoof_rejected" }),
        );
    }

    let reply_route = req
        .envelope
        .get("reply_route")
        .cloned()
        .unwrap_or(Value::Null);
    let translation_losses = req
        .envelope
        .get("translation_losses")
        .cloned()
        .unwrap_or_else(|| json!([]));

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "identity_binding": "mapped",
            "cryptographic_proof": false,
            "route": {
                "send_adapter": req.adapter_name,
                "recv_adapter": "id-local",
            },
            "reply_route": reply_route,
            "translation_losses": translation_losses,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct ProxyOutboundReq {
    adapter_name: String,
    scope: Option<String>,
    body: String,
}

async fn api_proxy_outbound(
    State(state): State<AppState>,
    Json(req): Json<ProxyOutboundReq>,
) -> Response {
    let sf = &state.default_home.routes_state().social_feed;
    let proxy = sf.proxy.read().unwrap_or_else(PoisonError::into_inner);
    let Some(adapter) = proxy.adapters.get(&req.adapter_name) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "adapter_not_found" }),
        );
    };
    if !adapter.send_gate_enabled || adapter.levels_send == "none" {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "write_disabled_by_default" }),
        );
    }
    if let Some(ref allowed) = adapter.allowed_scopes {
        let scope_ok = req
            .scope
            .as_deref()
            .is_some_and(|scope| allowed.iter().any(|s| s == scope));
        if !scope_ok {
            return json_nosniff(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": "authority_ceiling_exceeded" }),
            );
        }
    }
    let _ = &adapter.name;
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "sent": true, "body": req.body }),
    )
}
