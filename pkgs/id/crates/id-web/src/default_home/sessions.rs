//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// Host SessionPool & Layout Introspection / Solver (`/api/sessions`, `/api/layout/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct CreateSessionRequest {
    pub(crate) app_id: Option<String>,
    pub(crate) slot_id: Option<String>,
    pub(crate) page_id: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) status: Option<String>,
}

pub(crate) async fn api_sessions_get(State(state): State<AppState>) -> impl IntoResponse {
    let sessions = state
        .default_home
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let bg_count = sessions
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .count();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sessions": sessions,
            "backgroundCount": bg_count
        })),
    )
}

pub(crate) async fn api_sessions_post(
    State(state): State<AppState>,
    Json(req): Json<CreateSessionRequest>,
) -> impl IntoResponse {
    let num = state
        .default_home
        .next_session_num
        .fetch_add(1, Ordering::Relaxed);
    let mode = match req.mode.as_deref() {
        Some("integrate") => EmbedMode::Integrate,
        _ => EmbedMode::Embed,
    };
    let status = match req.status.as_deref() {
        Some("background") => SessionStatus::Background,
        Some("detached") => SessionStatus::Detached,
        _ => SessionStatus::Foreground,
    };
    let desc = SessionDescriptor {
        session_id: format!("sess-live-{num}"),
        app_id: req.app_id.unwrap_or_else(|| "default-view".to_owned()),
        slot_id: Some(req.slot_id.unwrap_or_else(|| format!("slot-{num}"))),
        page_id: req.page_id.unwrap_or_else(|| "workspace".to_owned()),
        status,
        mode,
        rect: Rect::new(0, 0, 480, 360),
        focused: false,
        is_pure: true,
        tick_count: 1,
        last_active_at: num,
        escalated: false,
    };
    let mut sessions = state
        .default_home
        .sessions
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    sessions.push(desc.clone());
    (
        StatusCode::CREATED,
        Json(json!({ "ok": true, "session": desc, "count": sessions.len() })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct LayoutInspectQuery {
    pub(crate) tier: Option<u8>,
    pub(crate) requester: Option<String>,
    pub(crate) caps: Option<String>,
}

pub(crate) async fn api_layout_inspect(
    State(state): State<AppState>,
    Query(query): Query<LayoutInspectQuery>,
) -> impl IntoResponse {
    let Some(tier) = IntrospectionTier::from_u8(query.tier.unwrap_or(0)) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_tier" })),
        );
    };
    let requester = query.requester.as_deref().unwrap_or("sess-initial-1");
    let raw_caps = query.caps.as_deref().unwrap_or(layout::CAP_LAYOUT_SELF);
    let cap_list: Vec<&str> = raw_caps
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let sessions = state
        .default_home
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    match layout::inspect_sessions(tier, cap_list, requester, &sessions) {
        Ok(view) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "view": view })),
        ),
        Err(err) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": err.to_string() })),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct LayoutSolveRequest {
    pub(crate) preset: Option<String>,
    pub(crate) layout: Option<Value>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) unit: Option<String>,
}

pub(crate) async fn api_layout_solve(Json(req): Json<LayoutSolveRequest>) -> impl IntoResponse {
    let node: LayoutNode = if let Some(raw_layout) = req.layout {
        match serde_json::to_string(&raw_layout)
            .ok()
            .and_then(|s| layout::decode(&s).ok())
        {
            Some(n) => n,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "invalid_layout_json" })),
                );
            }
        }
    } else {
        let preset_name = req.preset.as_deref().unwrap_or("id_default_home");
        match layout::preset(preset_name) {
            Ok(n) => n,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": err.to_string() })),
                );
            }
        }
    };

    let width = req.width.unwrap_or(1440);
    let height = req.height.unwrap_or(900);
    let bp = if req.unit.as_deref() == Some("cols") {
        Breakpoint::from_cols(width)
    } else {
        Breakpoint::from_px(width)
    };
    let slots = layout::solve(&node, Rect::new(0, 0, width, height));
    let pages = layout::split_for_breakpoint(&node, bp);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "breakpoint": bp,
            "viewport": { "width": width, "height": height },
            "slots": slots,
            "pages": pages
        })),
    )
}

pub(crate) async fn layout_responsive_handler(State(state): State<AppState>) -> impl IntoResponse {
    Html(render_default_home_html(
        &state.default_home,
        "explore_graph",
        false,
    ))
}

pub(crate) async fn layout_workspace_handler(State(state): State<AppState>) -> impl IntoResponse {
    Html(render_default_home_html(
        &state.default_home,
        "explore_graph",
        false,
    ))
}

// =============================================================================
// Offline Sandbox Config & `#176` Per-Scope Hash Isolation
// =============================================================================

pub(crate) async fn api_sandbox_config() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "noMdns": true,
            "noRelay": true,
            "noGossip": true,
            "perTestIsolatedStore": true
        })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct ScopeStoreRequest {
    pub(crate) alias: Option<String>,
    pub(crate) content: Option<String>,
}

pub(crate) fn is_valid_scope_id(scope: &str) -> bool {
    !scope.is_empty()
        && scope.len() <= 128
        && scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(crate) async fn scope_store_post(
    State(state): State<AppState>,
    Path(scope): Path<String>,
    Json(req): Json<ScopeStoreRequest>,
) -> impl IntoResponse {
    if !is_valid_scope_id(&scope) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_scope" })),
        );
    }
    let content = req.content.unwrap_or_default();
    let alias = req.alias.unwrap_or_else(|| "unnamed".to_owned());
    let hash = blake3_hex(content.as_bytes());
    {
        let mut scopes = state
            .default_home
            .scoped_hashes
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        scopes.entry(scope.clone()).or_default().insert(
            hash.clone(),
            ScopedHashRecord {
                scope_id: scope.clone(),
                alias: alias.clone(),
                content,
            },
        );
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "ok": true,
            "scopeId": scope,
            "hash": hash,
            "alias": alias,
            "redirectUrl": format!("/scope/{scope}/hash/{hash}")
        })),
    )
}

pub(crate) async fn scope_hash_redirect(
    State(state): State<AppState>,
    Path((scope, hash)): Path<(String, String)>,
) -> Response {
    if !is_valid_scope_id(&scope) || !is_hex64(&hash) {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
            .into_response();
    }
    match state.default_home.resolve_scoped_hash(&scope, &hash) {
        Some(rec) => {
            let encoded = urlencoding::encode(&rec.alias);
            (
                StatusCode::FOUND,
                [(
                    header::LOCATION,
                    format!("/scope/{}/file/{encoded}", rec.scope_id),
                )],
            )
                .into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
            .into_response(),
    }
}

pub(crate) async fn scope_file_get(
    State(state): State<AppState>,
    Path((scope, alias)): Path<(String, String)>,
) -> Response {
    let scopes = state
        .default_home
        .scoped_hashes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(map) = scopes.get(&scope)
        && let Some(rec) = map.values().find(|r| r.alias == alias)
    {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            rec.content.clone(),
        )
            .into_response();
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "ok": false, "error": "not_found" })),
    )
        .into_response()
}
