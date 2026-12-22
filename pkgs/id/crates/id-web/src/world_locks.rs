//! HTTP routes for a world's admission locks and account tags (#21488
//! slice 4d): the web equivalents of `id world lock` and `id world tag`.
//!
//! Each route carries one admission frame to the world actor through
//! [`admission_http`], so the rules match the session carrier exactly.
//! The admin token comes in `x-world-admin-token` or as
//! `Authorization: Bearer <secret>`, as on every admin route. Otherwise a signed
//! request comes in the `x-id-key`, `x-id-at`, `x-id-nonce` and
//! `x-id-signature` headers, signed over the frame's canonical target,
//! not this route's path, so one signature works on either carrier:
//!
//! | Route | Signed method and target | Signed body |
//! | --- | --- | --- |
//! | `GET /api/world/{w}/locks` | `GET /world/<w>/locks` | empty |
//! | `PUT /api/world/{w}/locks/{verb}` | `PUT /world/<w>/locks/<verb>` | the lock as compact JSON |
//! | `DELETE /api/world/{w}/locks/{verb}` | `DELETE /world/<w>/locks/<verb>` | empty |
//! | `GET /api/world/{w}/locks/{verb}/test/{subject}?scopes=a,b` | `GET /world/<w>/locks/<verb>/test/<subject>` | the scope names as a compact JSON array, or empty |
//! | `PUT /api/world/{w}/tags/{subject}/{tag}` | `PUT /world/<w>/tags/<subject>/<tag>` | empty |
//! | `DELETE /api/world/{w}/tags/{subject}/{tag}` | `DELETE /world/<w>/tags/<subject>/<tag>` | empty |
//!
//! A lock's PUT body is the lock expression as JSON. The answer is the
//! session's server frame as JSON.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use id_worlds::world_session::{AdmissionHttpError, admission_http};
use serde::Deserialize;
use serde_json::{Value, json};

use super::world_ws::{WorldWebState, admin_secret, lease_failure_response, refusal_status};

/// The lock and tag routes, merged into the shared world HTTP surface.
pub(super) fn lock_routes() -> axum::Router<WorldWebState> {
    axum::Router::new()
        .route("/api/world/{world}/locks", axum::routing::get(list_locks))
        .route(
            "/api/world/{world}/locks/{verb}",
            axum::routing::put(set_lock).delete(clear_lock),
        )
        .route(
            "/api/world/{world}/locks/{verb}/test/{subject}",
            axum::routing::get(test_lock),
        )
        .route(
            "/api/world/{world}/tags/{subject}/{tag}",
            axum::routing::put(add_tag).delete(remove_tag),
        )
}

/// `admin_token` and `signed` as the frame carries them, read from the
/// request headers.
fn credentials(headers: &HeaderMap) -> serde_json::Map<String, Value> {
    let text = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let mut fields = serde_json::Map::new();
    if let Some(token) = admin_secret(headers) {
        fields.insert("admin_token".to_owned(), Value::String(token.to_owned()));
    }
    if let (Some(key), Some(at), Some(nonce), Some(signature)) = (
        text("x-id-key"),
        text("x-id-at").and_then(|at| at.parse::<u64>().ok()),
        text("x-id-nonce"),
        text("x-id-signature"),
    ) {
        fields.insert(
            "signed".to_owned(),
            json!({"key": key, "at": at, "nonce": nonce, "signature": signature}),
        );
    }
    fields
}

/// Carry `frame`, with the request's credentials, to `world`.
async fn answer(
    state: WorldWebState,
    headers: &HeaderMap,
    world: &str,
    mut frame: Value,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Value::Object(fields) = &mut frame {
        fields.extend(credentials(headers));
    }
    match admission_http(&hub, Some(world), frame).await {
        Ok(answer) => ([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response(),
        Err(AdmissionHttpError::Lease(error)) => lease_failure_response(&error),
        Err(AdmissionHttpError::Refused(error)) => (
            refusal_status(&error),
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": format!("{error:#}") })),
        )
            .into_response(),
    }
}

async fn list_locks(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path(world): Path<String>,
) -> Response {
    answer(state, &headers, &world, json!({"type": "get_world_locks"})).await
}

async fn set_lock(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path((world, verb)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let lock: Value = match id_core::json_unique::from_slice_without_duplicate_keys(&body) {
        Ok(lock) => lock,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                [(header::CACHE_CONTROL, "no-store")],
                Json(json!({ "error": format!("invalid lock: {error}") })),
            )
                .into_response();
        }
    };
    let frame = json!({"type": "set_world_lock", "verb": verb, "lock": lock});
    answer(state, &headers, &world, frame).await
}

async fn clear_lock(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path((world, verb)): Path<(String, String)>,
) -> Response {
    let frame = json!({"type": "clear_world_lock", "verb": verb});
    answer(state, &headers, &world, frame).await
}

/// The optional `scopes` query of a lock test: comma-separated scope names.
#[derive(Debug, Deserialize)]
struct TestQuery {
    scopes: Option<String>,
}

/// Splits a comma-separated `scopes` query string into trimmed,
/// non-empty, deduplicated scope names while preserving first-seen order.
fn parse_scopes(raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for scope in raw.split(',').map(str::trim).filter(|name| !name.is_empty()) {
        if !out.contains(&scope) {
            out.push(scope);
        }
    }
    out
}

async fn test_lock(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path((world, verb, subject)): Path<(String, String, String)>,
    Query(query): Query<TestQuery>,
) -> Response {
    let mut frame = json!({"type": "test_world_lock", "verb": verb, "subject": subject});
    if let Some(scopes) = query.scopes {
        let names = parse_scopes(&scopes);
        frame["scopes"] = json!(names);
    }
    answer(state, &headers, &world, frame).await
}

async fn add_tag(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path((world, subject, tag)): Path<(String, String, String)>,
) -> Response {
    let frame = json!({"type": "add_tag", "subject": subject, "tag": tag});
    answer(state, &headers, &world, frame).await
}

async fn remove_tag(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Path((world, subject, tag)): Path<(String, String, String)>,
) -> Response {
    let frame = json!({"type": "remove_tag", "subject": subject, "tag": tag});
    answer(state, &headers, &world, frame).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use id_core::time::unix_ms;
    use id_directory::directory_auth::sign_request;
    use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, hex_encode};
    use id_worlds::world_hub::WorldHub;
    use id_worlds::world_session::WorldService;
    use tower::ServiceExt as _;

    /// A keyed account with no world powers.
    fn plain_key() -> SigningKey {
        SigningKey::from_bytes(&[9; 32])
    }

    fn app() -> axum::Router {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let account = hex_encode(&plain_key().verifying_key().to_bytes());
        core.directory_mut().sign_up_keyed(&account, "Pat").unwrap();
        let hub = WorldHub::single(WorldService::new(
            WorldHandle::spawn(core),
            Some("secret".to_owned()),
        ));
        lock_routes().with_state(WorldWebState {
            hub: Some(hub),
            cookie_secure: false,
            https_sessions: super::super::world_ws::HeldHttpsSessions::default(),
        })
    }

    async fn call(
        app: &axum::Router,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: &str,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request = request.header("x-world-admin-token", token);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    #[tokio::test]
    async fn the_admin_sets_lists_and_clears_a_lock_over_http() {
        let app = app();
        let (status, answer) = call(
            &app,
            "PUT",
            "/api/world/lobby/locks/speak",
            Some("secret"),
            r#"{"not": {"tag": "muted"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["type"], "world_lock");
        assert_eq!(answer["version"], 1);
        let (status, answer) =
            call(&app, "GET", "/api/world/lobby/locks", Some("secret"), "").await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["locks"][0]["verb"], "speak");
        let (status, answer) = call(
            &app,
            "DELETE",
            "/api/world/lobby/locks/speak",
            Some("secret"),
            "",
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["cleared"], true);
    }

    #[tokio::test]
    async fn a_signed_request_over_the_frame_target_is_judged_by_world_powers() {
        let app = app();
        let signed = sign_request(
            &plain_key(),
            "GET",
            "/world/lobby/locks",
            b"",
            unix_ms(),
            "n1",
        )
        .unwrap();
        let request = Request::builder()
            .method("GET")
            .uri("/api/world/lobby/locks")
            .header("x-id-key", &signed.key)
            .header("x-id-at", signed.at.to_string())
            .header("x-id-nonce", &signed.nonce)
            .header("x-id-signature", &signed.signature)
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        // The signature checks, and the account lacks SEE_LOCKS.
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn strangers_bad_locks_and_unknown_worlds_are_refused() {
        let app = app();
        let (status, _) = call(&app, "GET", "/api/world/lobby/locks", None, "").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(&app, "GET", "/api/world/lobby/locks", Some("guess"), "").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(
            &app,
            "PUT",
            "/api/world/lobby/locks/speak",
            Some("secret"),
            "{not json",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(
            &app,
            "PUT",
            "/api/world/lobby/locks/fly",
            Some("secret"),
            r#"{"tag": "x"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(&app, "GET", "/api/world/nowhere/locks", Some("secret"), "").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[test]
    fn parse_scopes_trims_skips_empty_and_deduplicates_in_order() {
        assert_eq!(parse_scopes(""), Vec::<&str>::new());
        assert_eq!(parse_scopes(" , , "), Vec::<&str>::new());
        assert_eq!(
            parse_scopes(" alpha, beta ,alpha, ,gamma, beta "),
            vec!["alpha", "beta", "gamma"]
        );
    }

    #[test]
    fn credentials_ignores_blank_signed_headers() {
        let mut headers = HeaderMap::new();
        headers.insert("x-id-key", "   ".parse().unwrap());
        headers.insert("x-id-at", "1700000000".parse().unwrap());
        headers.insert("x-id-nonce", "n1".parse().unwrap());
        headers.insert("x-id-signature", "sig".parse().unwrap());
        assert!(!credentials(&headers).contains_key("signed"));

        headers.insert("x-id-key", " key-1 ".parse().unwrap());
        let fields = credentials(&headers);
        assert_eq!(fields["signed"]["key"], "key-1");
        assert_eq!(fields["signed"]["at"], 1_700_000_000_u64);
    }

    #[tokio::test]
    async fn refusal_and_bad_lock_responses_include_no_store_cache_control() {
        let app = app();
        let refusal = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/world/lobby/locks")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refusal.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            refusal.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );

        let bad_lock = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/world/lobby/locks/speak")
                    .header("x-world-admin-token", "secret")
                    .body(Body::from("{not json"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_lock.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            bad_lock.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
    }
}
