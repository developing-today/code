//! HTTP mount for the keyless-custody login routes (#13710).
//!
//! [`login_router`] serves every [`LoginAuthorizer`] route that has a wire
//! form, at the method and path [`LoginRoute`] names, with request and
//! response bodies in the canonical CBOR of [`id_store::login_wire`].
//!
//! `POST /login/bindings` is not mounted. It enrols an in-process
//! authenticated account and has no wire form, so a remote client enrols
//! through a login session at `POST /login/session/bindings`.
//!
//! The router is not merged into the main web app here. A server mounts it
//! once it has built its authorizer (binding store, OPAQUE server setup,
//! OIDC provider) from its own configuration.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use id_store::login_authorizer::{LoginAuthorizer, LoginRoute};
use id_store::login_wire;

/// Every route [`login_router`] mounts; all routes but
/// [`LoginRoute::EnrolBinding`].
pub const MOUNTED_ROUTES: [LoginRoute; 11] = [
    LoginRoute::UpdateBinding,
    LoginRoute::ReadBinding,
    LoginRoute::IssueChallenge,
    LoginRoute::VerifyChallenge,
    LoginRoute::OpaqueRegistrationStart,
    LoginRoute::OpaqueRegistrationFinish,
    LoginRoute::OpaqueLoginStart,
    LoginRoute::OpaqueLoginFinish,
    LoginRoute::OidcLoginStart,
    LoginRoute::OidcLoginFinish,
    LoginRoute::EnrolWithSession,
];

/// A handler that serves one login route.
macro_rules! serve_at {
    ($route:expr) => {
        |State(authorizer): State<Arc<LoginAuthorizer>>, headers: HeaderMap, body: Bytes| {
            serve_route(authorizer, $route, headers, body)
        }
    };
}

/// The login routes over HTTP, served by `authorizer`.
///
/// Each request must carry `Content-Type: application/cbor` (415
/// otherwise) and a body of at most [`login_wire::MAX_BODY_BYTES`]. A body
/// that does not decode is answered 400 with the decoder's reason. A
/// request the authorizer refuses is answered 403 with a fixed message, so
/// the answer does not tell a caller which check failed.
pub fn login_router(authorizer: Arc<LoginAuthorizer>) -> Router {
    Router::new()
        .route(
            LoginRoute::ReadBinding.path(),
            get(serve_at!(LoginRoute::ReadBinding)).put(serve_at!(LoginRoute::UpdateBinding)),
        )
        .route(
            LoginRoute::IssueChallenge.path(),
            post(serve_at!(LoginRoute::IssueChallenge)),
        )
        .route(
            LoginRoute::VerifyChallenge.path(),
            post(serve_at!(LoginRoute::VerifyChallenge)),
        )
        .route(
            LoginRoute::OpaqueRegistrationStart.path(),
            post(serve_at!(LoginRoute::OpaqueRegistrationStart)),
        )
        .route(
            LoginRoute::OpaqueRegistrationFinish.path(),
            post(serve_at!(LoginRoute::OpaqueRegistrationFinish)),
        )
        .route(
            LoginRoute::OpaqueLoginStart.path(),
            post(serve_at!(LoginRoute::OpaqueLoginStart)),
        )
        .route(
            LoginRoute::OpaqueLoginFinish.path(),
            post(serve_at!(LoginRoute::OpaqueLoginFinish)),
        )
        .route(
            LoginRoute::OidcLoginStart.path(),
            post(serve_at!(LoginRoute::OidcLoginStart)),
        )
        .route(
            LoginRoute::OidcLoginFinish.path(),
            post(serve_at!(LoginRoute::OidcLoginFinish)),
        )
        .route(
            LoginRoute::EnrolWithSession.path(),
            post(serve_at!(LoginRoute::EnrolWithSession)),
        )
        .layer(DefaultBodyLimit::max(login_wire::MAX_BODY_BYTES))
        .with_state(authorizer)
}

/// Whether the request declares the login wire's content type.
fn is_login_wire(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(login_wire::CONTENT_TYPE))
}

/// Seconds since the Unix epoch; 0 if the clock is before it.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Decode, dispatch and encode one request. The authorizer may touch its
/// store or an OIDC provider, so it runs off the async workers.
async fn serve_route(
    authorizer: Arc<LoginAuthorizer>,
    route: LoginRoute,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !is_login_wire(&headers) {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            [(header::CACHE_CONTROL, "no-store")],
            format!("login routes take {}", login_wire::CONTENT_TYPE),
        )
            .into_response();
    }
    let request = match login_wire::decode_request(route, &body) {
        Ok(request) => request,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                [(header::CACHE_CONTROL, "no-store")],
                format!("{error:#}"),
            )
                .into_response();
        }
    };
    let now = unix_now();
    let answered = tokio::task::spawn_blocking(move || authorizer.dispatch(request, now)).await;
    match answered {
        Ok(Ok(response)) => match login_wire::encode_response(&response) {
            Ok(bytes) => (
                [
                    (header::CONTENT_TYPE, login_wire::CONTENT_TYPE),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                bytes,
            )
                .into_response(),
            Err(error) => {
                tracing::warn!(
                    path = route.path(),
                    "login response did not encode: {error:#}"
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    [(header::CACHE_CONTROL, "no-store")],
                )
                    .into_response()
            }
        },
        Ok(Err(error)) => {
            tracing::debug!(path = route.path(), "login refused: {error:#}");
            (
                StatusCode::FORBIDDEN,
                [(header::CACHE_CONTROL, "no-store")],
                "login refused",
            )
                .into_response()
        }
        Err(error) => {
            tracing::warn!(path = route.path(), "login dispatch failed: {error}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response()
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Arc;

    use axum::{
        Router,
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode, header},
    };
    use ed25519_dalek::SigningKey;
    use id_core::canonical_cbor::{Value, encode_canonical};
    use id_core::login_binding::{
        AuthAccount, BindingStatement, ChallengePurpose, CustodyProfile, SignedBinding,
    };
    use id_core::opaque_login::{OpaqueServer, client_login_start, client_registration_start};
    use id_store::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
    use id_store::login_binding::LoginBindingStore;
    use id_store::login_wire;
    use id_store::opaque_accounts::OpaqueAccountStore;
    use redb::Database;
    use tempfile::tempdir;
    use tower::ServiceExt;

    use super::{MOUNTED_ROUTES, login_router};

    fn router(directory: &tempfile::TempDir) -> Router {
        let database = Arc::new(Database::create(directory.path().join("id.redb")).unwrap());
        let store = LoginBindingStore::new(Arc::clone(&database)).unwrap();
        let accounts = OpaqueAccountStore::new(database).unwrap();
        let authorizer = LoginAuthorizer::new(store, "id-login", 300)
            .unwrap()
            .with_opaque(OpaqueServer::generate(), accounts);
        login_router(Arc::new(authorizer))
    }

    fn wire_request(route: LoginRoute, body: Vec<u8>) -> Request<Body> {
        Request::builder()
            .method(Method::from_bytes(route.method().as_bytes()).unwrap())
            .uri(route.path())
            .header(header::CONTENT_TYPE, login_wire::CONTENT_TYPE)
            .body(Body::from(body))
            .unwrap()
    }

    /// Send `request` as a remote client would; the status, and the
    /// decoded answer when the status is 200.
    async fn call(router: &Router, request: &LoginRequest) -> (StatusCode, Option<LoginResponse>) {
        let (route, body) = login_wire::encode_request(request).unwrap();
        let answer = router
            .clone()
            .oneshot(wire_request(route, body))
            .await
            .unwrap();
        let status = answer.status();
        if status != StatusCode::OK {
            return (status, None);
        }
        assert_eq!(
            answer.headers()[header::CONTENT_TYPE],
            login_wire::CONTENT_TYPE
        );
        let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        (
            status,
            Some(login_wire::decode_response(route, &bytes).unwrap()),
        )
    }

    async fn answer(router: &Router, request: &LoginRequest) -> LoginResponse {
        let (status, response) = call(router, request).await;
        assert_eq!(status, StatusCode::OK);
        response.unwrap()
    }

    fn first(account: &AuthAccount, key: &SigningKey) -> SignedBinding {
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [4; 32],
            generation: 1,
            prev: None,
        };
        SignedBinding::enrol(statement, key).unwrap()
    }

    #[tokio::test]
    async fn opaque_login_enrol_and_challenge_over_http() {
        let directory = tempdir().unwrap();
        let router = router(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::opaque("alice").unwrap();
        let password = b"correct horse";

        let (request, pending) = client_registration_start(password).unwrap();
        let LoginResponse::OpaqueRegistrationResponse(response) = answer(
            &router,
            &LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request,
            },
        )
        .await
        else {
            panic!("registration start answers with the OPRF response");
        };
        let upload = pending.finish(password, &response, &key).unwrap();
        assert_eq!(
            answer(
                &router,
                &LoginRequest::OpaqueRegistrationFinish {
                    account: account.clone(),
                    upload,
                    authority: None,
                },
            )
            .await,
            LoginResponse::OpaqueRegistered
        );

        let (request, pending) = client_login_start(password).unwrap();
        let LoginResponse::OpaqueLoginStarted { handle, response } = answer(
            &router,
            &LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request,
            },
        )
        .await
        else {
            panic!("login start answers with a handle");
        };
        let (finalization, unwrapper) = pending.finish(password, &response).unwrap();
        let LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key,
        } = answer(
            &router,
            &LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            },
        )
        .await
        else {
            panic!("login finish answers with a session");
        };
        let recovered = unwrapper.unwrap_id_key(&wrapped_id_key).unwrap();
        assert_eq!(recovered.to_bytes(), key.to_bytes());

        let read = LoginRequest::Read {
            account: account.clone(),
        };
        assert_eq!(
            answer(&router, &read).await,
            LoginResponse::CurrentBinding(None)
        );
        let LoginResponse::Binding(stored) = answer(
            &router,
            &LoginRequest::EnrolWithSession {
                session,
                signed: first(&account, &recovered),
            },
        )
        .await
        else {
            panic!("session enrolment answers with the binding");
        };
        assert_eq!(
            answer(&router, &read).await,
            LoginResponse::CurrentBinding(Some(stored))
        );

        let LoginResponse::Challenge(challenge) = answer(
            &router,
            &LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
        )
        .await
        else {
            panic!("issue answers with a challenge");
        };
        let response = challenge.sign(&recovered).unwrap();
        let LoginResponse::Verified(verified) =
            answer(&router, &LoginRequest::VerifyChallenge { response }).await
        else {
            panic!("verify answers with the verified challenge");
        };
        assert_eq!(verified.signer, key.verifying_key().to_bytes());

        // A replayed response is refused, with no detail.
        let (status, _) = call(&router, &LoginRequest::VerifyChallenge { response }).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn every_wire_route_is_mounted_and_enrol_is_not() {
        let directory = tempdir().unwrap();
        let router = router(&directory);
        let empty = encode_canonical(&Value::Map(Vec::new())).unwrap();
        for route in MOUNTED_ROUTES {
            let status = router
                .clone()
                .oneshot(wire_request(route, empty.clone()))
                .await
                .unwrap()
                .status();
            assert!(
                status != StatusCode::NOT_FOUND && status != StatusCode::METHOD_NOT_ALLOWED,
                "{} {} answered {status}",
                route.method(),
                route.path()
            );
        }
        let status = router
            .clone()
            .oneshot(wire_request(LoginRoute::EnrolBinding, empty))
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn bad_bodies_and_media_types_are_refused() {
        let directory = tempdir().unwrap();
        let router = router(&directory);
        let route = LoginRoute::IssueChallenge;

        let wrong_type = Request::builder()
            .method(Method::POST)
            .uri(route.path())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let status = router.clone().oneshot(wrong_type).await.unwrap().status();
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let garbage = router
            .clone()
            .oneshot(wire_request(route, vec![0xff, 0x00]))
            .await
            .unwrap()
            .status();
        assert_eq!(garbage, StatusCode::BAD_REQUEST);

        let oversized = router
            .clone()
            .oneshot(wire_request(route, vec![0; login_wire::MAX_BODY_BYTES + 1]))
            .await
            .unwrap()
            .status();
        assert_eq!(oversized, StatusCode::PAYLOAD_TOO_LARGE);

        // OIDC is not configured on this authorizer: refused, not a crash.
        let (status, _) = call(&router, &LoginRequest::OidcLoginStart).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn login_responses_forbid_caching() {
        let directory = tempdir().unwrap();
        let router = router(&directory);
        let route = LoginRoute::IssueChallenge;

        let wrong_type = Request::builder()
            .method(Method::POST)
            .uri(route.path())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let resp_415 = router.clone().oneshot(wrong_type).await.unwrap();
        assert_eq!(resp_415.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(resp_415.headers()[header::CACHE_CONTROL], "no-store");

        let resp_400 = router
            .clone()
            .oneshot(wire_request(route, vec![0xff, 0x00]))
            .await
            .unwrap();
        assert_eq!(resp_400.status(), StatusCode::BAD_REQUEST);
        assert_eq!(resp_400.headers()[header::CACHE_CONTROL], "no-store");

        let (oidc_route, oidc_body) =
            login_wire::encode_request(&LoginRequest::OidcLoginStart).unwrap();
        let resp_403 = router
            .clone()
            .oneshot(wire_request(oidc_route, oidc_body))
            .await
            .unwrap();
        assert_eq!(resp_403.status(), StatusCode::FORBIDDEN);
        assert_eq!(resp_403.headers()[header::CACHE_CONTROL], "no-store");
    }
}
