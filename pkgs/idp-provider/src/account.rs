//! The minimal account session and the pending-claim approval
//! surface (#13972 slice 3, remainder tracked as #16655).
//!
//! The provider deliberately has no general-purpose login session
//! for relying parties — tokens for apps remain the code + PKCE
//! flow. What the identity-linking policy needs, and what this
//! module adds, is one narrow session: a short-lived,
//! provider-issued, account-bound credential, established by
//! completing a door login with an `active` identity, used only
//! for account-management acts:
//!
//! - `GET /account/session` — who this session is (or 401).
//! - `GET /account/claims` — the pending claims against the
//!   session's account.
//! - `POST /account/claims/approve` / `POST /account/claims/reject`
//!   — dispose of one claim. Approval promotes the identity to
//!   `active`; rejection records the denial. Both write the
//!   identity history (actor `established-session`, via the store)
//!   and the audit record, like every other link event.
//! - `GET /account/add/{door}` — "add a provider" from inside the
//!   session: starts that door's flow bound to the session's
//!   account, so the returning identity registers as a pending
//!   claim with `claimed_via = session-add` (handled in doors.rs).
//!
//! The session credential travels as a cookie
//! (`idp_account_session`, set on the door-login redirect) or as a
//! Bearer <redacted> token, so tests and non-browser clients can use it
//! without a cookie jar. A session names exactly one account: a
//! claim belonging to any other account is indistinguishable from
//! a claim that does not exist.
//!
//! Rate limits (the claim-spam control the design names): pending
//! registrations are limited per target account and per provider
//! subject, and approval acts are limited per account. The
//! limiter is in-memory, like the code and pending-door stores;
//! the durable record of what was registered is the identity
//! history itself.

use crate::flow::{FlowState, denied, err_json};
use crate::registry::{now_unix, random_b64url};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;

/// Session lifetime: long enough to review a claim, short enough
/// that a leaked credential is a small window. The session is
/// re-established by any fresh door login.
pub const SESSION_TTL_SECS: i64 = 600;
pub const SESSION_COOKIE: &str = "idp_account_session";

/// Pending-registration limits (per window): the design's
/// claim-spam control. An account is a person's front door — five
/// fresh claims an hour is generous for real use and small for
/// spam; three attempts per provider subject is tighter still.
pub const REGISTER_PER_ACCOUNT_MAX: usize = 5;
pub const REGISTER_PER_SUBJECT_MAX: usize = 3;
pub const REGISTER_WINDOW_SECS: i64 = 3600;

/// Approval-act limit per account: disposing of claims is a
/// deliberate act; twenty an hour is far above real use.
pub const APPROVAL_PER_ACCOUNT_MAX: usize = 20;
pub const APPROVAL_WINDOW_SECS: i64 = 3600;

/// One established account session: the account it acts for and
/// the identity whose active door login established it.
#[derive(Clone)]
pub struct AccountSession {
    pub account_id: String,
    pub identity_key: String,
    pub expires_at: i64,
}

/// Sliding-window attempt counter, keyed by an opaque string.
/// In-memory by design (see the module note): a restart resets
/// the windows, never the registrations themselves.
#[derive(Default)]
pub struct RateLimiter {
    hits: Mutex<HashMap<String, Vec<i64>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an attempt against `key` and report whether it is
    /// within `max` attempts per `window_secs`. Attempts over the
    /// limit are not recorded, so a locked-out caller does not
    /// extend its own lockout by retrying.
    pub fn allow(&self, key: &str, max: usize, window_secs: i64) -> bool {
        let now = now_unix();
        let mut hits = match self.hits.lock() {
            Ok(h) => h,
            Err(_) => return false,
        };
        let entry = hits.entry(key.to_string()).or_default();
        entry.retain(|ts| now - *ts < window_secs);
        if entry.len() >= max {
            return false;
        }
        entry.push(now);
        true
    }
}

/// Mint a session for an account, established by `identity_key`'s
/// active login. Returns the credential value.
pub fn establish_session(flow: &FlowState, account_id: &str, identity_key: &str) -> Option<String> {
    let token = random_b64url(32);
    let mut map = flow.sessions.lock().ok()?;
    let now = now_unix();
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

/// The `Set-Cookie` value carrying a fresh session credential.
pub fn session_cookie(token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; HttpOnly; Path=/account; SameSite=Lax; Max-Age={SESSION_TTL_SECS}"
    )
}

/// Resolve the session a request carries (Bearer token or the
/// session cookie). An unknown or expired credential is no
/// session at all.
pub fn request_session(flow: &FlowState, headers: &HeaderMap) -> Option<AccountSession> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let cookie = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';').find_map(|part| {
                part.trim()
                    .strip_prefix(&format!("{SESSION_COOKIE}="))
                    .map(|s| s.to_string())
            })
        });
    let token = bearer.map(|s| s.to_string()).or(cookie)?;
    let mut map = flow.sessions.lock().ok()?;
    let session = map.get(&token)?.clone();
    if session.expires_at < now_unix() {
        map.remove(&token);
        return None;
    }
    Some(session)
}

fn no_session(flow: &FlowState) -> Response {
    denied(
        flow,
        "account",
        "no_session",
        "",
        "",
        StatusCode::UNAUTHORIZED,
        "invalid_session",
        "an established account session is required",
    )
}

fn flow_or_503(st: &crate::AppState) -> Result<&FlowState, Response> {
    st.flow.as_deref().ok_or_else(|| {
        err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "authorization flow is not configured on this provider instance",
        )
    })
}

pub async fn session_info(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    match request_session(flow, &headers) {
        Some(s) => Json(serde_json::json!({
            "account_id": s.account_id,
            "identity": s.identity_key,
            "expires_at": s.expires_at,
        }))
        .into_response(),
        None => no_session(flow),
    }
}

pub async fn list_claims(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match request_session(flow, &headers) {
        Some(s) => s,
        None => return no_session(flow),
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
        .filter(|r| r.account_id == session.account_id && r.status == "pending")
        .map(|r| {
            serde_json::json!({
                "provider": r.provider,
                "subject": r.subject,
                "claimed_via": r.claimed_via,
                "claimed_at": r.claimed_at,
            })
        })
        .collect();
    Json(serde_json::json!({ "claims": claims })).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct ClaimParams {
    pub provider: Option<String>,
    pub subject: Option<String>,
}

async fn dispose_claim(
    st: &crate::AppState,
    headers: &HeaderMap,
    p: &ClaimParams,
    approve: bool,
) -> Response {
    let flow = match flow_or_503(st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match request_session(flow, headers) {
        Some(s) => s,
        None => return no_session(flow),
    };
    if !flow.rate_limiter.allow(
        &format!("approval:{}", session.account_id),
        APPROVAL_PER_ACCOUNT_MAX,
        APPROVAL_WINDOW_SECS,
    ) {
        return denied(
            flow,
            "account",
            "approval_rate_limited",
            "",
            &session.identity_key,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many approval acts for this account; try again later",
        );
    }
    let provider = p.provider.clone().unwrap_or_default();
    let subject = p.subject.clone().unwrap_or_default();
    let identity_key = format!("{provider}:{subject}");
    // The claim must be a pending row against the SESSION's
    // account. Another account's claim is not found, full stop:
    // the surface never reveals that it exists.
    let is_own_pending = match flow.identities.list() {
        Ok(rows) => rows.iter().any(|r| {
            r.provider == provider
                && r.subject == subject
                && r.account_id == session.account_id
                && r.status == "pending"
        }),
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    if !is_own_pending {
        return denied(
            flow,
            "account",
            "claim_not_found",
            "",
            &identity_key,
            StatusCode::NOT_FOUND,
            "not_found",
            "no pending claim by that provider and subject for this account",
        );
    }
    let (transition, reason, status) = if approve {
        (
            flow.identities
                .approve_pending(&provider, &subject, "established-session"),
            "claim_approved",
            "active",
        )
    } else {
        (
            flow.identities
                .reject_pending(&provider, &subject, "established-session"),
            "claim_rejected",
            "unlinked",
        )
    };
    match transition {
        Ok(true) => {}
        Ok(false) => {
            return err_json(
                StatusCode::CONFLICT,
                "invalid_state",
                "the claim is no longer pending",
            );
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity transition failed",
            );
        }
    }
    // The disposition joins the audit record as well as the
    // identity history (the store wrote the event). A failed
    // audit write fails the act closed, as everywhere else.
    if flow
        .audit
        .record("account", "allowed", reason, "", &identity_key)
        .is_err()
    {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "audit write failed",
        );
    }
    Json(serde_json::json!({
        "provider": provider,
        "subject": subject,
        "account_id": session.account_id,
        "status": status,
    }))
    .into_response()
}

pub async fn approve_claim(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Json(p): Json<ClaimParams>,
) -> Response {
    dispose_claim(&st, &headers, &p, true).await
}

pub async fn reject_claim(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Json(p): Json<ClaimParams>,
) -> Response {
    dispose_claim(&st, &headers, &p, false).await
}

/// "Add a provider" from inside an established session: hand off
/// to the door flow with the session's account bound to the
/// parked request (doors.rs registers the returning identity as
/// a `session-add` pending claim against it).
pub async fn add_provider_start(
    State(st): State<crate::AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match request_session(flow, &headers) {
        Some(s) => s,
        None => return no_session(flow),
    };
    crate::doors::door_start_session_add(flow, &name, &session, &q)
}
