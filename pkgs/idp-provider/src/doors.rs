//! Federated door handlers (#13411/#13412/#13414, linking per
//! #13415): `GET /door/{name}/start` and `GET /door/{name}/callback`.
//!
//! The shape mirrors the local door's discipline exactly:
//!
//! - `start` validates the relying party's authorize request with
//!   the same checks as `/authorize` (static client registry,
//!   redirect URI, code + PKCE S256, `openid` scope) *before* the
//!   user is sent anywhere, parks the request server-side under a
//!   random state handle, and redirects to the upstream.
//! - `callback` consumes the state handle (single-use), exchanges
//!   the upstream code, verifies the upstream identity (OIDC: the
//!   ID token's signature against the upstream JWKS plus iss/aud/
//!   exp/nonce; GitHub: the numeric user id), then resolves the
//!   identity: a store row's status decides for known identities
//!   (#16749), and the deny-by-default allowlist gates identities
//!   the store has never seen — before any link or code exists.
//! - Linking (#13415) and enrollment (#15249): an allowlisted
//!   identity the store has never seen enrolls by this login into
//!   a fresh account of its own holding only `read-only` (design
//!   #9086 §4.4), with the link written to the identity history
//!   and the audit record; the config account's own door
//!   identities are the ones declared in its config row, seeded
//!   active at startup. An identity an operator has unlinked is
//!   denied (`identity_unlinked`) — unlinking is never silently
//!   undone by a login.
//! - On success the handler mints one of *our* authorization codes
//!   (the same code store as the local door) and redirects to the
//!   relying party. Every outcome — redirect, denial, link — is
//!   audited; a failed audit write fails the attempt closed.

use crate::flow::{AuthorizeParams, FlowState, denied, err_json, validate_authorize_request};
use crate::registry::{now_unix, random_b64url, url_encode};
use crate::upstream::{
    DoorRuntime, exchange_upstream_code, fetch_github_user, fetch_github_verified_email,
    fetch_upstream_jwks, subject_from_claims, verified_oidc_email, verify_upstream_id_token,
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const PENDING_TTL_SECS: i64 = 300;

/// A relying party's authorize request, parked server-side while
/// the user is at the upstream door.
#[derive(Clone)]
pub struct PendingDoor {
    pub continuation: DoorContinuation,
    pub door: String,
    pub upstream_nonce: Option<String>,
    pub pkce_verifier: Option<String>,
    /// A parked first factor this door login is the second step of
    /// (#13974), carried from the start link.
    pub factor_pending: Option<String>,
    pub expires_at: i64,
}

/// Only server-validated protocol state crosses the upstream round trip.
#[derive(Clone)]
pub enum DoorContinuation {
    Oidc(crate::factors::Continuation),
    Saml(crate::saml::sso::PendingRequest),
    Link {
        account_id: String,
        actor_identity_key: String,
    },
}

impl DoorContinuation {
    fn client_id(&self) -> &str {
        match self {
            Self::Oidc(request) => &request.client_id,
            Self::Saml(request) => request.entity_id(),
            Self::Link { .. } => "",
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

fn find_door<'a>(flow: &'a FlowState, name: &str) -> Option<&'a DoorRuntime> {
    flow.doors.iter().find(|d| d.name() == name)
}

fn endpoint(name: &str) -> String {
    format!("door/{name}")
}

pub async fn door_start(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    Query(p): Query<AuthorizeParams>,
) -> Response {
    let flow = match &st.flow {
        Some(f) => f,
        None => {
            return err_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "server_error",
                "authorization flow is not configured on this provider instance",
            );
        }
    };
    let client_id = p.client_id.clone().unwrap_or_default();
    let door = match find_door(flow, &name) {
        Some(d) => d,
        None => {
            return denied(
                flow,
                &endpoint(&name),
                "unknown_door",
                &client_id,
                "",
                StatusCode::NOT_FOUND,
                "invalid_request",
                "unknown door",
            );
        }
    };
    // The relying party's request must be valid before the user is
    // sent upstream — same checks (and audit rows) as /authorize.
    let valid = match validate_authorize_request(flow, &p) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if !door.enabled() {
        return denied(
            flow,
            &endpoint(&name),
            "door_not_configured",
            &client_id,
            "",
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "this door is not configured on this provider instance",
        );
    }

    start_upstream(
        flow,
        door,
        &name,
        DoorContinuation::Oidc(crate::factors::Continuation {
            client_id: valid.client_id,
            redirect_uri: valid.redirect_uri,
            code_challenge: valid.code_challenge,
            nonce: p.nonce,
            scope: valid.scope,
            rp_state: p.state,
        }),
        p.factor_pending,
        now_unix() + PENDING_TTL_SECS,
    )
}

/// `POST /account/doors/{name}/start` (#13415): an authenticated
/// account begins linking a federated door. No relying-party
/// authorize request is validated and no code will be minted —
/// the continuation carries the account the session acts for, and
/// the callback revalidates that same account session before linking.
pub async fn door_link_start(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    let flow = match &st.flow {
        Some(f) => f,
        None => {
            return err_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "server_error",
                "authorization flow is not configured on this provider instance",
            );
        }
    };
    let session = match crate::account::require_session(flow, &headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = crate::account::rate_limit(flow, &session) {
        return resp;
    }
    let Some(door) = find_door(flow, &name).filter(|door| door.enabled()) else {
        return denied(
            flow,
            &endpoint(&name),
            "door_not_configured",
            "",
            &session.identity_key,
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "this door is not configured or disabled",
        );
    };
    if flow
        .audit
        .record(
            "account/link",
            "challenge",
            "upstream_redirect",
            &session.identity_key,
            "",
        )
        .is_err()
    {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "audit write failed",
        );
    }
    start_upstream(
        flow,
        door,
        &name,
        DoorContinuation::Link {
            account_id: session.account_id.clone(),
            actor_identity_key: session.identity_key.clone(),
        },
        None,
        now_unix() + PENDING_TTL_SECS,
    )
}

#[derive(Default, Deserialize)]
pub struct SamlStartParams {
    handle: Option<String>,
}

/// The browser selects only a door and an opaque handle, never assertion fields.
pub async fn saml_door_start(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    Query(params): Query<SamlStartParams>,
) -> Response {
    let (Some(flow), Some(_)) = (&st.flow, &st.saml_metadata) else {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "SAML SSO is not configured",
        );
    };
    // Do not burn the local request merely for selecting a disabled/unknown door.
    let Some(door) = find_door(flow, &name).filter(|door| door.enabled()) else {
        return denied(
            flow,
            &endpoint(&name),
            "door_not_configured",
            "",
            "",
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "door unavailable",
        );
    };
    let request = match st
        .saml_runtime
        .consume(params.handle.as_deref().unwrap_or(""))
    {
        Ok(request) => request,
        Err(reason) => {
            return denied(
                flow,
                &endpoint(&name),
                reason,
                "",
                "",
                StatusCode::FORBIDDEN,
                "access_denied",
                reason,
            );
        }
    };
    let expires_at = request.expires_at().min(now_unix() + PENDING_TTL_SECS);
    start_upstream(
        flow,
        door,
        &name,
        DoorContinuation::Saml(request),
        None,
        expires_at,
    )
}

fn start_upstream(
    flow: &FlowState,
    door: &DoorRuntime,
    name: &str,
    continuation: DoorContinuation,
    factor_pending: Option<String>,
    expires_at: i64,
) -> Response {
    let client_id = continuation.client_id().to_string();
    let handle = random_b64url(32);
    let is_oidc = door.config.kind == "oidc";
    let upstream_nonce = if is_oidc {
        Some(random_b64url(16))
    } else {
        None
    };
    let pkce_verifier = if is_oidc {
        Some(random_b64url(32))
    } else {
        None
    };
    let pending = PendingDoor {
        continuation,
        door: name.to_string(),
        upstream_nonce: upstream_nonce.clone(),
        pkce_verifier: pkce_verifier.clone(),
        factor_pending,
        expires_at,
    };
    match flow.pending_doors.lock() {
        Ok(mut map) => {
            let now = now_unix();
            map.retain(|_, v| v.expires_at >= now);
            map.insert(handle.clone(), pending);
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "door state store unavailable",
            );
        }
    }
    let _ = flow.audit.record(
        &endpoint(&name),
        "challenge",
        "upstream_redirect",
        &client_id,
        "",
    );

    let callback = door.callback_uri(&flow.issuer);
    let mut params: Vec<(&str, String)> = vec![
        ("client_id", door.config.client_id.clone()),
        ("redirect_uri", callback),
        ("state", handle),
    ];
    if is_oidc {
        let scope = if door.config.scopes.is_empty() {
            "openid".to_string()
        } else {
            door.config.scopes.join(" ")
        };
        let scope = if !scope.split_whitespace().any(|s| s == "email") {
            format!("{scope} email")
        } else {
            scope
        };
        params.push(("response_type", "code".to_string()));
        params.push(("scope", scope));
        if let Some(nonce) = &upstream_nonce {
            params.push(("nonce", nonce.clone()));
        }
        if let Some(verifier) = &pkce_verifier {
            let challenge = crate::b64url(&Sha256::digest(verifier.as_bytes()));
            params.push(("code_challenge", challenge));
            params.push(("code_challenge_method", "S256".to_string()));
        }
    } else {
        let scope = if door.config.scopes.is_empty() {
            "read:user".to_string()
        } else {
            door.config.scopes.join(" ")
        };
        let scope = if door.config.kind == "github"
            && !scope.split_whitespace().any(|s| s == "user:email")
        {
            format!("{scope} user:email")
        } else {
            scope
        };
        params.push(("scope", scope));
    }
    let query = params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let location = format!("{}?{}", door.config.authorize_url, query);
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}

pub async fn door_callback(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    Query(cb): Query<CallbackParams>,
    headers: HeaderMap,
) -> Response {
    let flow = match &st.flow {
        Some(f) => f,
        None => {
            return err_json(
                StatusCode::SERVICE_UNAVAILABLE,
                "server_error",
                "authorization flow is not configured on this provider instance",
            );
        }
    };
    // Consume the pending request: single-use, whether the login
    // then succeeds or fails.
    let handle = cb.state.clone().unwrap_or_default();
    let pending = {
        let mut map = match flow.pending_doors.lock() {
            Ok(m) => m,
            Err(_) => {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "door state store unavailable",
                );
            }
        };
        map.remove(&handle)
    };
    let pending = match pending {
        Some(p) if p.expires_at >= now_unix() && p.door == name => p,
        _ => {
            return denied(
                flow,
                &endpoint(&name),
                "unknown_or_expired_state",
                "",
                "",
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "door state is unknown, expired, or already used",
            );
        }
    };
    let Some(door) = find_door(flow, &name).cloned() else {
        return denied(
            flow,
            &endpoint(&name),
            "unknown_door",
            "",
            "",
            StatusCode::NOT_FOUND,
            "invalid_request",
            "unknown door",
        );
    };
    let client_id = pending.continuation.client_id().to_string();
    if !door.enabled() || cb.error.is_some() {
        return denied(
            flow,
            &endpoint(&name),
            if !door.enabled() {
                "door_not_configured"
            } else {
                "upstream_error"
            },
            &client_id,
            "",
            StatusCode::BAD_REQUEST,
            "access_denied",
            "upstream door unavailable or denied",
        );
    }
    let code = cb.code.clone().unwrap_or_default();
    if code.is_empty() {
        return denied(
            flow,
            &endpoint(&name),
            "missing_code",
            &client_id,
            "",
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "the upstream door returned no code",
        );
    }
    let callback_uri = door.callback_uri(&flow.issuer);
    let token_doc = match exchange_upstream_code(
        &flow.http,
        &door,
        &code,
        &callback_uri,
        pending.pkce_verifier.as_deref(),
    )
    .await
    {
        Ok(d) => d,
        Err(_) => {
            return denied(
                flow,
                &endpoint(&name),
                "upstream_exchange_failed",
                &client_id,
                "",
                StatusCode::BAD_GATEWAY,
                "server_error",
                "the upstream token exchange failed",
            );
        }
    };

    // Resolve the verified upstream identity and, when the upstream
    // explicitly vouches for it, an email usable only for a pending claim.
    let (subject, verified_email) = if door.config.kind == "github" {
        let access_token = token_doc["access_token"].as_str().unwrap_or("");
        if access_token.is_empty() {
            return denied(
                flow,
                &endpoint(&name),
                "upstream_no_access_token",
                &client_id,
                "",
                StatusCode::BAD_GATEWAY,
                "server_error",
                "the upstream token exchange returned no access token",
            );
        }
        match fetch_github_user(&flow.http, &door, access_token).await {
            Ok(user) => (
                subject_from_claims(&door, &user),
                fetch_github_verified_email(&flow.http, &door, access_token).await,
            ),
            Err(_) => {
                return denied(
                    flow,
                    &endpoint(&name),
                    "upstream_user_fetch_failed",
                    &client_id,
                    "",
                    StatusCode::BAD_GATEWAY,
                    "server_error",
                    "the upstream user fetch failed",
                );
            }
        }
    } else {
        let id_token = token_doc["id_token"].as_str().unwrap_or("");
        if id_token.is_empty() {
            return denied(
                flow,
                &endpoint(&name),
                "upstream_no_id_token",
                &client_id,
                "",
                StatusCode::BAD_GATEWAY,
                "server_error",
                "the upstream token exchange returned no ID token",
            );
        }
        let jwks_uri = door.config.jwks_uri.clone().unwrap_or_default();
        let jwks = match fetch_upstream_jwks(&flow.http, &jwks_uri).await {
            Ok(j) => j,
            Err(_) => {
                return denied(
                    flow,
                    &endpoint(&name),
                    "upstream_jwks_failed",
                    &client_id,
                    "",
                    StatusCode::BAD_GATEWAY,
                    "server_error",
                    "the upstream JWKS fetch failed",
                );
            }
        };
        match verify_upstream_id_token(
            id_token,
            &jwks,
            &door,
            pending.upstream_nonce.as_deref(),
            now_unix(),
        ) {
            Ok(claims) => (
                subject_from_claims(&door, &claims),
                verified_oidc_email(&claims),
            ),
            Err(_) => {
                return denied(
                    flow,
                    &endpoint(&name),
                    "upstream_token_invalid",
                    &client_id,
                    "",
                    StatusCode::FORBIDDEN,
                    "access_denied",
                    "the upstream ID token did not verify",
                );
            }
        }
    };
    let subject = match subject {
        Some(s) if !s.is_empty() => s,
        _ => {
            return denied(
                flow,
                &endpoint(&name),
                "upstream_no_subject",
                &client_id,
                "",
                StatusCode::FORBIDDEN,
                "access_denied",
                "the upstream identity has no subject",
            );
        }
    };
    let identity_key = format!("{}:{}", door.identity_provider(), subject);
    // Network operations above do not extend either protocol's original TTL.
    if pending.expires_at < now_unix() {
        return denied(
            flow,
            &endpoint(&name),
            "unknown_or_expired_state",
            &client_id,
            &identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "door state expired",
        );
    }

    // Account linking from an established session (#13415 remainder):
    // the verified identity is bound to the account captured at
    // start. No relying-party code is minted and no fresh account is
    // enrolled — an identity owned by another account, or one still
    // awaiting approval, is refused.
    if let DoorContinuation::Link {
        account_id,
        actor_identity_key,
    } = &pending.continuation
    {
        let live_session = match crate::account::require_session(flow, &headers) {
            Ok(s) => s,
            Err(resp) => return resp,
        };
        let started_account = match flow.identities.resolve_account_id(account_id) {
            Ok(id) => id,
            Err(_) => {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "identity store unavailable",
                );
            }
        };
        if flow
            .identities
            .resolve_account_id(&live_session.account_id)
            .ok()
            .as_deref()
            != Some(started_account.as_str())
        {
            return denied(
                flow,
                "account/link",
                "session_mismatch",
                actor_identity_key,
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "the link flow must finish in the account session that started it",
            );
        }
        if !flow.registry.is_allowlisted(&identity_key) {
            return denied(
                flow,
                "account/link",
                "not_allowlisted",
                actor_identity_key,
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "identity is not on the allowlist",
            );
        }
        let outcome = match flow.identities.link_from_session(
            &name,
            &subject,
            &started_account,
            "established-session",
        ) {
            Ok(o) => o,
            Err(_) => {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "identity link failed",
                );
            }
        };
        use crate::identities::SessionLinkResult;
        let (reason, result) = match outcome {
            SessionLinkResult::Linked => ("link", StatusCode::SEE_OTHER),
            SessionLinkResult::Relinked => ("relink", StatusCode::SEE_OTHER),
            SessionLinkResult::AlreadyLinked => ("already_linked", StatusCode::SEE_OTHER),
            SessionLinkResult::PendingApproval => {
                return denied(
                    flow,
                    "account/link",
                    "identity_pending",
                    actor_identity_key,
                    &identity_key,
                    StatusCode::FORBIDDEN,
                    "access_denied",
                    "identity is registered and awaiting approval",
                );
            }
            SessionLinkResult::OwnedByAnotherAccount => {
                return denied(
                    flow,
                    "account/link",
                    "identity_in_use",
                    actor_identity_key,
                    &identity_key,
                    StatusCode::CONFLICT,
                    "access_denied",
                    "identity is already linked to another account",
                );
            }
        };
        if flow
            .audit
            .record(
                "account/link",
                "allowed",
                reason,
                actor_identity_key,
                &identity_key,
            )
            .is_err()
        {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "audit write failed",
            );
        }
        return (result, [(header::LOCATION, "/account".to_string())]).into_response();
    }

    // Store-first for known identities (#16749): the link state is
    // read once, up front. When the store already has a row for this
    // identity, its status alone decides the outcome in the match
    // below — in particular an operator-approved email-match claim
    // logs in even though approval never touched the config
    // allowlist. The email-match claim path and the allowlist gate
    // below apply only to identities the store has never seen.
    let link_status = flow.identities.status(&name, &subject);

    // A verified email can propose a link to one uniquely matching
    // account, but never grants access. This narrow path is checked
    // only for identities the store has never seen.
    if matches!(link_status, Ok(None)) {
        if let Some(email) = verified_email.as_deref() {
            let matched_account = match flow.identities.account_id_for_email(email) {
                Ok(account) => account,
                Err(_) => {
                    return err_json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "server_error",
                        "identity store unavailable",
                    );
                }
            };
            if let Some(account_id) = matched_account {
                if flow
                    .identities
                    .register_pending(&name, &subject, &account_id, "email-match")
                    .is_err()
                {
                    return err_json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "server_error",
                        "identity registration failed",
                    );
                }
                return denied(
                    flow,
                    &endpoint(&name),
                    "identity_pending",
                    &client_id,
                    &identity_key,
                    StatusCode::FORBIDDEN,
                    "access_denied",
                    "identity is registered and awaiting approval",
                );
            }
        }

        // Deny-by-default gate for never-seen identities, enforced
        // in the provider, before any direct link or code exists.
        // Email-match above creates pending only; a never-seen
        // identity with no email match must be allowlisted to
        // enroll below.
        if !flow.registry.is_allowlisted(&identity_key) {
            return denied(
                flow,
                &endpoint(&name),
                "not_allowlisted",
                &client_id,
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "identity is not on the allowlist",
            );
        }
    }

    // Link state (#13415/#13972): active proceeds on the account
    // its row names; pending is denied without issuing a code;
    // unlinked is denied (an operator's unlink is never silently
    // undone); never-seen (and allowlisted, per the gate above)
    // ENROLLS by this login into a fresh account of its own holding
    // only `read-only` (#15249, design #9086 §4.4) — never into the
    // config account, whose declared identities were seeded at
    // startup — with the event in the identity history and the
    // audit record.
    let account_id = match link_status {
        Ok(Some(ref s)) if s == "active" => match flow.identities.account_id_for(&name, &subject) {
            Ok(Some(id)) => id,
            _ => {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "identity store unavailable",
                );
            }
        },
        Ok(Some(ref s)) if s == "pending" => {
            return denied(
                flow,
                &endpoint(&name),
                "identity_pending",
                &client_id,
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "identity is registered and awaiting approval",
            );
        }
        Ok(Some(_)) => {
            return denied(
                flow,
                &endpoint(&name),
                "identity_unlinked",
                &client_id,
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "identity is not linked to an account",
            );
        }
        Ok(None) => match flow.identities.enroll_with_email(
            &name,
            &subject,
            "door-login",
            verified_email.as_deref(),
        ) {
            Ok((account_id, event)) => {
                if flow
                    .audit
                    .record("link", "allowed", event, &client_id, &identity_key)
                    .is_err()
                {
                    return err_json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "server_error",
                        "audit write failed",
                    );
                }
                account_id
            }
            Err(_) => {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "identity enrollment failed",
                );
            }
        },
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };

    // Door login verified: the factor goes through the two-factor
    // gate (#13974), which mints our code — bound to the relying
    // party's original request and the resolved account — and the
    // account session once the account's policy is satisfied.
    if pending.expires_at < now_unix() {
        return denied(
            flow,
            &endpoint(&name),
            "unknown_or_expired_state",
            &client_id,
            &identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "door state expired",
        );
    }
    match pending.continuation {
        DoorContinuation::Oidc(continuation) => crate::factors::complete_sign_in(
            flow,
            crate::factors::SignIn {
                continuation,
                account_id: &account_id,
                factor: crate::factors::Factor::provider(&name, &subject),
                identity_key: &identity_key,
                audit_endpoint: &endpoint(&name),
                factor_pending: pending.factor_pending.as_deref(),
            },
        ),
        DoorContinuation::Saml(request) => {
            let Some(signer) = &st.saml_metadata else {
                return err_json(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "server_error",
                    "SAML SSO is not configured",
                );
            };
            crate::saml::sso::complete_upstream(
                flow,
                signer,
                request,
                &account_id,
                &identity_key,
                &name,
            )
        }
        DoorContinuation::Link { .. } => {
            unreachable!("account links return before sign-in completion")
        }
    }
}
