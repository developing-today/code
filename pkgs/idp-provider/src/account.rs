//! The account session surface: linked-door status and retained
//! identity history (`GET /account/links`, #13415), pending-claim
//! approval (`GET /account/pending`, `POST /account/pending/approve`,
//! `POST /account/pending/reject`, #13972 §4/#16655), and, below, the
//! passkey binding + attachment surface (#17188, slice 2 of #13973)
//! under `/account/passkeys`, on the same session discipline.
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

use crate::flow::{FlowState, denied, err_json, with_session_cookie};
use crate::passkeys::{BINDING_PATH, BINDING_STANDALONE, PasskeyRow};
use crate::registry::random_b64url;
use crate::session::{
    SESSION_ESTABLISH_LIMIT, SESSION_ESTABLISH_WINDOW_SECS, Session, session_token_from_cookie,
};
use axum::{
    Json,
    extract::{Form, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde::Deserialize;

/// Attempts on the account surface allowed per account per window.
pub const ACCOUNT_ACT_LIMIT: u32 = 30;
pub const ACCOUNT_ACT_WINDOW_SECS: i64 = 60;

pub(crate) fn flow_or_503(st: &crate::AppState) -> Result<&FlowState, Response> {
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
pub(crate) fn require_session(flow: &FlowState, headers: &HeaderMap) -> Result<Session, Response> {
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
pub(crate) fn rate_limit(flow: &FlowState, session: &Session) -> Result<(), Response> {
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

/// `GET /account/links` (#13415): the session's account lists every
/// identity row it has ever had — active doors, pending claims, and
/// the retained unlinked history — with each row's status and link
/// timestamps. Same discipline as `/account/pending`: a missing
/// session is a 401 denial (audited), and the read is rate-limited
/// per account before any store work.
pub async fn links_list(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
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
    let links = match flow.identities.links_for_account(&session.account_id) {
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
            "links_listed",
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
    no_store(
        Json(serde_json::json!({
            "account_id": session.account_id,
            "links": links.iter().map(|r| serde_json::json!({
                "provider": r.provider,
                "subject": r.subject,
                "status": r.status,
                "linked_at": r.linked_at,
                "unlinked_at": r.unlinked_at,
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
    )
}

#[derive(Debug, Default, Deserialize)]
pub struct DoorUnlinkParams {
    pub subject: Option<String>,
}

/// `POST /account/doors/{provider}/unlink`: unlink a door from the
/// authenticated account while retaining its identity history. The
/// identity store makes the ownership and last-door check atomically.
pub async fn door_unlink(
    State(st): State<crate::AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Form(p): Form<DoorUnlinkParams>,
) -> Response {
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
    let subject = p.subject.unwrap_or_default();
    if provider.is_empty() || subject.is_empty() {
        return denied(
            flow,
            "account/unlink",
            "missing_identity_fields",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "provider and subject are required",
        );
    }
    let identity_key = format!("{provider}:{subject}");
    match flow.identities.unlink_for_account(
        &provider,
        &subject,
        &session.account_id,
        "established-session",
    ) {
        Ok(true) => {}
        Ok(false) => {
            let is_own_active = matches!(
                flow.identities.status(&provider, &subject),
                Ok(Some(ref status)) if status == "active"
            ) && matches!(
                flow.identities.account_id_for(&provider, &subject),
                Ok(Some(ref account)) if account == &session.account_id
            );
            if is_own_active {
                return denied(
                    flow,
                    "account/unlink",
                    "last_active_identity",
                    "",
                    &identity_key,
                    StatusCode::CONFLICT,
                    "last_sign_in_door",
                    "keep at least one active sign-in door on the account",
                );
            }
            return denied(
                flow,
                "account/unlink",
                "identity_not_found",
                "",
                &identity_key,
                StatusCode::NOT_FOUND,
                "not_found",
                "no active identity by that provider and subject for this account",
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
            "account/unlink",
            "allowed",
            "identity_unlinked",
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
        "status": "unlinked",
    }))
    .into_response()
}

fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("static cache header"),
    );
    response
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `GET /account`: small browser page for the authenticated account's
/// linked-door history and configured door-link actions. The browser reads
/// the same account-scoped JSON surface as API clients; dynamic values are
/// inserted with `textContent` so provider subjects can never become markup.
pub async fn account_page(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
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
    if flow
        .audit
        .record(
            "account",
            "allowed",
            "links_page_served",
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

    let link_forms = flow
        .doors
        .iter()
        .filter(|door| door.enabled())
        .map(|door| {
            let name = html_escape(&crate::registry::url_encode(door.name()));
            let label = html_escape(&door.config.display_name);
            format!(
                "<form method=\"post\" action=\"/account/doors/{name}/start\"><button type=\"submit\">Link {label}</button></form>"
            )
        })
        .collect::<Vec<_>>();
    let link_controls = if link_forms.is_empty() {
        "<p>No federated doors are configured.</p>".to_string()
    } else {
        link_forms.join("\n")
    };

    let page = r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Account sign-in doors — devtoday SSO</title>
</head>
<body>
  <main>
    <h1>Sign-in doors</h1>
    <p>Current links and retained sign-in history for this account.</p>
    <section aria-labelledby="link-door-heading">
      <h2 id="link-door-heading">Add a sign-in door</h2>
      <p>Verify with a configured provider to link it to this account.</p>
      <div id="account-door-link-actions"><!-- account-door-link-forms --></div>
    </section>
    <p id="account-status" role="status">Loading sign-in history…</p>
    <table>
      <thead><tr><th scope="col">Provider</th><th scope="col">Identity</th><th scope="col">Status</th><th scope="col">Linked at</th><th scope="col">Unlinked at</th><th scope="col">Actions</th></tr></thead>
      <tbody id="account-links"></tbody>
    </table>
  </main>
  <script>
    const status = document.querySelector('#account-status');
    const table = document.querySelector('#account-links');
    fetch('/account/links', { credentials: 'same-origin', cache: 'no-store' })
      .then((response) => {
        if (!response.ok) throw new Error('Sign-in history could not be loaded.');
        return response.json();
      })
      .then((result) => {
        for (const link of result.links) {
          const row = document.createElement('tr');
          for (const value of [link.provider, link.subject, link.status, link.linked_at, link.unlinked_at]) {
            const cell = document.createElement('td');
            cell.textContent = value == null ? '—' : String(value);
            row.append(cell);
          }
          const actions = document.createElement('td');
          if (link.status === 'active') {
            const form = document.createElement('form');
            form.method = 'post';
            form.action = '/account/doors/' + encodeURIComponent(String(link.provider)) + '/unlink';
            form.addEventListener('submit', (event) => {
              if (!window.confirm('Unlink this sign-in door?')) event.preventDefault();
            });
            const subject = document.createElement('input');
            subject.type = 'hidden';
            subject.name = 'subject';
            subject.value = String(link.subject);
            const button = document.createElement('button');
            button.type = 'submit';
            button.textContent = 'Unlink';
            form.append(subject, button);
            actions.append(form);
          }
          row.append(actions);
          table.append(row);
        }
        status.textContent = result.links.length ? 'Sign-in history loaded.' : 'No sign-in history yet.';
      })
      .catch(() => { status.textContent = 'Sign-in history could not be loaded.'; });
  </script>
</body>
</html>"##;
    let page = page.replace("<!-- account-door-link-forms -->", &link_controls);
    no_store(Html(page).into_response())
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

// ----------------------------------------------------------------
// Passkey binding + attachment surface (#17188, slice 2 of
// #13973): `GET /account/passkeys`,
// `POST /account/passkeys/register/begin`,
// `POST /account/passkeys/register/finish`,
// `POST /account/passkeys/attach`, `.../detach`, `.../rename`,
// `.../rebind`, `.../revoke`.
//
// Same discipline as the pending-claim surface above: an account
// session is required, attempts are rate-limited per account,
// and a credential that belongs to another account is
// indistinguishable from one that does not exist (404 either
// way). Registration defaults the new passkey's binding to the
// session's establishing sign-in path — the policy of #13973 §4 —
// unless the holder explicitly chooses the standalone binding.
// Every act is written to the passkey store's append-only
// history by the store itself (actor `established-session`,
// mirroring the claim surface) and to the provider audit record
// here.
// ----------------------------------------------------------------

/// The actor stamped into the passkey history for acts taken
/// through an established account session (the same actor the
/// pending-claim surface stamps into the identity history).
const PASSKEY_ACTOR: &str = "established-session";

fn passkey_json(row: &PasskeyRow) -> serde_json::Value {
    serde_json::json!({
        "credential_id": row.credential_id,
        "name": row.name,
        "binding": row.binding,
        "bound_provider": row.bound_provider,
        "bound_subject": row.bound_subject,
        "status": row.status,
        "sign_count": row.sign_count,
        "created_at": row.created_at,
        "last_used_at": row.last_used_at,
        "providers": row.providers,
    })
}

fn audit_passkey(flow: &FlowState, session: &Session, event: &str) -> Result<(), Response> {
    flow.audit
        .record(
            "account/passkeys",
            "allowed",
            event,
            "",
            &session.identity_key,
        )
        .map_err(|_| {
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "audit write failed",
            )
        })
}

/// Resolve a credential the session's account owns. Unknown and
/// foreign credentials are the same 404 (see the module note).
fn own_passkey(
    flow: &FlowState,
    session: &Session,
    endpoint: &str,
    credential_id: &str,
) -> Result<PasskeyRow, Response> {
    let found = flow
        .passkeys
        .store()
        .credential(credential_id)
        .map_err(|_| {
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "passkey store unavailable",
            )
        })?;
    match found {
        Some((row, _)) if row.account_id == session.account_id => Ok(row),
        _ => Err(denied(
            flow,
            endpoint,
            "passkey_not_found",
            "",
            &session.identity_key,
            StatusCode::NOT_FOUND,
            "not_found",
            "no passkey by that credential id for this account",
        )),
    }
}

pub async fn passkeys_list(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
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
    let rows = match flow.passkeys.store().list_for_account(&session.account_id) {
        Ok(rows) => rows,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "passkey store unavailable",
            );
        }
    };
    if let Err(resp) = audit_passkey(flow, &session, "passkeys_listed") {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "passkeys": rows.iter().map(passkey_json).collect::<Vec<_>>(),
    }))
    .into_response()
}

pub async fn passkeys_register_begin(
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
    if let Err(resp) = rate_limit(flow, &session) {
        return resp;
    }
    let display_name = flow
        .account_by_id(&session.account_id)
        .map(|a| a.display_name)
        .unwrap_or_else(|| session.account_id.clone());
    let (ccr, state) = match flow.passkeys.begin_registration(
        &session.account_id,
        &session.account_id,
        &display_name,
    ) {
        Ok(pair) => pair,
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "passkey registration could not be started",
            );
        }
    };
    let handle = random_b64url(32);
    match flow.pending_passkey_registrations.lock() {
        Ok(mut map) => {
            map.insert(handle.clone(), state);
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "passkey registration state unavailable",
            );
        }
    }
    if let Err(resp) = audit_passkey(flow, &session, "passkey_registration_begun") {
        return resp;
    }
    Json(serde_json::json!({
        "handle": handle,
        "creation_challenge": ccr,
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct RegisterFinishParams {
    pub handle: Option<String>,
    pub name: Option<String>,
    /// The explicit distinct choice of #13973 §4: `true`/`on`
    /// binds the passkey to the account only. Absent/false keeps
    /// the default — bound to the session's sign-in path.
    pub standalone: Option<String>,
    /// The authenticator's `RegisterPublicKeyCredential`, as a
    /// JSON string (the ceremony response is a JSON document,
    /// carried in one form field).
    pub credential: Option<String>,
}

pub async fn passkeys_register_finish(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<RegisterFinishParams>,
) -> Response {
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
    let handle = p.handle.clone().unwrap_or_default();
    let state = match flow.pending_passkey_registrations.lock() {
        Ok(mut map) => map.remove(&handle),
        Err(_) => None,
    };
    let Some(state) = state else {
        return denied(
            flow,
            "account/passkeys/register/finish",
            "unknown_registration_handle",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "unknown or already-used registration handle",
        );
    };
    let credential_json = p.credential.clone().unwrap_or_default();
    let response: webauthn_rs::prelude::RegisterPublicKeyCredential =
        match serde_json::from_str(&credential_json) {
            Ok(r) => r,
            Err(_) => {
                return denied(
                    flow,
                    "account/passkeys/register/finish",
                    "malformed_credential",
                    "",
                    &session.identity_key,
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "credential is not a registration response",
                );
            }
        };
    let standalone = matches!(
        p.standalone.as_deref(),
        Some("true") | Some("on") | Some("1")
    );
    // The binding: standalone only on the holder's explicit
    // choice; by default the passkey ties to the sign-in path
    // that established this session (its identity key is
    // `provider:subject`).
    let (binding, bound_provider, bound_subject) = if standalone {
        (BINDING_STANDALONE, None, None)
    } else {
        match session.identity_key.split_once(':') {
            Some((provider, subject)) if !provider.is_empty() && !subject.is_empty() => (
                BINDING_PATH,
                Some(provider.to_string()),
                Some(subject.to_string()),
            ),
            _ => {
                return denied(
                    flow,
                    "account/passkeys/register/finish",
                    "session_has_no_sign_in_path",
                    "",
                    &session.identity_key,
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "the establishing session names no sign-in path to bind to; choose standalone",
                );
            }
        }
    };
    let name = p
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "passkey".to_string());
    let row = match flow.passkeys.finish_registration(
        &session.account_id,
        &state,
        &response,
        &name,
        binding,
        bound_provider.as_deref(),
        bound_subject.as_deref(),
        PASSKEY_ACTOR,
    ) {
        Ok(row) => row,
        Err(_) => {
            return denied(
                flow,
                "account/passkeys/register/finish",
                "registration_failed",
                "",
                &session.identity_key,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "passkey registration verification failed",
            );
        }
    };
    if let Err(resp) = audit_passkey(flow, &session, "passkey_registered") {
        return resp;
    }
    Json(passkey_json(&row)).into_response()
}

// ----------------------------------------------------------------
// Passkey session establishment (#18178, slice 3 of #13973):
// `POST /account/passkeys/login/begin`,
// `POST /account/passkeys/login/finish`.
//
// The one surface in this module that does NOT require an
// account session — it establishes one. A verified passkey
// assertion mints the same session a door login mints (same
// store, same cookie, same per-identity establishment rate
// limit, via `FlowState::establish_session_cookie`), scoped by
// the credential's binding (#13973 §5.3): a standalone passkey
// alone reaches the account session; a path-bound passkey
// reaches sessions for exactly its attached providers — the
// finish step names the sign-in path the assertion is presented
// under, and any other path is a denial. Begin is rate-limited
// per account under the establishment budget, so challenge
// minting cannot be farmed either. Every outcome is audited:
// denials through `denied`, establishments in the provider
// audit record and in the passkey store's own history
// (`passkey_auth` / `passkey_auth_denied`, actor
// `passkey-login`).
// ----------------------------------------------------------------

/// The actor stamped into the passkey history for assertions
/// presented to the login surface.
const PASSKEY_LOGIN_ACTOR: &str = "passkey-login";

#[derive(Debug, Default, Deserialize)]
pub struct LoginBeginParams {
    pub account_id: Option<String>,
}

pub async fn passkeys_login_begin(
    State(st): State<crate::AppState>,
    Form(p): Form<LoginBeginParams>,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let account_id = p.account_id.clone().unwrap_or_default();
    if account_id.is_empty() {
        return denied(
            flow,
            "account/passkeys/login/begin",
            "missing_account_id",
            "",
            "",
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "account_id is required",
        );
    }
    if !flow.rate_limiter.allow(
        "passkey-login",
        &account_id,
        SESSION_ESTABLISH_LIMIT,
        SESSION_ESTABLISH_WINDOW_SECS,
    ) {
        return denied(
            flow,
            "account/passkeys/login/begin",
            "rate_limited",
            "",
            &account_id,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many passkey login attempts; try again shortly",
        );
    }
    let (rcr, state) = match flow.passkeys.begin_authentication(&account_id) {
        Ok(pair) => pair,
        Err(_) => {
            // An account with no active passkey (or no such
            // account) cannot start; the answer does not say
            // which, so the surface is not an account oracle.
            return denied(
                flow,
                "account/passkeys/login/begin",
                "no_active_passkey",
                "",
                &account_id,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "passkey login cannot be started for this account",
            );
        }
    };
    let handle = random_b64url(32);
    match flow.pending_passkey_authentications.lock() {
        Ok(mut map) => {
            map.insert(handle.clone(), state);
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "passkey authentication state unavailable",
            );
        }
    }
    if flow
        .audit
        .record(
            "account/passkeys/login",
            "allowed",
            "passkey_login_begun",
            "",
            &account_id,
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
        "handle": handle,
        "request_challenge": rcr,
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct LoginFinishParams {
    pub handle: Option<String>,
    /// The sign-in path the assertion is presented under (a
    /// provider name). Required for path-bound passkeys —
    /// the session is established for exactly that provider
    /// when the credential is attached to it; ignored for
    /// standalone passkeys, which bind to the account only.
    pub provider: Option<String>,
    /// The authenticator's `PublicKeyCredential`, as a JSON
    /// string (mirrors the registration finish surface).
    pub credential: Option<String>,
}

pub async fn passkeys_login_finish(
    State(st): State<crate::AppState>,
    Form(p): Form<LoginFinishParams>,
) -> Response {
    let flow = match flow_or_503(&st) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let handle = p.handle.clone().unwrap_or_default();
    let state = match flow.pending_passkey_authentications.lock() {
        Ok(mut map) => map.remove(&handle),
        Err(_) => None,
    };
    let Some(state) = state else {
        return denied(
            flow,
            "account/passkeys/login/finish",
            "unknown_authentication_handle",
            "",
            "",
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "unknown or already-used authentication handle",
        );
    };
    let credential_json = p.credential.clone().unwrap_or_default();
    let response: webauthn_rs::prelude::PublicKeyCredential =
        match serde_json::from_str(&credential_json) {
            Ok(r) => r,
            Err(_) => {
                return denied(
                    flow,
                    "account/passkeys/login/finish",
                    "malformed_credential",
                    "",
                    "",
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "credential is not an authentication response",
                );
            }
        };
    let provider = p.provider.clone().filter(|v| !v.trim().is_empty());
    let (row, identity_key) = match flow.passkeys.finish_authentication_for_session(
        &state,
        &response,
        provider.as_deref(),
        PASSKEY_LOGIN_ACTOR,
    ) {
        Ok(pair) => pair,
        Err(_) => {
            return denied(
                flow,
                "account/passkeys/login/finish",
                "passkey_login_failed",
                "",
                "",
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "passkey assertion did not establish a session",
            );
        }
    };
    // One passkey never satisfies a two-factor policy (#13974): an
    // account with an active policy gets its account session only
    // from a sign-in that satisfied both factors. A policy that
    // cannot be read denies, as the sign-in gate does.
    let policy_account = flow
        .identities
        .resolve_account_id(&row.account_id)
        .unwrap_or_else(|_| row.account_id.clone());
    let policy = match flow.factor_policies.as_deref() {
        Some(store) => store.policy(&policy_account),
        None => Err("factor policy store unavailable".to_string()),
    };
    match policy {
        Ok(None) => {}
        Ok(Some(_)) => {
            return denied(
                flow,
                "account/passkeys/login/finish",
                "factor_policy_requires_second_factor",
                "",
                &identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "this account signs in with two factors; a passkey alone does not open an account session",
            );
        }
        Err(_) => {
            return denied(
                flow,
                "account/passkeys/login/finish",
                "factor_policy_unavailable",
                "",
                &identity_key,
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "factor policy could not be read",
            );
        }
    }
    // The same establishment path as a door login: per-identity
    // rate limit, the shared session store, the same cookie.
    let Some(cookie) = flow.establish_session_cookie(
        &identity_key,
        &row.account_id,
        vec![crate::factors::Factor::passkey(&row.credential_id)],
    ) else {
        return denied(
            flow,
            "account/passkeys/login/finish",
            "session_establish_failed",
            "",
            &identity_key,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "session establishment is rate-limited or unavailable; try again shortly",
        );
    };
    if flow
        .audit
        .record(
            "account/passkeys/login",
            "allowed",
            "passkey_session_established",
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
    let mut body = passkey_json(&row);
    body["account_id"] = serde_json::Value::String(row.account_id.clone());
    body["identity_key"] = serde_json::Value::String(identity_key);
    with_session_cookie(Json(body).into_response(), Some(cookie))
}

#[derive(Debug, Default, Deserialize)]
pub struct CredentialParams {
    pub credential_id: Option<String>,
    pub provider: Option<String>,
    pub name: Option<String>,
    pub standalone: Option<String>,
    pub bound_provider: Option<String>,
    pub bound_subject: Option<String>,
}

fn credential_id_or_400(
    flow: &FlowState,
    session: &Session,
    endpoint: &str,
    p: &CredentialParams,
) -> Result<String, Response> {
    let id = p.credential_id.clone().unwrap_or_default();
    if id.is_empty() {
        return Err(denied(
            flow,
            endpoint,
            "missing_credential_id",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "credential_id is required",
        ));
    }
    Ok(id)
}

/// Shared shape of the single-credential management acts: session
/// + rate limit + ownership, then the store act, then the audit
/// record and the updated row as the response.
fn passkey_act(
    st: &crate::AppState,
    headers: &HeaderMap,
    endpoint: &str,
    p: &CredentialParams,
    act: impl FnOnce(&FlowState, &PasskeyRow, &CredentialParams) -> Result<bool, String>,
    event: &str,
) -> Response {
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
    let credential_id = match credential_id_or_400(flow, &session, endpoint, p) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let row = match own_passkey(flow, &session, endpoint, &credential_id) {
        Ok(row) => row,
        Err(resp) => return resp,
    };
    match act(flow, &row, p) {
        Ok(true) => {}
        Ok(false) => {
            return denied(
                flow,
                endpoint,
                "passkey_act_noop",
                "",
                &session.identity_key,
                StatusCode::CONFLICT,
                "conflict",
                "the passkey is not in a state this act can change",
            );
        }
        Err(e) => {
            return denied(
                flow,
                endpoint,
                "passkey_act_failed",
                "",
                &session.identity_key,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                &e,
            );
        }
    }
    if let Err(resp) = audit_passkey(flow, &session, event) {
        return resp;
    }
    match flow.passkeys.store().credential(&credential_id) {
        Ok(Some((row, _))) => Json(passkey_json(&row)).into_response(),
        _ => err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "passkey store unavailable",
        ),
    }
}

pub async fn passkeys_attach(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<CredentialParams>,
) -> Response {
    passkey_act(
        &st,
        &headers,
        "account/passkeys/attach",
        &p,
        |flow, row, p| {
            let provider = p.provider.clone().unwrap_or_default();
            if provider.is_empty() {
                return Err("provider is required".to_string());
            }
            flow.passkeys
                .store()
                .attach_provider(&row.credential_id, &provider, PASSKEY_ACTOR)
        },
        "passkey_attached",
    )
}

pub async fn passkeys_detach(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<CredentialParams>,
) -> Response {
    passkey_act(
        &st,
        &headers,
        "account/passkeys/detach",
        &p,
        |flow, row, p| {
            let provider = p.provider.clone().unwrap_or_default();
            if provider.is_empty() {
                return Err("provider is required".to_string());
            }
            flow.passkeys
                .store()
                .detach_provider(&row.credential_id, &provider, PASSKEY_ACTOR)
        },
        "passkey_detached",
    )
}

pub async fn passkeys_rename(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<CredentialParams>,
) -> Response {
    passkey_act(
        &st,
        &headers,
        "account/passkeys/rename",
        &p,
        |flow, row, p| {
            let name = p.name.clone().unwrap_or_default();
            flow.passkeys
                .store()
                .rename(&row.credential_id, &name, PASSKEY_ACTOR)
        },
        "passkey_renamed",
    )
}

pub async fn passkeys_rebind(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<CredentialParams>,
) -> Response {
    passkey_act(
        &st,
        &headers,
        "account/passkeys/rebind",
        &p,
        |flow, row, p| {
            let standalone = matches!(
                p.standalone.as_deref(),
                Some("true") | Some("on") | Some("1")
            );
            let (binding, provider, subject) = if standalone {
                (BINDING_STANDALONE, None, None)
            } else {
                (
                    BINDING_PATH,
                    p.bound_provider.as_deref(),
                    p.bound_subject.as_deref(),
                )
            };
            flow.passkeys.store().rebind(
                &row.credential_id,
                binding,
                provider,
                subject,
                PASSKEY_ACTOR,
            )
        },
        "passkey_rebound",
    )
}

pub async fn passkeys_revoke(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<CredentialParams>,
) -> Response {
    passkey_act(
        &st,
        &headers,
        "account/passkeys/revoke",
        &p,
        |flow, row, _p| {
            flow.passkeys
                .store()
                .revoke(&row.credential_id, PASSKEY_ACTOR)
        },
        "passkey_revoked",
    )
}
