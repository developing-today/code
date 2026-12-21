//! The account merge and profile repointing surface (#13975 slices
//! 2b and 3b): `GET /account/merge`, `POST /account/merge/offer`,
//! `POST /account/merge/claim`, `POST /account/merge/confirm`,
//! `POST /account/merge/cancel`, and `GET /account/profile`,
//! `POST /account/profile/repoint`, all on the account-session
//! discipline of `account.rs`.
//!
//! Merge is a two-key act: it joins everything either account can
//! reach, so both accounts' own sessions take part, and the
//! primary decides last, seeing exactly which account it absorbs.
//!
//! 1. **Offer.** The primary's session opens an offer and gets a
//!    one-time offer code. Nothing about the other account is
//!    named yet; the holder carries the code to their other
//!    account.
//! 2. **Claim.** The secondary's session presents the code. That
//!    is the secondary's consent to being absorbed. The claim
//!    binds the secondary account to the offer and answers with
//!    the merge preview: the identities that will repoint and the
//!    secondary-only roles that need a keep or drop decision.
//! 3. **Confirm.** The primary's session confirms the claimed
//!    offer with an explicit keep or drop for every secondary-only
//!    role, never silently granted and never silently dropped.
//!    The store merge (#15393) then runs in one transaction,
//!    writing both accounts' histories, and every session still
//!    held by the secondary ends.
//!
//! A leaked offer code lets someone claim the offer, never complete
//! it: the primary sees the claiming account's identities before it
//! confirms, and either side can cancel. An offer belongs to its
//! primary and its claimant only; to any other session it is
//! indistinguishable from an offer that does not exist (404). An
//! offer lives in memory for the session lifetime, like sessions
//! and authorization codes, so a provider restart ends every open
//! offer.
//!
//! The merge is not reversible from here: the secondary's
//! identities stay repointed. Profile repointing is the after-merge
//! surface: each profile attribute of the account (`picture`,
//! `summary`, `display_name`) can be sourced, one by one, from the
//! account itself or from any account merged into it, each change
//! an `attribute-repoint` event in the account history (#15796).

use crate::account::{flow_or_503, rate_limit, require_session};
use crate::flow::{FlowState, denied, err_json};
use crate::identities::MergePreview;
use crate::registry::{now_unix, random_b64url};
use crate::session::{SESSION_TTL_SECS, Session};
use axum::{
    Json,
    extract::{Form, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;

/// The actor stamped into the account history for merges and
/// repoints taken through established sessions (the same actor
/// the pending-claim and passkey surfaces stamp).
pub const MERGE_ACTOR: &str = "established-session";

/// An offer lives as long as a session: ample to carry the code to
/// the other account and back.
pub const MERGE_OFFER_TTL_SECS: i64 = SESSION_TTL_SECS;

/// One open merge offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeOffer {
    pub code: String,
    /// The account that opened the offer and will absorb.
    pub primary: String,
    /// The identity whose session opened it.
    pub primary_identity: String,
    /// The account that claimed it, and the identity whose
    /// session claimed it: `None` until claimed.
    pub secondary: Option<(String, String)>,
    pub expires_at: i64,
}

/// In-memory offer store. Poisoned locks fail closed: lookups miss
/// and creation fails, so a broken store refuses merges rather than
/// waving one through.
#[derive(Default)]
pub struct MergeOfferStore {
    offers: Mutex<HashMap<String, MergeOffer>>,
}

impl MergeOfferStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open an offer for `primary`, replacing any offer `primary`
    /// already had open, so one account holds at most one offer.
    pub fn open(&self, primary: &str, primary_identity: &str) -> Option<MergeOffer> {
        self.open_with_ttl(primary, primary_identity, MERGE_OFFER_TTL_SECS)
    }

    fn open_with_ttl(
        &self,
        primary: &str,
        primary_identity: &str,
        ttl_secs: i64,
    ) -> Option<MergeOffer> {
        let mut map = self.offers.lock().ok()?;
        let now = now_unix();
        map.retain(|_, o| o.expires_at >= now && o.primary != primary);
        let offer = MergeOffer {
            code: random_b64url(24),
            primary: primary.to_string(),
            primary_identity: primary_identity.to_string(),
            secondary: None,
            expires_at: now + ttl_secs,
        };
        map.insert(offer.code.clone(), offer.clone());
        Some(offer)
    }

    /// A live offer by code; expired offers are pruned and miss.
    pub fn get(&self, code: &str) -> Option<MergeOffer> {
        let mut map = self.offers.lock().ok()?;
        let offer = map.get(code).cloned()?;
        if offer.expires_at < now_unix() {
            map.remove(code);
            return None;
        }
        Some(offer)
    }

    /// The live offers an account takes part in, as primary or as
    /// claimant, oldest first.
    pub fn for_account(&self, account_id: &str) -> Vec<MergeOffer> {
        let Ok(mut map) = self.offers.lock() else {
            return Vec::new();
        };
        let now = now_unix();
        map.retain(|_, o| o.expires_at >= now);
        let mut out: Vec<MergeOffer> = map
            .values()
            .filter(|o| {
                o.primary == account_id
                    || o.secondary.as_ref().is_some_and(|(a, _)| a == account_id)
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| a.expires_at.cmp(&b.expires_at).then(a.code.cmp(&b.code)));
        out
    }

    /// Bind a claimant to an unclaimed live offer. `false` when the
    /// offer is gone or already claimed.
    pub fn claim(&self, code: &str, secondary: &str, secondary_identity: &str) -> bool {
        let Ok(mut map) = self.offers.lock() else {
            return false;
        };
        match map.get_mut(code) {
            Some(offer) if offer.expires_at >= now_unix() && offer.secondary.is_none() => {
                offer.secondary = Some((secondary.to_string(), secondary_identity.to_string()));
                true
            }
            _ => false,
        }
    }

    /// Put back an offer taken for a confirm the store refused.
    pub fn restore(&self, offer: MergeOffer) {
        if let Ok(mut map) = self.offers.lock() {
            map.insert(offer.code.clone(), offer);
        }
    }

    /// Remove an offer; returns it when it was there.
    pub fn take(&self, code: &str) -> Option<MergeOffer> {
        self.offers.lock().ok()?.remove(code)
    }
}

/// Whether the session's account takes part in the offer, as its
/// primary or its claimant.
fn party_to(offer: &MergeOffer, session: &Session) -> bool {
    offer.primary == session.account_id
        || offer
            .secondary
            .as_ref()
            .is_some_and(|(a, _)| a == &session.account_id)
}

fn preview_json(preview: &MergePreview) -> serde_json::Value {
    serde_json::json!({
        "primary": preview.primary,
        "secondary": preview.secondary,
        "secondary_only_roles": preview.secondary_only_roles,
        "identities": preview.identities.iter().map(|(provider, subject)| serde_json::json!({
            "provider": provider,
            "subject": subject,
        })).collect::<Vec<_>>(),
    })
}

fn offer_json(flow: &FlowState, offer: &MergeOffer, session: &Session) -> serde_json::Value {
    let role = if offer.primary == session.account_id {
        "primary"
    } else {
        "secondary"
    };
    let mut body = serde_json::json!({
        "offer": offer.code,
        "role": role,
        "primary": offer.primary,
        "status": if offer.secondary.is_some() { "claimed" } else { "open" },
        "expires_at": offer.expires_at,
    });
    if let Some((secondary, _)) = &offer.secondary {
        body["secondary"] = serde_json::Value::String(secondary.clone());
        if let Ok(preview) = flow.identities.merge_preview(&offer.primary, secondary) {
            body["preview"] = preview_json(&preview);
        }
    }
    body
}

/// Audit an allowed act; a failed audit write fails the act.
fn audit_allowed(
    flow: &FlowState,
    endpoint: &str,
    reason: &str,
    identity: &str,
) -> Result<(), Response> {
    flow.audit
        .record(endpoint, "allowed", reason, "", identity)
        .map(|_| ())
        .map_err(|_| {
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "audit write failed",
            )
        })
}

/// The session's account must be live: a session that outlived its
/// account's merge (or one minted for a shell) acts for nothing.
fn require_live_account(
    flow: &FlowState,
    endpoint: &str,
    session: &Session,
) -> Result<(), Response> {
    match flow.identities.merged_into(&session.account_id) {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(denied(
            flow,
            endpoint,
            "account_merged",
            "",
            &session.identity_key,
            StatusCode::CONFLICT,
            "account_merged",
            "this account has been merged into another; sign in again",
        )),
        Err(_) => Err(err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "identity store unavailable",
        )),
    }
}

/// Session, rate limit, live account: the common gate of every act
/// on this surface, in that order (the budget is spent before any
/// store work, as on the rest of the account surface).
fn gate<'a>(
    st: &'a crate::AppState,
    headers: &HeaderMap,
    endpoint: &str,
) -> Result<(&'a FlowState, Session), Response> {
    let flow = flow_or_503(st)?;
    let session = require_session(flow, headers)?;
    rate_limit(flow, &session)?;
    require_live_account(flow, endpoint, &session)?;
    Ok((flow, session))
}

fn offer_not_found(flow: &FlowState, endpoint: &str, session: &Session) -> Response {
    denied(
        flow,
        endpoint,
        "offer_not_found",
        "",
        &session.identity_key,
        StatusCode::NOT_FOUND,
        "not_found",
        "no open merge offer by that code for this account",
    )
}

#[derive(Debug, Default, Deserialize)]
pub struct OfferParams {
    pub offer: Option<String>,
    /// Comma-separated secondary-only roles to keep (confirm only).
    pub keep: Option<String>,
    /// Comma-separated secondary-only roles to drop (confirm only).
    pub drop: Option<String>,
}

fn role_list(raw: &Option<String>) -> Vec<String> {
    raw.as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .collect()
}

/// `GET /account/merge`: the open offers the session's account
/// takes part in, with the preview once claimed.
pub async fn merge_list(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
    let (flow, session) = match gate(&st, &headers, "account/merge") {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let offers: Vec<serde_json::Value> = flow
        .merge_offers
        .for_account(&session.account_id)
        .iter()
        .map(|offer| offer_json(flow, offer, &session))
        .collect();
    if let Err(resp) = audit_allowed(flow, "account/merge", "merge_listed", &session.identity_key) {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "offers": offers,
    }))
    .into_response()
}

/// `POST /account/merge/offer`: the primary's session opens an
/// offer and receives its one-time code.
pub async fn merge_offer(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
    let endpoint = "account/merge/offer";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let Some(offer) = flow
        .merge_offers
        .open(&session.account_id, &session.identity_key)
    else {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "merge offer store unavailable",
        );
    };
    if let Err(resp) = audit_allowed(flow, endpoint, "merge_offered", &session.identity_key) {
        flow.merge_offers.take(&offer.code);
        return resp;
    }
    Json(offer_json(flow, &offer, &session)).into_response()
}

/// `POST /account/merge/claim` (`offer`): the secondary's session
/// consents to being absorbed and gets the merge preview.
pub async fn merge_claim(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<OfferParams>,
) -> Response {
    let endpoint = "account/merge/claim";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let code = p.offer.clone().unwrap_or_default();
    let Some(offer) = flow.merge_offers.get(&code) else {
        return offer_not_found(flow, endpoint, &session);
    };
    if offer.primary == session.account_id {
        return denied(
            flow,
            endpoint,
            "merge_into_self",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "an offer is claimed from the other account's session, not the one that opened it",
        );
    }
    if offer.secondary.is_some() {
        // Claimed already: by this account it is a repeat, by any
        // other it does not exist for this session.
        if party_to(&offer, &session) {
            return Json(offer_json(flow, &offer, &session)).into_response();
        }
        return offer_not_found(flow, endpoint, &session);
    }
    // The store's data rules (config account never a secondary, no
    // merged shell on either side) answer before anything binds.
    if let Err(why) = flow
        .identities
        .merge_preview(&offer.primary, &session.account_id)
    {
        return denied(
            flow,
            endpoint,
            "merge_refused",
            "",
            &session.identity_key,
            StatusCode::CONFLICT,
            "merge_refused",
            &why,
        );
    }
    if !flow
        .merge_offers
        .claim(&code, &session.account_id, &session.identity_key)
    {
        return offer_not_found(flow, endpoint, &session);
    }
    if let Err(resp) = audit_allowed(flow, endpoint, "merge_claimed", &session.identity_key) {
        return resp;
    }
    match flow.merge_offers.get(&code) {
        Some(offer) => Json(offer_json(flow, &offer, &session)).into_response(),
        None => offer_not_found(flow, endpoint, &session),
    }
}

/// `POST /account/merge/confirm` (`offer`, `keep`, `drop`): the
/// primary's session completes a claimed offer.
pub async fn merge_confirm(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<OfferParams>,
) -> Response {
    let endpoint = "account/merge/confirm";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let code = p.offer.clone().unwrap_or_default();
    let offer = match flow.merge_offers.get(&code) {
        Some(offer) if party_to(&offer, &session) => offer,
        _ => return offer_not_found(flow, endpoint, &session),
    };
    if offer.primary != session.account_id {
        return denied(
            flow,
            endpoint,
            "not_primary",
            "",
            &session.identity_key,
            StatusCode::FORBIDDEN,
            "forbidden",
            "only the session of the account that opened the offer confirms it",
        );
    }
    let Some((secondary, _)) = offer.secondary.clone() else {
        return denied(
            flow,
            endpoint,
            "offer_unclaimed",
            "",
            &session.identity_key,
            StatusCode::CONFLICT,
            "offer_unclaimed",
            "the other account has not claimed this offer yet",
        );
    };
    let keep = role_list(&p.keep);
    let drop = role_list(&p.drop);
    // Taken before the store merge, so two confirms can never both
    // run it; put back if the store refuses (an undecided role).
    let Some(offer) = flow.merge_offers.take(&code) else {
        return offer_not_found(flow, endpoint, &session);
    };
    let outcome = match flow
        .identities
        .merge(&offer.primary, &secondary, &keep, &drop, MERGE_ACTOR)
    {
        Ok(outcome) => outcome,
        Err(why) => {
            flow.merge_offers.restore(offer);
            return denied(
                flow,
                endpoint,
                "merge_refused",
                "",
                &session.identity_key,
                StatusCode::CONFLICT,
                "merge_refused",
                &why,
            );
        }
    };
    // The secondary is a shell now: its sessions act for nothing.
    flow.sessions.revoke_account(&secondary);
    if let Err(resp) = audit_allowed(flow, endpoint, "merge_confirmed", &session.identity_key) {
        return resp;
    }
    Json(serde_json::json!({
        "primary": offer.primary,
        "secondary": secondary,
        "status": "merged",
        "primary_roles": outcome.primary_roles,
        "kept_roles": outcome.kept_roles,
        "dropped_roles": outcome.dropped_roles,
        "repointed": outcome.repointed.iter().map(|(provider, subject)| serde_json::json!({
            "provider": provider,
            "subject": subject,
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

/// `POST /account/merge/cancel` (`offer`): either party ends an
/// offer before it completes.
pub async fn merge_cancel(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<OfferParams>,
) -> Response {
    let endpoint = "account/merge/cancel";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let code = p.offer.clone().unwrap_or_default();
    match flow.merge_offers.get(&code) {
        Some(offer) if party_to(&offer, &session) => {
            flow.merge_offers.take(&code);
        }
        _ => return offer_not_found(flow, endpoint, &session),
    }
    if let Err(resp) = audit_allowed(flow, endpoint, "merge_cancelled", &session.identity_key) {
        return resp;
    }
    Json(serde_json::json!({ "offer": code, "status": "cancelled" })).into_response()
}

/// `GET /account/profile`: where each profile attribute of the
/// session's account reads from now, and the accounts each may be
/// sourced from (the account itself and any merged into it).
pub async fn profile_get(State(st): State<crate::AppState>, headers: HeaderMap) -> Response {
    let endpoint = "account/profile";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let (sources, candidates) = match (
        flow.identities.attribute_sources(&session.account_id),
        flow.identities.attribute_candidates(&session.account_id),
    ) {
        (Ok(sources), Ok(candidates)) => (sources, candidates),
        _ => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "identity store unavailable",
            );
        }
    };
    if let Err(resp) = audit_allowed(flow, endpoint, "profile_listed", &session.identity_key) {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "attributes": sources.iter().map(|s| serde_json::json!({
            "attribute": s.attribute,
            "source_account_id": s.source_account_id,
            "value": s.value,
        })).collect::<Vec<_>>(),
        "sources": candidates,
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct RepointParams {
    pub attribute: Option<String>,
    pub source: Option<String>,
}

/// `POST /account/profile/repoint` (`attribute`, `source`): source
/// one profile attribute of the session's account from the account
/// itself or from an account merged into it.
pub async fn profile_repoint(
    State(st): State<crate::AppState>,
    headers: HeaderMap,
    Form(p): Form<RepointParams>,
) -> Response {
    let endpoint = "account/profile/repoint";
    let (flow, session) = match gate(&st, &headers, endpoint) {
        Ok(gated) => gated,
        Err(resp) => return resp,
    };
    let attribute = p.attribute.clone().unwrap_or_default();
    let source = p.source.clone().unwrap_or_default();
    if !crate::identities::PROFILE_ATTRIBUTES.contains(&attribute.as_str()) {
        return denied(
            flow,
            endpoint,
            "unknown_attribute",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            &format!(
                "attribute must be one of: {}",
                crate::identities::PROFILE_ATTRIBUTES.join(", ")
            ),
        );
    }
    // A source that is neither this account nor merged into it is
    // the same 404 whether or not it exists.
    match flow.identities.attribute_candidates(&session.account_id) {
        Ok(candidates) if candidates.contains(&source) => {}
        Ok(_) => {
            return denied(
                flow,
                endpoint,
                "source_not_found",
                "",
                &session.identity_key,
                StatusCode::NOT_FOUND,
                "not_found",
                "no source account by that id for this account",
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
    let changed = match flow.identities.repoint_attribute(
        &session.account_id,
        &attribute,
        &source,
        MERGE_ACTOR,
    ) {
        Ok(changed) => changed,
        Err(why) => {
            return denied(
                flow,
                endpoint,
                "repoint_refused",
                "",
                &session.identity_key,
                StatusCode::CONFLICT,
                "repoint_refused",
                &why,
            );
        }
    };
    if let Err(resp) = audit_allowed(
        flow,
        endpoint,
        if changed {
            "attribute_repointed"
        } else {
            "attribute_unchanged"
        },
        &session.identity_key,
    ) {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "attribute": attribute,
        "source_account_id": source,
        "changed": changed,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_holds_one_offer_and_a_claim_binds_once() {
        let store = MergeOfferStore::new();
        let first = store.open("a", "google:a").expect("open");
        let second = store.open("a", "google:a").expect("reopen");
        assert!(store.get(&first.code).is_none(), "reopening replaces");
        assert!(store.claim(&second.code, "b", "github:b"));
        assert!(!store.claim(&second.code, "c", "github:c"), "claims once");
        let offer = store.get(&second.code).expect("still open");
        assert_eq!(offer.secondary, Some(("b".into(), "github:b".into())));
        assert_eq!(store.for_account("a").len(), 1);
        assert_eq!(store.for_account("b").len(), 1);
        assert!(store.for_account("c").is_empty());
        assert!(store.take(&second.code).is_some());
        assert!(store.get(&second.code).is_none());
    }

    #[test]
    fn expired_offers_miss_and_cannot_be_claimed() {
        let store = MergeOfferStore::new();
        let offer = store.open_with_ttl("a", "google:a", -1).expect("open");
        assert!(store.get(&offer.code).is_none());
        assert!(!store.claim(&offer.code, "b", "github:b"));
        assert!(store.for_account("a").is_empty());
    }

    #[test]
    fn role_lists_split_on_commas_and_skip_blanks() {
        assert_eq!(
            role_list(&Some(" agent, ,orchestrator ".into())),
            vec!["agent".to_string(), "orchestrator".to_string()]
        );
        assert!(role_list(&None).is_empty());
    }
}
