//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// QOTD API (`GET /api/qotd`, `POST /api/qotd`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct QotdQuery {
    pub(crate) date: Option<String>,
    pub(crate) corpus: Option<String>,
    pub(crate) oversize: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct QotdSubmitRequest {
    pub(crate) author: Option<String>,
    pub(crate) text: String,
}

pub(crate) fn select_daily_qotd(
    state: &DefaultHomeState,
    date_str: &str,
    empty_corpus: bool,
    oversize: bool,
) -> Value {
    if empty_corpus {
        return json!({
            "id": "q-fallback",
            "author": "ID Curated",
            "text": "Local-first tools keep working even when the corpus is empty.",
            "fallback": true,
            "date": date_str,
            "banner": "Local-first tools keep working even when the corpus is empty."
        });
    }
    let quotes = state
        .qotd_quotes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if quotes.is_empty() {
        return select_daily_qotd(state, date_str, true, oversize);
    }
    let digest = blake3_bytes(format!("qotd:{date_str}").as_bytes());
    let idx = usize::from(digest[0]) % quotes.len();
    let q = &quotes[idx];
    let raw_text = if oversize {
        let mut s = String::new();
        for i in 0..10 {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&q.text);
        }
        s
    } else {
        q.text.clone()
    };
    let banner = truncate_ellipsis(&raw_text, 120);
    json!({
        "id": q.id,
        "author": q.author,
        "text": raw_text,
        "date": date_str,
        "fallback": false,
        "banner": banner
    })
}

pub(crate) async fn api_qotd_get(
    State(state): State<AppState>,
    Query(query): Query<QotdQuery>,
) -> impl IntoResponse {
    let date = query.date.as_deref().unwrap_or("2026-11-30");
    let empty_corpus = query.corpus.as_deref() == Some("empty");
    let oversize = query.oversize.as_deref() == Some("1");
    let mut payload = select_daily_qotd(&state.default_home, date, empty_corpus, oversize);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), Value::Bool(true));
    }
    (StatusCode::OK, Json(payload))
}

pub(crate) async fn api_qotd_post(
    State(state): State<AppState>,
    Json(req): Json<QotdSubmitRequest>,
) -> impl IntoResponse {
    let text = req.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "empty_quote" })),
        );
    }
    let author = req
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Anonymous")
        .to_owned();
    let mut quotes = state
        .default_home
        .qotd_quotes
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let quote = QotdQuote {
        id: format!("q-{}", quotes.len() + 1),
        author,
        text: text.to_owned(),
    };
    quotes.push(quote.clone());
    (
        StatusCode::CREATED,
        Json(json!({ "ok": true, "quote": quote })),
    )
}

// =============================================================================
// Global All-`id` Interactive Stream + WebSocket (`/api/stream*`, `/ws/stream`)
// =============================================================================

pub(crate) async fn api_stream_get(State(state): State<AppState>) -> impl IntoResponse {
    let entries = state.default_home.snapshot_stream();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "entries": entries })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct StreamPostPayload {
    pub(crate) kind: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) body: Option<String>,
    #[serde(rename = "replyTo", alias = "reply_to")]
    pub(crate) reply_to: Option<String>,
    pub(crate) app_id: Option<String>,
    pub(crate) result_kind: Option<String>,
    pub(crate) outcome: Option<String>,
    pub(crate) app_result: Option<Value>,
}

pub(crate) async fn api_stream_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_json = content_type.contains("application/json");

    let parsed: StreamPostPayload = if is_json {
        match serde_json::from_slice(&raw) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "invalid_json" })),
                )
                    .into_response();
            }
        }
    } else {
        parse_form_stream_payload(&raw)
    };

    let kind = match parsed.kind.as_deref() {
        Some("chat" | "phpbb" | "tweet" | "app_result") => {
            parsed.kind.unwrap_or_else(|| "chat".to_owned())
        }
        _ => "chat".to_owned(),
    };
    let author = parsed
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anonymous")
        .to_owned();
    let reply_to = parsed
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let id = format!(
        "st-{}",
        state
            .default_home
            .next_stream_id
            .fetch_add(1, Ordering::Relaxed)
    );
    let entry = state.default_home.append_stream_entry(StreamEntry {
        id,
        kind,
        author,
        body: parsed.body.unwrap_or_default(),
        reply_to,
        app_id: parsed.app_id,
        result_kind: parsed.result_kind,
        outcome: parsed.outcome,
        app_result: parsed.app_result,
    });

    if is_json || accept.contains("application/json") {
        (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "entry": entry })),
        )
            .into_response()
    } else {
        Redirect::to("/?view=stream").into_response()
    }
}

pub(crate) async fn api_stream_reply(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> impl IntoResponse {
    let Some(parent) = req
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "missing_reply_target" })),
        );
    };
    let id = format!(
        "st-{}",
        state
            .default_home
            .next_stream_id
            .fetch_add(1, Ordering::Relaxed)
    );
    let entry = state.default_home.append_stream_entry(StreamEntry {
        id,
        kind: req.kind.unwrap_or_else(|| "chat".to_owned()),
        author: req.author.unwrap_or_else(|| "anonymous".to_owned()),
        body: req.body.unwrap_or_default(),
        reply_to: Some(parent),
        app_id: req.app_id,
        result_kind: req.result_kind,
        outcome: req.outcome,
        app_result: req.app_result,
    });
    (
        StatusCode::CREATED,
        Json(json!({ "ok": true, "entry": entry })),
    )
}

pub(crate) async fn api_stream_post_v2(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    let kind = req.kind.as_deref().unwrap_or("chat");
    if kind == "app_result" {
        let Some(ar) = req.app_result.as_ref().and_then(Value::as_object) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_app_result" })),
            )
                .into_response();
        };
        let rk = ar.get("result_kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(rk, "match" | "score" | "completion" | "artifact") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "unknown_result_kind" })),
            )
                .into_response();
        }
        let witnesses = ar
            .get("witnesses")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let attested = !witnesses.is_empty();
        if attested {
            let payload_val = json!({
                "app_id": ar.get("app_id").cloned().unwrap_or(Value::Null),
                "result_kind": rk,
                "outcome": ar.get("outcome").cloned().unwrap_or(Value::Null),
                "score": ar.get("score").cloned().unwrap_or(Value::Null),
            });
            let payload_bytes = serde_json::to_vec(&payload_val).unwrap_or_default();
            for w in &witnesses {
                let pub_hex = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                let sig_hex = w.get("signature").and_then(Value::as_str).unwrap_or("");
                if !verify_ed25519_hex(pub_hex, sig_hex, &payload_bytes) {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "ok": false, "error": "invalid_witness_signature" })),
                    )
                        .into_response();
                }
            }
        }
        let mut enriched = ar.clone();
        enriched.insert("attested".to_owned(), Value::Bool(attested));
        enriched.insert(
            "badge".to_owned(),
            Value::String(if attested {
                "attested".to_owned()
            } else {
                "unattested".to_owned()
            }),
        );
        let id = format!(
            "st-{}",
            state
                .default_home
                .next_stream_id
                .fetch_add(1, Ordering::Relaxed)
        );
        let summary = ar
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("app result")
            .to_owned();
        let item = state.default_home.append_stream_entry(StreamEntry {
            id,
            kind: "app_result".to_owned(),
            author: req.author.unwrap_or_else(|| "host".to_owned()),
            body: summary,
            reply_to: req.reply_to,
            app_id: ar
                .get("app_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            result_kind: Some(rk.to_owned()),
            outcome: ar
                .get("outcome")
                .and_then(Value::as_str)
                .map(str::to_owned),
            app_result: Some(Value::Object(enriched)),
        });
        return (
            StatusCode::OK,
            Json(json!({ "ok": true, "item": item })),
        )
            .into_response();
    }

    let id = format!(
        "st-{}",
        state
            .default_home
            .next_stream_id
            .fetch_add(1, Ordering::Relaxed)
    );
    let item = state.default_home.append_stream_entry(StreamEntry {
        id,
        kind: kind.to_owned(),
        author: req.author.unwrap_or_else(|| "anonymous".to_owned()),
        body: req.body.unwrap_or_default(),
        reply_to: req.reply_to,
        app_id: req.app_id,
        result_kind: req.result_kind,
        outcome: req.outcome,
        app_result: req.app_result,
    });
    (StatusCode::CREATED, Json(json!({ "ok": true, "item": item }))).into_response()
}

pub(crate) async fn ws_stream_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_stream_ws(socket, Arc::clone(&state.default_home)))
}

pub(crate) async fn handle_stream_ws(mut socket: WebSocket, home: Arc<DefaultHomeState>) {
    let snapshot = home.snapshot_stream();
    if let Ok(payload) = serde_json::to_string(&json!({ "type": "snapshot", "entries": snapshot }))
        && socket.send(Message::Text(payload.into())).await.is_err()
    {
        return;
    }
    let mut rx = home.stream_tx.subscribe();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(req) = serde_json::from_str::<StreamPostPayload>(text.as_str()) {
                            let id = format!("st-{}", home.next_stream_id.fetch_add(1, Ordering::Relaxed));
                            let _ = home.append_stream_entry(StreamEntry {
                                id,
                                kind: req.kind.unwrap_or_else(|| "chat".to_owned()),
                                author: req.author.unwrap_or_else(|| "ws-client".to_owned()),
                                body: req.body.unwrap_or_default(),
                                reply_to: req.reply_to,
                                app_id: req.app_id,
                                result_kind: req.result_kind,
                                outcome: req.outcome,
                                app_result: req.app_result,
                            });
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                if let Ok(entry) = broadcast_msg
                    && let Ok(payload) = serde_json::to_string(&json!({ "type": "entry", "entry": entry }))
                    && socket.send(Message::Text(payload.into())).await.is_err()
                {
                    break;
                }
            }
        }
    }
}

pub(crate) fn parse_form_stream_payload(raw: &[u8]) -> StreamPostPayload {
    let text = String::from_utf8_lossy(raw);
    let mut kind = None;
    let mut author = None;
    let mut body = None;
    let mut reply_to = None;
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            match k {
                "kind" => kind = Some(decoded),
                "author" => author = Some(decoded),
                "body" => body = Some(decoded),
                "replyTo" | "reply_to" => reply_to = Some(decoded),
                _ => {}
            }
        }
    }
    StreamPostPayload {
        kind,
        author,
        body,
        reply_to,
        app_id: None,
        result_kind: None,
        outcome: None,
        app_result: None,
    }
}

// =============================================================================
// Discover / Sidebar & Provenance Recommendations
// =============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct ViewerQuery {
    pub(crate) viewer: Option<String>,
}

pub(crate) fn build_recommendations_payload(viewer: &str) -> Value {
    let all_recs = [
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-quote-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:00:00Z",
                "version": 1,
                "inputs_ref": "inputs:seed-v1",
                "payload": {
                    "title": "Spec Excerpt",
                    "reason": "Quoted by Root Design Note",
                    "rule_id": "graph-neighbor"
                }
            }),
        ),
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-reply-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:05:00Z",
                "version": 2,
                "inputs_ref": "inputs:seed-v2",
                "payload": {
                    "title": "Peer Review Comment",
                    "reason": "Recent reply in workspace",
                    "rule_id": "recent-reply"
                }
            }),
        ),
        (
            &["alice"][..],
            json!({
                "object_id": "obj-private-secret",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:10:00Z",
                "version": 3,
                "inputs_ref": "inputs:seed-v3",
                "payload": {
                    "title": "Confidential Private Memo",
                    "reason": "Private doc",
                    "rule_id": "private"
                }
            }),
        ),
    ];

    let envelopes: Vec<Value> = all_recs
        .into_iter()
        .filter(|(readers, _)| readers.contains(&viewer))
        .map(|(_, env)| env)
        .collect();

    json!({
        "ok": true,
        "viewer": viewer,
        "envelopes": envelopes,
        "retentionPolicies": {
            "hot-short": { "window_hours": 24, "floor_count": 2 },
            "recommendation": { "window_days": 30, "floor_count": 10 },
            "search-history": { "window_days": 90, "floor_count": 20, "query_text_enabled": false },
            "snapshot-audit": { "window_days": 365, "floor_count": 50 }
        },
        "sidebar": {
            "recent": [{ "id": "obj-root", "title": "Root Design Note" }],
            "recommendations": envelopes,
            "activity": [{ "id": "act-1", "summary": "bob replied to Root Design Note" }]
        }
    })
}

pub(crate) async fn api_recommendations(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    (StatusCode::OK, Json(build_recommendations_payload(viewer)))
}

pub(crate) async fn api_home_sidebar(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    let full = build_recommendations_payload(viewer);
    let sidebar = full.get("sidebar").cloned().unwrap_or_else(|| json!({}));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "viewer": viewer,
            "recent": sidebar.get("recent").cloned().unwrap_or_else(|| json!([])),
            "recommendations": sidebar.get("recommendations").cloned().unwrap_or_else(|| json!([])),
            "activity": sidebar.get("activity").cloned().unwrap_or_else(|| json!([])),
        })),
    )
}
