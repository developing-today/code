//! The pending-claim approval surface (#13972 §4, #16655):
//! `GET /account/pending`, `POST /account/pending/approve`,
//! `POST /account/pending/reject`.
//!
//! Every act here requires an account session (see `session.rs`):
//! a short-lived, account-bound credential established by
//! completing a door login with an `active` identity. From that
//! session the account holder lists the pending claims registered
//! against their account and disposes of each — approval promotes
//! the claimed identity to `active` (both providers then sign in
//! fully), rejection retires the claim to `unlinked` with no
//! tokens ever issued. Both outcomes are written to the identity
//! history by the store (actor `established-session`) AND to the
//! audit record here, like every other link event.
//!
//! Discipline, mirroring the doors: no session is a denial and is
//! audited; a claim that is not pending against the session's own
//! account is indistinguishable from a claim that does not exist
//! (404 either way, so one account's claims never leak to another
//! account's session); every attempt on the surface is rate-limited
//! per account before any store work happens.

use crate::flow::{FlowState, denied, err_json};
use crate::session::{Session, session_token_from_cookie};
use axum::{
    Json,
    extract::{Form, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

/// Attempts on the account surface allowed per account per window.
pub const ACCOUNT_ACT_LIMIT: u32 = 30;
pub const ACCOUNT_ACT_WINDOW_SECS: i64 = 60;

fn flow_or_503(st: &crate::AppState) -> Result<&FlowState, Response> {
    st.flow.as_deref().ok_or_else(|| {
        err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "authorization flow is not configured on this provider instance",
        )
    })
}

/// Resolve the caller's account session from the cookie header.
/// A missing, unknown, or expired session is a denial, audited
/// like every other denied attempt on the provider.
fn require_session(flow: &FlowState, headers: &HeaderMap) -> Result<Session, Response> {
    let token = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(session_token_from_cookie);
    match token.and_then(|t| flow.sessions.get(&t)) {
        Some(session) => Ok(session),
        None => Err(denied(
            flow,
            "account",
            "no_session",
            "",
            "",
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "an established account session is required",
        )),
    }
}

/// The surface-wide rate limit: checked after the session (the
/// budget is per account) and before any store work, so denied and
/// malformed attempts consume budget exactly like successful ones.
fn rate_limit(flow: &FlowState, session: &Session) -> Result<(), Response> {
    if flow.rate_limiter.allow(
        "account",
        &session.account_id,
        ACCOUNT_ACT_LIMIT,
        ACCOUNT_ACT_WINDOW_SECS,
    ) {
        Ok(())
    } else {
        Err(denied(
            flow,
            "account",
            "rate_limited",
            "",
            &session.identity_key,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many account-surface attempts; try again shortly",
        ))
    }
}

pub async fn pending_list(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match require_session(flow, &headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = rate_limit(flow, &session) {
        return resp;
    }
    let pending = match flow.identities.pending_for_account(&session.account_id) {
        Ok(rows) => rows,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    if flow
        .audit
        .record(
            "account",
            "allowed",
            "pending_listed",
            "",
            &session.identity_key,
        )
        .is_err()
    {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "audit write failed",
        );
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "pending": pending.iter().map(|r| serde_json::json!({
            "provider": r.provider,
            "subject": r.subject,
            "claimed_via": r.claimed_via,
            "claimed_at": r.claimed_at,
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct ClaimParams {
    pub provider: Option<String>,
    pub subject: Option<String>,
}

pub async fn pending_approve(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<ClaimParams>,
) -> Response {
    decide(&st, &headers, &p, true)
}

pub async fn pending_reject(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<ClaimParams>,
) -> Response {
    decide(&st, &headers, &p, false)
}

fn decide(st: &crate::AppState, headers: &HeaderMap, p: &ClaimParams, approve: bool) -> Response {
    let endpoint = if approve {
        "account/approve"
    } else {
        "account/reject"
    };
    let flow = match flow_or_503(st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let session = match require_session(flow, headers) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = rate_limit(flow, &session) {
        return resp;
    }
    let provider = p.provider.clone().unwrap_or_default();
    let subject = p.subject.clone().unwrap_or_default();
    if provider.is_empty() || subject.is_empty() {
        return denied(
            flow,
            endpoint,
            "missing_claim_fields",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "provider and subject are required",
        );
    }
    let identity_key = format!("{provider}:{subject}");
    // The claim must be pending against the session's OWN account.
    // Anything else — unknown, already disposed, or another
    // account's claim — is the same 404, so claims never leak
    // across accounts.
    let claim_is_ours = matches!(
        flow.identities.status(&provider, &subject),
        Ok(Some(ref s)) if s == "pending"
    ) && matches!(
        flow.identities.account_id_for(&provider, &subject),
        Ok(Some(ref a)) if a == &session.account_id
    );
    if !claim_is_ours {
        return denied(
            flow,
            endpoint,
            "claim_not_found",
            "",
            &identity_key,
            StatusCode::NOT_FOUND,
            "not_found",
            "no pending claim by that provider and subject for this account",
        );
    }
    let transitioned = if approve {
        flow.identities
            .approve_pending(&provider, &subject, "established-session")
    } else {
        flow.identities
            .reject_pending(&provider, &subject, "established-session")
    };
    match transitioned {
        Ok(true) => {}
        // Lost a race with another disposition between the check
        // and the transition: the claim is no longer pending.
        Ok(false) => {
            return denied(
                flow,
                endpoint,
                "claim_not_found",
                "",
                &identity_key,
                StatusCode::NOT_FOUND,
                "not_found",
                "no pending claim by that provider and subject for this account",
            );
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    }
    if flow
        .audit
        .record(
            endpoint,
            "allowed",
            if approve {
                "claim_approved"
            } else {
                "claim_rejected"
            },
            "",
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
    Json(serde_json::json!({
        "provider": provider,
        "subject": subject,
        "account_id": session.account_id,
        "status": if approve { "active" } else { "unlinked" },
    }))
    .into_response()
}
