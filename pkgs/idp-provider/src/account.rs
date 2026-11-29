//! The minimal account session and the pending-claim approval
//! surface (#13972 slice 3 remainder, #16655).
//!
//! The provider has deliberately avoided a general-purpose login
//! session. This module is the narrow exception the linking policy
//! requires: a session established by completing a door login with
//! an `active` identity — and only that — can do account-management
//! acts: list the pending claims against its account, approve or
//! reject each, and start a door flow whose returning identity
//! registers as a pending claim against the same account
//! (`claimed_via=session-add`). Nothing else consumes the session;
//! tokens for relying parties remain the code + PKCE flow.
//!
//! Sessions are short-lived, provider-issued, account-bound
//! credentials held server-side; the client carries only the opaque
//! token (cookie `idp_account_session`, or an `Authorization:
//! Bearer` header for non-browser clients). Establishment is proven
//! by the login itself, whose code issuance is already audited, so
//! the session adds no audit row of its own; every act taken under
//! it (approve / reject / session-add registration) is written to
//! the identity history AND the audit record, like every other link
//! event.
//!
//! Rate limits (the claim-spam control #13972 §4 names): pending
//! registrations are capped per target account and per provider
//! subject, and the account surface itself is capped per account.
//! Limits are in-memory windows — a provider restart resets them,
//! which is acceptable for a nuisance control; the audit record
//! keeps the durable evidence.

use crate::doors::PendingDoor;
use crate::flow::{FlowState, denied, err_json};
use crate::registry::{now_unix, random_b64url};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::collections::HashMap;
use std::sync::Mutex;

/// Session lifetime: long enough to review claims after a login,
/// short enough that a leaked token ages out quickly.
pub const SESSION_TTL_SECS: i64 = 3600;
pub const SESSION_COOKIE: &str = "idp_account_session";

/// Pending-claim registration caps (#13972 §4: per account and per
/// provider subject), over a one-hour window.
pub const CLAIM_ACCOUNT_LIMIT: usize = 5;
pub const CLAIM_SUBJECT_LIMIT: usize = 3;
pub const CLAIM_WINDOW_SECS: i64 = 3600;

/// Account-surface request cap per account, over a one-minute
/// window: generous for a human reviewing claims, useless for a
/// script hammering the endpoints.
pub const ACCOUNT_API_LIMIT: usize = 30;
pub const ACCOUNT_API_WINDOW_SECS: i64 = 60;

/// One established account session: the account it acts for and the
/// identity whose completed login established it.
#[derive(Clone, Debug)]
pub struct AccountSession {
    pub account_id: String,
    pub identity_key: String,
    pub expires_at: i64,
}

/// Sliding-window attempt counter keyed by an opaque string
/// (account id, provider subject, endpoint class). `check_and_record`
/// counts the attempt and reports whether it is within the limit.
#[derive(Default)]
pub struct RateLimiter {
    attempts: Mutex<HashMap<String, Vec<i64>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one attempt under `key` at `now`; true when the
    /// attempt is within `limit` for the trailing `window_secs`.
    pub fn check_and_record(&self, key: &str, limit: usize, window_secs: i64, now: i64) -> bool {
        let Ok(mut map) = self.attempts.lock() else {
            // A poisoned limiter fails closed for the gated act.
            return false;
        };
        let entry = map.entry(key.to_string()).or_default();
        entry.retain(|ts| now - *ts < window_secs);
        if entry.len() >= limit {
            return false;
        }
        entry.push(now);
        true
    }
}

/// Establish a session for `account_id`, proven by the completed
/// door login of `identity_key`. Returns the opaque client token.
pub fn establish_session(flow: &FlowState, account_id: &str, identity_key: &str) -> Option<String> {
    let token = random_b64url(32);
    let now = now_unix();
    let mut map = flow.sessions.lock().ok()?;
    map.retain(|_, s| s.expires_at >= now);
    map.insert(
        token.clone(),
        AccountSession {
            account_id: account_id.to_string(),
            identity_key: identity_key.to_string(),
            expires_at: now + SESSION_TTL_SECS,
        },
    );
    Some(token)
}

/// The `Set-Cookie` value carrying a session token.
pub fn session_cookie(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}; HttpOnly; Path=/; SameSite=Lax; Max-Age={SESSION_TTL_SECS}")
}

/// Resolve the session a request carries (cookie or bearer header).
/// Expired and unknown tokens resolve to nothing.
pub fn session_from_headers(flow: &FlowState, headers: &HeaderMap) -> Option<AccountSession> {
    let token = bearer_or_cookie_token(headers)?;
    let now = now_unix();
    let map = flow.sessions.lock().ok()?;
    match map.get(&token) {
        Some(s) if s.expires_at >= now => Some(s.clone()),
        _ => None,
    }
}

fn bearer_or_cookie_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(token) = auth.strip_prefix("Bearer ") {
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in cookie.split(';') {
        if let Some((name, value)) = pair.trim().split_once('=') {
            if name == SESSION_COOKIE && !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn flow_or_503(st: &crate::AppState) -> Result<&std::sync::Arc<FlowState>, Response> {
    st.flow.as_ref().ok_or_else(|| {
        err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "authorization flow is not configured on this provider instance",
        )
    })
}

/// Session + rate-limit gate shared by every account-surface
/// handler: no session is a 401 (audited as a denial), an account
/// over its surface cap is a 429.
fn require_session(
    flow: &FlowState,
    headers: &HeaderMap,
) -> Result<AccountSession, Response> {
    let session = match session_from_headers(flow, headers) {
        Some(s) => s,
        None => {
            return Err(denied(
                flow,
                "account",
                "no_session",
                "",
                "",
                StatusCode::UNAUTHORIZED,
                "login_required",
                "an established account session is required",
            ));
        }
    };
    let within = flow.rate_limiter.check_and_record(
        &format!("account-api:{}", session.account_id),
        ACCOUNT_API_LIMIT,
        ACCOUNT_API_WINDOW_SECS,
        now_unix(),
    );
    if !within {
        return Err(denied(
            flow,
            "account",
            "rate_limited",
            "",
            &session.identity_key,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "account surface rate limit exceeded",
        ));
    }
    Ok(session)
}

/// Whether one more pending registration against `account_id` for
/// `(provider, subject)` is within the claim caps. Records the
/// attempt only when it is allowed, so denied spam does not extend
/// its own window.
pub fn claim_registration_allowed(flow: &FlowState, account_id: &str, provider: &str, subject: &str) -> bool {
    let now = now_unix();
    flow.rate_limiter.check_and_record(
        &format!("claim-account:{account_id}"),
        CLAIM_ACCOUNT_LIMIT,
        CLAIM_WINDOW_SECS,
        now,
    ) && flow.rate_limiter.check_and_record(
        &format!("claim-subject:{provider}:{subject}"),
        CLAIM_SUBJECT_LIMIT,
        CLAIM_WINDOW_SECS,
        now,
    )
}

/// `GET /account/claims` — the pending claims against the session's
/// account, oldest first (the store's list order).
pub async fn list_claims(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match require_session(flow, &headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let account_id = match flow.identities.resolve_account_id(&session.account_id) {
        Ok(id) => id,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    let rows = match flow.identities.list() {
        Ok(rows) => rows,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    let claims: Vec<serde_json::Value> = rows
        .iter()
        .filter(|r| r.status == "pending" && r.account_id == account_id)
        .map(|r| {
            serde_json::json!({
                "provider": r.provider,
                "subject": r.subject,
                "claimed_via": r.claimed_via,
                "claimed_at": r.claimed_at,
            })
        })
        .collect();
    Json(serde_json::json!({"account_id": account_id, "claims": claims})).into_response()
}

/// Shared approve/reject act. The claim must be pending against the
/// SESSION's account — a claim naming another account is answered
/// exactly like a claim that does not exist, and never touched.
/// The audit row is written before the store transition, so a
/// failed audit write fails the act closed with the claim intact.
fn act_on_claim(
    st: &crate::AppState,
    headers: &HeaderMap,
    provider: &str,
    subject: &str,
    action: &str, // "approve" | "reject"
) -> Response {
    let flow = match flow_or_503(st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match require_session(flow, headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let identity_key = format!("{provider}:{subject}");
    let account_id = match flow.identities.resolve_account_id(&session.account_id) {
        Ok(id) => id,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    let owns_claim = match (
        flow.identities.status(provider, subject),
        flow.identities.account_id_for(provider, subject),
    ) {
        (Ok(Some(s)), Ok(Some(a))) => s == "pending" && a == account_id,
        _ => false,
    };
    if !owns_claim {
        return denied(
            flow,
            "account/claims",
            "claim_not_found",
            "",
            &identity_key,
            StatusCode::NOT_FOUND,
            "invalid_request",
            "no pending claim by that identity for this account",
        );
    }
    if flow
        .audit
        .record("account/claims", "allowed", action, "", &identity_key)
        .is_err()
    {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "audit write failed",
        );
    }
    let transitioned = if action == "approve" {
        flow.identities
            .approve_pending(provider, subject, "established-session")
    } else {
        flow.identities
            .reject_pending(provider, subject, "established-session")
    };
    match transitioned {
        Ok(true) => Json(serde_json::json!({
            "status": if action == "approve" { "approved" } else { "rejected" },
            "provider": provider,
            "subject": subject,
            "account_id": account_id,
        }))
        .into_response(),
        Ok(false) => err_json(
            StatusCode::NOT_FOUND,
            "invalid_request",
            "no pending claim by that identity for this account",
        ),
        Err(_) => err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "identity store unavailable",
        ),
    }
}

/// `POST /account/claims/{provider}/{subject}/approve`
pub async fn approve_claim(
    State(st): State<crate::AppState>,
    Path((provider, subject)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    act_on_claim(&st, &headers, &provider, &subject, "approve")
}

/// `POST /account/claims/{provider}/{subject}/reject`
pub async fn reject_claim(
    State(st): State<crate::AppState>,
    Path((provider, subject)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    act_on_claim(&st, &headers, &provider, &subject, "reject")
}

/// `GET /account/add/{name}/start` — "add provider" from inside an
/// established session: park a door request bound to the session's
/// account and redirect to the upstream. The callback resolves the
/// returning identity as a pending claim against that account
/// (`claimed_via=session-add`); no relying-party request is
/// involved, so the parked request carries no RP fields.
pub async fn add_door_start(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match require_session(flow, &headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let door = match flow.doors.iter().find(|d| d.name() == name) {
        Some(d) => d,
        None => {
            return denied(
                flow,
                "account/add",
                "unknown_door",
                "",
                &session.identity_key,
                StatusCode::NOT_FOUND,
                "invalid_request",
                "unknown door",
            );
        }
    };
    if !door.enabled() {
        return denied(
            flow,
            "account/add",
            "door_not_configured",
            "",
            &session.identity_key,
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "this door is not configured on this provider instance",
        );
    }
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
        client_id: String::new(),
        redirect_uri: String::new(),
        code_challenge: String::new(),
        nonce: None,
        scope: String::new(),
        rp_state: None,
        door: name.clone(),
        upstream_nonce: upstream_nonce.clone(),
        pkce_verifier: pkce_verifier.clone(),
        expires_at: now_unix() + crate::doors::PENDING_TTL_SECS,
        session_account: Some(session.account_id.clone()),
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
        "account/add",
        "challenge",
        "upstream_redirect",
        "",
        &session.identity_key,
    );
    let location = crate::doors::upstream_location(
        door,
        &flow.issuer,
        &handle,
        upstream_nonce.as_deref(),
        pkce_verifier.as_deref(),
    );
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}
