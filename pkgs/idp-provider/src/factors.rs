//! Configurable two-factor sign-in (#13974, slice 1): the per-account
//! factor policy, its pair model, the evaluation gate in front of
//! token issuance, and the pending-authentication state a sign-in
//! holds between its first and second factor.
//!
//! - `factor_policies` — at most one row per account (absent =
//!   single-factor, today's behaviour). The row holds two slots,
//!   each a [`FactorRef`]: a specific provider identity, a specific
//!   passkey, any active passkey, or any other provider.
//! - `factor_policy_events` — append-only history
//!   (`factor_policy_set` | `factor_policy_change` |
//!   `factor_policy_clear`), protected by the same no-UPDATE /
//!   no-DELETE triggers as the identity and passkey histories.
//!
//! Evaluation ([`evaluate`]) is a direct check of the satisfied
//! factors against the two slots. The two factors must be distinct
//! sign-in paths: the same provider identity or the same passkey
//! never satisfies both slots, while two different passkeys or two
//! different providers can. A sign-in that has satisfied one slot
//! parks in a [`PendingAuth`]: it holds no tokens and no account
//! session, only the right to present the second factor within
//! [`PENDING_AUTH_TTL_SECS`], once, for the same relying-party flow.
//!
//! The self-configuration surface (slice 2 of #13974) is at the end
//! of this module: `GET /account/factors` shows the account's policy,
//! the sign-in paths it holds and the policy history, and
//! `POST /account/factors/set` and `/account/factors/clear` enable,
//! change and clear the policy from the account session. While a
//! policy is active, changing or clearing it needs a session whose
//! own sign-in satisfied that policy, so a single-factor compromise
//! cannot strip the second factor. A new policy must be completable
//! by two distinct paths the account holds, so enabling two-factor
//! never locks the account out of signing in. Every change takes
//! effect on the next sign-in.

use crate::flow::{FlowState, denied, err_json, issue_code, with_session_cookie};
use crate::registry::{now_unix, random_b64url};
use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// How long a parked first factor waits for the second one.
pub const PENDING_AUTH_TTL_SECS: i64 = 300;

pub const EVENT_SET: &str = "factor_policy_set";
pub const EVENT_CHANGE: &str = "factor_policy_change";
pub const EVENT_CLEAR: &str = "factor_policy_clear";

/// One slot of a factor policy: which sign-in path fills it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactorRef {
    /// Exactly this provider identity (`provider:<provider>:<subject>`).
    Provider { provider: String, subject: String },
    /// Exactly this passkey (`passkey:<credential-id>`).
    Passkey { credential_id: String },
    /// Any active passkey on the account (`any-passkey`).
    AnyPasskey,
    /// Any provider identity on the account whose provider differs
    /// from the one filling the other slot (`any-other-provider`).
    AnyOtherProvider,
}

impl FactorRef {
    /// Parse the stored form. Unknown or malformed references are
    /// refused, never read as a wildcard.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "any-passkey" => return Ok(FactorRef::AnyPasskey),
            "any-other-provider" => return Ok(FactorRef::AnyOtherProvider),
            _ => {}
        }
        if let Some(rest) = s.strip_prefix("provider:") {
            if let Some((provider, subject)) = rest.split_once(':') {
                if !provider.is_empty() && !subject.is_empty() {
                    return Ok(FactorRef::Provider {
                        provider: provider.to_string(),
                        subject: subject.to_string(),
                    });
                }
            }
            return Err(format!("malformed provider factor reference {s:?}"));
        }
        if let Some(id) = s.strip_prefix("passkey:") {
            if !id.is_empty() {
                return Ok(FactorRef::Passkey {
                    credential_id: id.to_string(),
                });
            }
            return Err(format!("malformed passkey factor reference {s:?}"));
        }
        Err(format!("unknown factor reference {s:?}"))
    }

    pub fn as_string(&self) -> String {
        match self {
            FactorRef::Provider { provider, subject } => format!("provider:{provider}:{subject}"),
            FactorRef::Passkey { credential_id } => format!("passkey:{credential_id}"),
            FactorRef::AnyPasskey => "any-passkey".to_string(),
            FactorRef::AnyOtherProvider => "any-other-provider".to_string(),
        }
    }

    /// Whether `factor` can fill this slot, given the factor filling
    /// the other slot (if any). Distinctness of the two factors is
    /// checked by [`evaluate`]; this only answers the slot's shape.
    fn admits(&self, factor: &Factor, other: Option<&Factor>) -> bool {
        match (self, factor) {
            (
                FactorRef::Provider { provider, subject },
                Factor::Provider {
                    provider: p,
                    subject: s,
                },
            ) => provider == p && subject == s,
            (FactorRef::Passkey { credential_id }, Factor::Passkey { credential_id: c }) => {
                credential_id == c
            }
            (FactorRef::AnyPasskey, Factor::Passkey { .. }) => true,
            (FactorRef::AnyOtherProvider, Factor::Provider { provider, .. }) => match other {
                Some(Factor::Provider { provider: o, .. }) => o != provider,
                _ => true,
            },
            _ => false,
        }
    }

    /// The provider name a door login must come from to fill this
    /// slot, when the slot names one; `None` for passkey slots and
    /// for `any-other-provider`.
    pub fn provider(&self) -> Option<&str> {
        match self {
            FactorRef::Provider { provider, .. } => Some(provider),
            _ => None,
        }
    }

    pub fn is_passkey(&self) -> bool {
        matches!(self, FactorRef::Passkey { .. } | FactorRef::AnyPasskey)
    }
}

/// A factor a sign-in has actually satisfied: a door login with an
/// active provider identity, or a verified passkey assertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Factor {
    Provider { provider: String, subject: String },
    Passkey { credential_id: String },
}

impl Factor {
    pub fn provider(provider: &str, subject: &str) -> Self {
        Factor::Provider {
            provider: provider.to_string(),
            subject: subject.to_string(),
        }
    }

    pub fn passkey(credential_id: &str) -> Self {
        Factor::Passkey {
            credential_id: credential_id.to_string(),
        }
    }

    /// The sign-in path this factor is, as one string: two factors
    /// with the same key are the same path presented twice.
    pub fn key(&self) -> String {
        match self {
            Factor::Provider { provider, subject } => format!("provider:{provider}:{subject}"),
            Factor::Passkey { credential_id } => format!("passkey:{credential_id}"),
        }
    }
}

/// An account's two-factor requirement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactorPolicy {
    pub account_id: String,
    pub slot_a: FactorRef,
    pub slot_b: FactorRef,
    pub updated_at: i64,
}

/// Which slot a factor filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub fn as_str(self) -> &'static str {
        match self {
            Slot::A => "a",
            Slot::B => "b",
        }
    }
}

impl FactorPolicy {
    /// The slot that remains open once `filled` is filled.
    pub fn other(&self, filled: Slot) -> &FactorRef {
        match filled {
            Slot::A => &self.slot_b,
            Slot::B => &self.slot_a,
        }
    }
}

/// What the gate decides about the factors a sign-in has satisfied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evaluation {
    /// Both slots are filled by distinct factors: tokens may issue.
    Complete,
    /// One slot is filled; the sign-in parks until the other is.
    NeedSecond { filled: Slot },
    /// The factors do not satisfy the policy.
    Denied { reason: &'static str },
}

/// Refuse a pair of slots that can never be satisfied by two
/// distinct factors: the same specific path in both slots.
pub fn validate_slots(slot_a: &FactorRef, slot_b: &FactorRef) -> Result<(), String> {
    match (slot_a, slot_b) {
        (FactorRef::Provider { .. }, FactorRef::Provider { .. })
        | (FactorRef::Passkey { .. }, FactorRef::Passkey { .. })
            if slot_a == slot_b =>
        {
            Err(format!(
                "both slots name the same sign-in path ({}); two-factor needs two distinct paths",
                slot_a.as_string()
            ))
        }
        _ => Ok(()),
    }
}

/// Evaluate the satisfied factors, in the order they were presented,
/// against `policy`. One factor fills a slot or is denied; two
/// factors complete the policy only if they are distinct paths and
/// can be assigned one to each slot (in either order).
pub fn evaluate(policy: &FactorPolicy, satisfied: &[Factor]) -> Evaluation {
    match satisfied {
        [] => Evaluation::Denied {
            reason: "no_factor",
        },
        [first] => {
            if policy.slot_a.admits(first, None) {
                Evaluation::NeedSecond { filled: Slot::A }
            } else if policy.slot_b.admits(first, None) {
                Evaluation::NeedSecond { filled: Slot::B }
            } else {
                Evaluation::Denied {
                    reason: "factor_not_in_policy",
                }
            }
        }
        [first, second] => {
            if first.key() == second.key() {
                return Evaluation::Denied {
                    reason: "factor_repeated",
                };
            }
            let fits = |a: &Factor, b: &Factor| {
                policy.slot_a.admits(a, Some(b)) && policy.slot_b.admits(b, Some(a))
            };
            if fits(first, second) || fits(second, first) {
                Evaluation::Complete
            } else {
                Evaluation::Denied {
                    reason: "factor_pair_not_in_policy",
                }
            }
        }
        _ => Evaluation::Denied {
            reason: "too_many_factors",
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactorPolicyEvent {
    pub ts_unix: i64,
    pub event: String,
    pub account_id: String,
    pub slot_a: Option<String>,
    pub slot_b: Option<String>,
    pub actor: String,
}

/// The factor-policy store. A store that cannot be read fails every
/// lookup, and the gate denies on a failed lookup: an account's
/// second factor is never silently dropped because its policy could
/// not be read.
pub struct FactorPolicyStore {
    conn: Mutex<Connection>,
}

impl FactorPolicyStore {
    /// Open (or create) the factor-policy database at `path`; `None`
    /// opens an in-memory database (tests).
    pub fn open(path: Option<&Path>) -> Result<Self, String> {
        let conn = match path {
            Some(p) => {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!(
                                "failed to create factor-policy db directory {}: {e}",
                                parent.display()
                            )
                        })?;
                    }
                }
                Connection::open(p)
                    .map_err(|e| format!("failed to open factor-policy db {}: {e}", p.display()))?
            }
            None => Connection::open_in_memory()
                .map_err(|e| format!("failed to open in-memory factor-policy db: {e}"))?,
        };
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS factor_policies (
                account_id TEXT PRIMARY KEY,
                slot_a TEXT NOT NULL,
                slot_b TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS factor_policy_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts_unix INTEGER NOT NULL,
                event TEXT NOT NULL,
                account_id TEXT NOT NULL,
                slot_a TEXT,
                slot_b TEXT,
                actor TEXT NOT NULL
            );
            CREATE TRIGGER IF NOT EXISTS factor_policy_events_no_update
            BEFORE UPDATE ON factor_policy_events BEGIN
                SELECT RAISE(ABORT, 'factor-policy history is append-only');
            END;
            CREATE TRIGGER IF NOT EXISTS factor_policy_events_no_delete
            BEFORE DELETE ON factor_policy_events BEGIN
                SELECT RAISE(ABORT, 'factor-policy history is append-only');
            END;",
        )
        .map_err(|e| format!("failed to initialise factor-policy schema: {e}"))?;
        Ok(FactorPolicyStore {
            conn: Mutex::new(conn),
        })
    }

    /// The account's policy, `None` when it signs in single-factor.
    /// A stored slot that no longer parses is an error, not a
    /// missing policy.
    pub fn policy(&self, account_id: &str) -> Result<Option<FactorPolicy>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "factor-policy store unavailable".to_string())?;
        let row = conn
            .query_row(
                "SELECT slot_a, slot_b, updated_at FROM factor_policies WHERE account_id = ?1",
                rusqlite::params![account_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("factor-policy read failed: {e}"))?;
        match row {
            None => Ok(None),
            Some((a, b, updated_at)) => Ok(Some(FactorPolicy {
                account_id: account_id.to_string(),
                slot_a: FactorRef::parse(&a)?,
                slot_b: FactorRef::parse(&b)?,
                updated_at,
            })),
        }
    }

    /// Set (or change) the account's policy. Returns the history
    /// event written: `factor_policy_set` for a first policy,
    /// `factor_policy_change` for a replacement. Takes effect on
    /// the account's next sign-in.
    pub fn set_policy(
        &self,
        account_id: &str,
        slot_a: &FactorRef,
        slot_b: &FactorRef,
        actor: &str,
    ) -> Result<&'static str, String> {
        validate_slots(slot_a, slot_b)?;
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "factor-policy store unavailable".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("factor-policy write failed: {e}"))?;
        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM factor_policies WHERE account_id = ?1",
                rusqlite::params![account_id],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| format!("factor-policy read failed: {e}"))?
            .is_some();
        let now = now_unix();
        let (a, b) = (slot_a.as_string(), slot_b.as_string());
        tx.execute(
            "INSERT INTO factor_policies (account_id, slot_a, slot_b, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id) DO UPDATE SET
                slot_a = excluded.slot_a,
                slot_b = excluded.slot_b,
                updated_at = excluded.updated_at",
            rusqlite::params![account_id, a, b, now],
        )
        .map_err(|e| format!("factor-policy write failed: {e}"))?;
        let event = if exists { EVENT_CHANGE } else { EVENT_SET };
        tx.execute(
            "INSERT INTO factor_policy_events (ts_unix, event, account_id, slot_a, slot_b, actor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![now, event, account_id, a, b, actor],
        )
        .map_err(|e| format!("factor-policy history write failed: {e}"))?;
        tx.commit()
            .map_err(|e| format!("factor-policy write failed: {e}"))?;
        Ok(event)
    }

    /// Clear the account's policy (back to single-factor). Returns
    /// `false`, writing nothing, when there was no policy.
    pub fn clear_policy(&self, account_id: &str, actor: &str) -> Result<bool, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "factor-policy store unavailable".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("factor-policy write failed: {e}"))?;
        let removed = tx
            .execute(
                "DELETE FROM factor_policies WHERE account_id = ?1",
                rusqlite::params![account_id],
            )
            .map_err(|e| format!("factor-policy write failed: {e}"))?;
        if removed == 0 {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO factor_policy_events (ts_unix, event, account_id, slot_a, slot_b, actor)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4)",
            rusqlite::params![now_unix(), EVENT_CLEAR, account_id, actor],
        )
        .map_err(|e| format!("factor-policy history write failed: {e}"))?;
        tx.commit()
            .map_err(|e| format!("factor-policy write failed: {e}"))?;
        Ok(true)
    }

    /// The account's policy history, oldest first.
    pub fn history(&self, account_id: &str) -> Result<Vec<FactorPolicyEvent>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "factor-policy store unavailable".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT ts_unix, event, account_id, slot_a, slot_b, actor
                 FROM factor_policy_events WHERE account_id = ?1 ORDER BY id",
            )
            .map_err(|e| format!("factor-policy history read failed: {e}"))?;
        let rows = stmt
            .query_map(rusqlite::params![account_id], |row| {
                Ok(FactorPolicyEvent {
                    ts_unix: row.get(0)?,
                    event: row.get(1)?,
                    account_id: row.get(2)?,
                    slot_a: row.get(3)?,
                    slot_b: row.get(4)?,
                    actor: row.get(5)?,
                })
            })
            .map_err(|e| format!("factor-policy history read failed: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("factor-policy history read failed: {e}"))
    }
}

/// The relying-party request a parked sign-in continues once its
/// second factor is satisfied: the first step's validated authorize
/// parameters, so the code issued at the end is bound to the flow
/// that started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Continuation {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub nonce: Option<String>,
    pub scope: String,
    pub rp_state: Option<String>,
}

/// A sign-in that has satisfied one slot of its account's policy.
/// It is not a session and grants nothing but presenting the second
/// factor, once, for the same relying-party flow, before it expires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAuth {
    pub account_id: String,
    pub first: Factor,
    pub first_identity_key: String,
    pub filled: Slot,
    pub continuation: Continuation,
    pub expires_at: i64,
}

/// In-memory pending-authentication records, like authorization
/// codes: a provider restart drops every parked sign-in. Poisoned
/// locks fail closed.
#[derive(Default)]
pub struct PendingAuthStore {
    pending: Mutex<HashMap<String, PendingAuth>>,
}

impl PendingAuthStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Park a sign-in and return its handle, or `None` when the store
    /// is unavailable.
    pub fn park(&self, mut record: PendingAuth) -> Option<String> {
        let handle = random_b64url(32);
        let now = now_unix();
        if record.expires_at == 0 {
            record.expires_at = now + PENDING_AUTH_TTL_SECS;
        }
        let mut map = self.pending.lock().ok()?;
        map.retain(|_, p| p.expires_at >= now);
        map.insert(handle.clone(), record);
        Some(handle)
    }

    /// Read a parked sign-in without using it up (to offer the
    /// second step, or to start a passkey ceremony for it).
    pub fn peek(&self, handle: &str) -> Option<PendingAuth> {
        let map = self.pending.lock().ok()?;
        let record = map.get(handle)?;
        (record.expires_at >= now_unix()).then(|| record.clone())
    }

    /// Use a parked sign-in up: single-use, so a handle presented
    /// twice resolves once.
    pub fn take(&self, handle: &str) -> Option<PendingAuth> {
        let mut map = self.pending.lock().ok()?;
        let record = map.remove(handle)?;
        (record.expires_at >= now_unix()).then_some(record)
    }
}

/// A sign-in path an account holds, as the gate would see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPath {
    pub factor: Factor,
    /// For a path-bound passkey (#13973 §5.3): the provider it speaks
    /// for. As a second factor it only serves a sign-in that started
    /// on that provider.
    pub bound_provider: Option<String>,
}

impl HeldPath {
    pub fn provider(provider: &str, subject: &str) -> Self {
        HeldPath {
            factor: Factor::provider(provider, subject),
            bound_provider: None,
        }
    }

    pub fn passkey(credential_id: &str, bound_provider: Option<&str>) -> Self {
        HeldPath {
            factor: Factor::passkey(credential_id),
            bound_provider: bound_provider.map(str::to_string),
        }
    }
}

/// The specific path a slot names, when it names one.
fn named_factor(slot: &FactorRef) -> Option<Factor> {
    match slot {
        FactorRef::Provider { provider, subject } => Some(Factor::provider(provider, subject)),
        FactorRef::Passkey { credential_id } => Some(Factor::passkey(credential_id)),
        FactorRef::AnyPasskey | FactorRef::AnyOtherProvider => None,
    }
}

/// Refuse a proposed policy the account could never complete with
/// the sign-in paths it holds: a slot naming a path the account does
/// not hold, or a pair no two distinct held paths can fill. Today a
/// sign-in starts at a provider door (a passkey is never the first
/// factor of an authorization sign-in), and a path-bound passkey as
/// the second factor serves only a sign-in that started on its
/// provider; the check follows the same shape, so a policy that
/// passes it can be completed by an actual sign-in.
pub fn check_satisfiable(
    slot_a: &FactorRef,
    slot_b: &FactorRef,
    held: &[HeldPath],
) -> Result<(), String> {
    validate_slots(slot_a, slot_b)?;
    for slot in [slot_a, slot_b] {
        if let Some(factor) = named_factor(slot) {
            if !held.iter().any(|h| h.factor == factor) {
                return Err(format!(
                    "{} is not an active sign-in path of this account",
                    slot.as_string()
                ));
            }
        }
    }
    let policy = FactorPolicy {
        account_id: String::new(),
        slot_a: slot_a.clone(),
        slot_b: slot_b.clone(),
        updated_at: 0,
    };
    let completes = held
        .iter()
        .filter(|first| matches!(first.factor, Factor::Provider { .. }))
        .any(|first| {
            held.iter().any(|second| {
                if second.factor.key() == first.factor.key() {
                    return false;
                }
                if let (Some(bound), Factor::Provider { provider, .. }) =
                    (&second.bound_provider, &first.factor)
                {
                    if bound != provider {
                        return false;
                    }
                }
                evaluate(&policy, &[first.factor.clone(), second.factor.clone()])
                    == Evaluation::Complete
            })
        });
    if completes {
        Ok(())
    } else {
        Err(
            "no sign-in this account can make today completes this policy: it needs a provider \
             sign-in for the first step and a distinct path the account holds for the second"
                .to_string(),
        )
    }
}

/// Whether a session's own sign-in satisfied `policy`: both slots
/// filled by distinct factors.
pub fn session_satisfies(policy: &FactorPolicy, session: &crate::session::Session) -> bool {
    evaluate(policy, &session.factors) == Evaluation::Complete
}

// ----------------------------------------------------------------
// The evaluation gate in front of token issuance, and the passkey
// second step (#13974, slice 1).
//
// Every path that would mint an authorization code — the local
// door (`/authorize`), a federated door's callback, and the
// passkey second step below — hands its verified factor to
// [`complete_sign_in`] instead of issuing directly. An account
// with no policy keeps today's single-factor behaviour. An account
// with a policy gets a code (and an account session) only once two
// distinct factors fill its two slots; after the first, the
// sign-in parks and the user is offered the paths that can fill
// the other slot. A parked sign-in carries no session cookie.
// ----------------------------------------------------------------

/// The audit endpoint for the passkey second step.
const PASSKEY_STEP_ENDPOINT: &str = "factor/passkey";
/// The actor stamped into the passkey history for assertions
/// presented as a second factor.
const PASSKEY_STEP_ACTOR: &str = "factor-step";

/// A verified factor arriving at the gate.
pub(crate) struct SignIn<'a> {
    /// The relying party's request this sign-in answers.
    pub continuation: Continuation,
    pub account_id: &'a str,
    pub factor: Factor,
    /// The provider audit/session key for this factor
    /// (`<provider>:<subject>` or `passkey:<credential-id>`).
    pub identity_key: &'a str,
    pub audit_endpoint: &'a str,
    /// The handle of a parked first factor, when this is the second.
    pub factor_pending: Option<&'a str>,
}

/// Issue the code for a completed sign-in and redirect to the
/// relying party, establishing the account session as before.
fn finish(
    flow: &FlowState,
    c: &Continuation,
    account_id: &str,
    identity_key: &str,
    audit_endpoint: &str,
    satisfied: Vec<Factor>,
) -> Response {
    let code = match issue_code(
        flow,
        &c.client_id,
        &c.redirect_uri,
        &c.code_challenge,
        account_id,
        identity_key,
        c.nonce.as_deref(),
        &c.scope,
        audit_endpoint,
    ) {
        Ok(code) => code,
        Err(resp) => return resp,
    };
    let mut location = format!("{}?code={code}", c.redirect_uri);
    if let Some(state) = &c.rp_state {
        location.push_str(&format!("&state={state}"));
    }
    let response = (StatusCode::FOUND, [(header::LOCATION, location)]).into_response();
    with_session_cookie(
        response,
        flow.establish_session_cookie(identity_key, account_id, satisfied),
    )
}

/// The account's policy, failing closed: a store that cannot be
/// read (or was never opened) denies rather than skipping the
/// second factor.
fn policy_for(flow: &FlowState, account_id: &str) -> Result<Option<FactorPolicy>, String> {
    match &flow.factor_policies {
        Some(store) => store.policy(account_id),
        None => Err("factor policy store unavailable".to_string()),
    }
}

/// The gate. See the section comment above.
pub(crate) fn complete_sign_in(flow: &FlowState, s: SignIn<'_>) -> Response {
    let client_id = s.continuation.client_id.clone();
    let pending_handle = s.factor_pending.filter(|h| !h.is_empty());

    if let Some(handle) = pending_handle {
        // Second factor: the parked first factor is used up here,
        // whatever the outcome, so a handle never resolves twice.
        let Some(pending) = flow.pending_auth.take(handle) else {
            return denied(
                flow,
                s.audit_endpoint,
                "factor_pending_unknown",
                &client_id,
                s.identity_key,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "unknown, expired or already-used second-factor handle",
            );
        };
        if pending.account_id != s.account_id {
            return denied(
                flow,
                s.audit_endpoint,
                "factor_account_mismatch",
                &client_id,
                s.identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "the second factor belongs to a different account",
            );
        }
        if pending.continuation.client_id != s.continuation.client_id
            || pending.continuation.redirect_uri != s.continuation.redirect_uri
            || pending.continuation.code_challenge != s.continuation.code_challenge
        {
            return denied(
                flow,
                s.audit_endpoint,
                "factor_flow_mismatch",
                &client_id,
                s.identity_key,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "the second factor was presented for a different sign-in",
            );
        }
        // The policy is read again: what counts is the policy as it
        // stands when the second factor arrives.
        let policy = match policy_for(flow, s.account_id) {
            Ok(Some(p)) => p,
            Ok(None) => {
                // Cleared between the steps: this factor alone is a
                // complete single-factor sign-in.
                return finish(
                    flow,
                    &pending.continuation,
                    s.account_id,
                    s.identity_key,
                    s.audit_endpoint,
                    vec![s.factor.clone()],
                );
            }
            Err(_) => {
                return denied(
                    flow,
                    s.audit_endpoint,
                    "factor_policy_unavailable",
                    &client_id,
                    s.identity_key,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "factor policy could not be read",
                );
            }
        };
        return match evaluate(&policy, &[pending.first.clone(), s.factor.clone()]) {
            Evaluation::Complete => {
                if flow
                    .audit
                    .record(
                        s.audit_endpoint,
                        "allowed",
                        "factor_second_satisfied",
                        &client_id,
                        s.identity_key,
                    )
                    .is_err()
                {
                    return err_json(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "server_error",
                        "audit write failed",
                    );
                }
                // The code and session carry the path the sign-in
                // started on; the second factor is in the audit.
                finish(
                    flow,
                    &pending.continuation,
                    s.account_id,
                    &pending.first_identity_key,
                    s.audit_endpoint,
                    vec![pending.first.clone(), s.factor.clone()],
                )
            }
            Evaluation::Denied { reason } => denied(
                flow,
                s.audit_endpoint,
                reason,
                &client_id,
                s.identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "the factors presented do not satisfy the account's sign-in policy",
            ),
            Evaluation::NeedSecond { .. } => denied(
                flow,
                s.audit_endpoint,
                "factor_pair_not_in_policy",
                &client_id,
                s.identity_key,
                StatusCode::FORBIDDEN,
                "access_denied",
                "the factors presented do not satisfy the account's sign-in policy",
            ),
        };
    }

    // First (or only) factor.
    let policy = match policy_for(flow, s.account_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            return finish(
                flow,
                &s.continuation,
                s.account_id,
                s.identity_key,
                s.audit_endpoint,
                vec![s.factor.clone()],
            );
        }
        Err(_) => {
            return denied(
                flow,
                s.audit_endpoint,
                "factor_policy_unavailable",
                &client_id,
                s.identity_key,
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "factor policy could not be read",
            );
        }
    };
    match evaluate(&policy, std::slice::from_ref(&s.factor)) {
        Evaluation::NeedSecond { filled } => {
            let remaining = policy.other(filled).clone();
            let record = PendingAuth {
                account_id: s.account_id.to_string(),
                first: s.factor.clone(),
                first_identity_key: s.identity_key.to_string(),
                filled,
                continuation: s.continuation.clone(),
                expires_at: 0,
            };
            let Some(handle) = flow.pending_auth.park(record) else {
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "pending sign-in store unavailable",
                );
            };
            if flow
                .audit
                .record(
                    s.audit_endpoint,
                    "challenge",
                    "factor_step_satisfied",
                    &client_id,
                    s.identity_key,
                )
                .is_err()
            {
                // Fail closed: drop the parked sign-in.
                let _ = flow.pending_auth.take(&handle);
                return err_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "audit write failed",
                );
            }
            crate::flow::second_factor_page(flow, &s.continuation, &handle, &remaining)
                .into_response()
        }
        // One factor never completes a two-slot policy; treat a
        // `Complete` here as the denial it would be.
        Evaluation::Complete => denied(
            flow,
            s.audit_endpoint,
            "factor_not_in_policy",
            &client_id,
            s.identity_key,
            StatusCode::FORBIDDEN,
            "access_denied",
            "this sign-in path is not part of the account's sign-in policy",
        ),
        Evaluation::Denied { reason } => denied(
            flow,
            s.audit_endpoint,
            reason,
            &client_id,
            s.identity_key,
            StatusCode::FORBIDDEN,
            "access_denied",
            "this sign-in path is not part of the account's sign-in policy",
        ),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct PasskeyStepBeginParams {
    pub factor_pending: Option<String>,
}

/// The parked sign-in a passkey step is for, when the slot it
/// still needs can be filled by a passkey.
fn pending_for_passkey(flow: &FlowState, handle: &str) -> Option<PendingAuth> {
    let pending = flow.pending_auth.peek(handle)?;
    let policy = policy_for(flow, &pending.account_id).ok()??;
    policy.other(pending.filled).is_passkey().then_some(pending)
}

/// `POST /factor/passkey/begin`: start a passkey assertion for the
/// account a parked sign-in belongs to. The account is taken from
/// the parked record, never from the request.
pub async fn passkey_step_begin(
    State(st): State<crate::AppState>,
    axum::Form(p): axum::Form<PasskeyStepBeginParams>,
) -> Response {
    let Some(flow) = st.flow.as_deref() else {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "authorization flow is not configured on this provider instance",
        );
    };
    let handle = p.factor_pending.unwrap_or_default();
    let Some(pending) = pending_for_passkey(flow, &handle) else {
        return denied(
            flow,
            PASSKEY_STEP_ENDPOINT,
            "factor_pending_unknown",
            "",
            "",
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "no parked sign-in waiting for a passkey",
        );
    };
    let client_id = pending.continuation.client_id.clone();
    if !flow.rate_limiter.allow(
        "passkey-login",
        &pending.account_id,
        crate::session::SESSION_ESTABLISH_LIMIT,
        crate::session::SESSION_ESTABLISH_WINDOW_SECS,
    ) {
        return denied(
            flow,
            PASSKEY_STEP_ENDPOINT,
            "rate_limited",
            &client_id,
            &pending.account_id,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many passkey attempts; try again shortly",
        );
    }
    let (rcr, state) = match flow.passkeys.begin_authentication(&pending.account_id) {
        Ok(pair) => pair,
        Err(_) => {
            return denied(
                flow,
                PASSKEY_STEP_ENDPOINT,
                "no_active_passkey",
                &client_id,
                &pending.account_id,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "a passkey step cannot be started for this sign-in",
            );
        }
    };
    let ceremony = random_b64url(32);
    match flow.pending_passkey_authentications.lock() {
        Ok(mut map) => {
            map.insert(ceremony.clone(), state);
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
            PASSKEY_STEP_ENDPOINT,
            "challenge",
            "factor_passkey_begun",
            &client_id,
            &pending.account_id,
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
        "handle": ceremony,
        "request_challenge": rcr,
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct PasskeyStepFinishParams {
    pub factor_pending: Option<String>,
    /// The ceremony handle `begin` returned.
    pub handle: Option<String>,
    /// The authenticator's `PublicKeyCredential`, as a JSON string.
    pub credential: Option<String>,
}

/// `POST /factor/passkey/finish`: verify the assertion and hand it
/// to the gate as the second factor.
pub async fn passkey_step_finish(
    State(st): State<crate::AppState>,
    axum::Form(p): axum::Form<PasskeyStepFinishParams>,
) -> Response {
    let Some(flow) = st.flow.as_deref() else {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "authorization flow is not configured on this provider instance",
        );
    };
    let pending_handle = p.factor_pending.clone().unwrap_or_default();
    let Some(pending) = pending_for_passkey(flow, &pending_handle) else {
        return denied(
            flow,
            PASSKEY_STEP_ENDPOINT,
            "factor_pending_unknown",
            "",
            "",
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "no parked sign-in waiting for a passkey",
        );
    };
    let client_id = pending.continuation.client_id.clone();
    let ceremony = p.handle.clone().unwrap_or_default();
    let state = match flow.pending_passkey_authentications.lock() {
        Ok(mut map) => map.remove(&ceremony),
        Err(_) => None,
    };
    let Some(state) = state else {
        return denied(
            flow,
            PASSKEY_STEP_ENDPOINT,
            "unknown_authentication_handle",
            &client_id,
            &pending.account_id,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "unknown or already-used authentication handle",
        );
    };
    let response: webauthn_rs::prelude::PublicKeyCredential =
        match serde_json::from_str(p.credential.as_deref().unwrap_or("")) {
            Ok(r) => r,
            Err(_) => {
                return denied(
                    flow,
                    PASSKEY_STEP_ENDPOINT,
                    "malformed_credential",
                    &client_id,
                    &pending.account_id,
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "credential is not an authentication response",
                );
            }
        };
    let row = match flow
        .passkeys
        .finish_authentication(&state, &response, PASSKEY_STEP_ACTOR)
    {
        Ok(row) => row,
        Err(_) => {
            return denied(
                flow,
                PASSKEY_STEP_ENDPOINT,
                "passkey_step_failed",
                &client_id,
                &pending.account_id,
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "passkey assertion was not accepted",
            );
        }
    };
    // A path-bound passkey (#13973 §5.3) only ever speaks for its
    // attached provider: as a second factor it serves a sign-in
    // that started on that provider, and nothing else.
    if row.binding == crate::passkeys::BINDING_PATH {
        let first_provider = match &pending.first {
            Factor::Provider { provider, .. } => Some(provider.as_str()),
            Factor::Passkey { .. } => None,
        };
        if row.bound_provider.as_deref() != first_provider || first_provider.is_none() {
            // Use the parked sign-in up, as any refused second step does.
            let _ = flow.pending_auth.take(&pending_handle);
            return denied(
                flow,
                PASSKEY_STEP_ENDPOINT,
                "passkey_path_mismatch",
                &client_id,
                &pending.account_id,
                StatusCode::FORBIDDEN,
                "access_denied",
                "this passkey is bound to a different sign-in path",
            );
        }
    }
    let identity_key = format!("passkey:{}", row.credential_id);
    complete_sign_in(
        flow,
        SignIn {
            continuation: pending.continuation.clone(),
            account_id: &row.account_id,
            factor: Factor::passkey(&row.credential_id),
            identity_key: &identity_key,
            audit_endpoint: PASSKEY_STEP_ENDPOINT,
            factor_pending: Some(&pending_handle),
        },
    )
}

// ----------------------------------------------------------------
// The self-configuration surface (#13974, slice 2).
//
// On the account-session discipline of `account.rs`: no session is
// a denial and is audited, and every attempt is rate-limited per
// account before any store work. Enabling needs any account
// session. While a policy is active, changing or clearing it needs
// a session whose sign-in satisfied that policy (see
// [`session_satisfies`]); a session established before the policy
// existed, or by one factor alone, cannot alter it.
// ----------------------------------------------------------------

/// The actor stamped into the factor-policy history for changes made
/// from the account surface.
const SELF_CONFIG_ACTOR: &str = "established-session";
const FACTORS_ENDPOINT: &str = "account/factors";

/// The sign-in paths `account_id` holds: its active provider
/// identities, then its active passkeys.
fn held_paths(
    flow: &FlowState,
    account_id: &str,
) -> Result<(Vec<HeldPath>, Vec<crate::passkeys::PasskeyRow>), String> {
    let mut held: Vec<HeldPath> = flow
        .identities
        .active_for_account(account_id)?
        .into_iter()
        .map(|row| HeldPath::provider(&row.provider, &row.subject))
        .collect();
    let passkeys: Vec<_> = flow
        .passkeys
        .store()
        .list_for_account(account_id)?
        .into_iter()
        .filter(|row| row.status == crate::passkeys::STATUS_ACTIVE)
        .collect();
    for row in &passkeys {
        let bound = (row.binding == crate::passkeys::BINDING_PATH)
            .then_some(row.bound_provider.as_deref())
            .flatten();
        held.push(HeldPath::passkey(&row.credential_id, bound));
    }
    Ok((held, passkeys))
}

fn policy_json(policy: &FactorPolicy) -> serde_json::Value {
    serde_json::json!({
        "slot_a": policy.slot_a.as_string(),
        "slot_b": policy.slot_b.as_string(),
        "updated_at": policy.updated_at,
    })
}

fn server_error(description: &str) -> Response {
    err_json(
        StatusCode::INTERNAL_SERVER_ERROR,
        "server_error",
        description,
    )
}

fn audit_allowed(
    flow: &FlowState,
    session: &crate::session::Session,
    reason: &str,
) -> Result<(), Response> {
    flow.audit
        .record(
            FACTORS_ENDPOINT,
            "allowed",
            reason,
            "",
            &session.identity_key,
        )
        .map_err(|_| server_error("audit write failed"))
}

/// Session, rate limit and store, in that order, for every act.
fn surface<'a>(
    st: &'a crate::AppState,
    headers: &axum::http::HeaderMap,
) -> Result<
    (
        &'a FlowState,
        crate::session::Session,
        &'a FactorPolicyStore,
    ),
    Response,
> {
    let flow = crate::account::flow_or_503(st)?;
    let session = crate::account::require_session(flow, headers)?;
    crate::account::rate_limit(flow, &session)?;
    let store = flow
        .factor_policies
        .as_deref()
        .ok_or_else(|| server_error("factor policy store unavailable"))?;
    Ok((flow, session, store))
}

/// While a policy is active, only a session that satisfied it may
/// change or clear it.
fn require_full_session(
    flow: &FlowState,
    session: &crate::session::Session,
    current: Option<&FactorPolicy>,
) -> Result<(), Response> {
    match current {
        Some(policy) if !session_satisfies(policy, session) => Err(denied(
            flow,
            FACTORS_ENDPOINT,
            "factor_change_requires_full_session",
            "",
            &session.identity_key,
            StatusCode::FORBIDDEN,
            "access_denied",
            "changing an active two-factor policy needs a session signed in with both of its factors",
        )),
        _ => Ok(()),
    }
}

/// `GET /account/factors`: the account's policy (or `null` when it
/// signs in single-factor), whether this session satisfied it, the
/// sign-in paths a policy can name, and the policy history.
pub async fn factors_get(
    State(st): State<crate::AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    let (flow, session, store) = match surface(&st, &headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let Ok(policy) = store.policy(&session.account_id) else {
        return server_error("factor policy could not be read");
    };
    let Ok((held, passkeys)) = held_paths(flow, &session.account_id) else {
        return server_error("sign-in paths could not be read");
    };
    let Ok(history) = store.history(&session.account_id) else {
        return server_error("factor policy history could not be read");
    };
    if let Err(resp) = audit_allowed(flow, &session, "factor_policy_listed") {
        return resp;
    }
    let paths: Vec<_> = held
        .iter()
        .map(|h| match &h.factor {
            Factor::Provider { .. } => serde_json::json!({
                "ref": h.factor.key(),
                "kind": "provider",
            }),
            Factor::Passkey { credential_id } => {
                let name = passkeys
                    .iter()
                    .find(|row| &row.credential_id == credential_id)
                    .map(|row| row.name.clone());
                serde_json::json!({
                    "ref": h.factor.key(),
                    "kind": "passkey",
                    "name": name,
                    "bound_provider": h.bound_provider,
                })
            }
        })
        .collect();
    Json(serde_json::json!({
        "account_id": session.account_id,
        "policy": policy.as_ref().map(policy_json),
        "session_satisfies_policy": policy.as_ref().map(|p| session_satisfies(p, &session)),
        "paths": paths,
        "history": history.iter().map(|e| serde_json::json!({
            "ts_unix": e.ts_unix,
            "event": e.event,
            "slot_a": e.slot_a,
            "slot_b": e.slot_b,
            "actor": e.actor,
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct FactorPolicySetParams {
    pub slot_a: Option<String>,
    pub slot_b: Option<String>,
}

/// `POST /account/factors/set`: enable two-factor, or change the
/// pair. Takes effect on the account's next sign-in.
pub async fn factors_set(
    State(st): State<crate::AppState>,
    headers: axum::http::HeaderMap,
    axum::Form(p): axum::Form<FactorPolicySetParams>,
) -> Response {
    let (flow, session, store) = match surface(&st, &headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let parsed = (
        FactorRef::parse(p.slot_a.as_deref().unwrap_or("")),
        FactorRef::parse(p.slot_b.as_deref().unwrap_or("")),
    );
    let (slot_a, slot_b) = match parsed {
        (Ok(a), Ok(b)) => (a, b),
        _ => {
            return denied(
                flow,
                FACTORS_ENDPOINT,
                "factor_ref_invalid",
                "",
                &session.identity_key,
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "slot_a and slot_b must each be a factor reference",
            );
        }
    };
    let Ok(current) = store.policy(&session.account_id) else {
        return server_error("factor policy could not be read");
    };
    if let Err(resp) = require_full_session(flow, &session, current.as_ref()) {
        return resp;
    }
    let Ok((held, _)) = held_paths(flow, &session.account_id) else {
        return server_error("sign-in paths could not be read");
    };
    if let Err(reason) = check_satisfiable(&slot_a, &slot_b, &held) {
        return denied(
            flow,
            FACTORS_ENDPOINT,
            "factor_policy_unsatisfiable",
            "",
            &session.identity_key,
            StatusCode::BAD_REQUEST,
            "invalid_request",
            &reason,
        );
    }
    let event = match store.set_policy(&session.account_id, &slot_a, &slot_b, SELF_CONFIG_ACTOR) {
        Ok(event) => event,
        Err(_) => return server_error("factor policy write failed"),
    };
    if let Err(resp) = audit_allowed(flow, &session, event) {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "event": event,
        "policy": {
            "slot_a": slot_a.as_string(),
            "slot_b": slot_b.as_string(),
        },
        "effective": "next_sign_in",
    }))
    .into_response()
}

/// `POST /account/factors/clear`: back to single-factor sign-in.
pub async fn factors_clear(
    State(st): State<crate::AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    let (flow, session, store) = match surface(&st, &headers) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let Ok(current) = store.policy(&session.account_id) else {
        return server_error("factor policy could not be read");
    };
    if let Err(resp) = require_full_session(flow, &session, current.as_ref()) {
        return resp;
    }
    let cleared = match store.clear_policy(&session.account_id, SELF_CONFIG_ACTOR) {
        Ok(cleared) => cleared,
        Err(_) => return server_error("factor policy write failed"),
    };
    let reason = if cleared {
        EVENT_CLEAR
    } else {
        "factor_policy_clear_noop"
    };
    if let Err(resp) = audit_allowed(flow, &session, reason) {
        return resp;
    }
    Json(serde_json::json!({
        "account_id": session.account_id,
        "cleared": cleared,
        "effective": "next_sign_in",
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(a: &str, b: &str) -> FactorPolicy {
        FactorPolicy {
            account_id: "acct".into(),
            slot_a: FactorRef::parse(a).unwrap(),
            slot_b: FactorRef::parse(b).unwrap(),
            updated_at: 0,
        }
    }

    #[test]
    fn references_round_trip_and_refuse_garbage() {
        for s in [
            "provider:google:sub-1",
            "provider:github:12:34",
            "passkey:abc_DEF-1",
            "any-passkey",
            "any-other-provider",
        ] {
            assert_eq!(FactorRef::parse(s).unwrap().as_string(), s);
        }
        for bad in ["", "any", "provider:google", "provider::x", "passkey:", "*"] {
            assert!(FactorRef::parse(bad).is_err(), "{bad} must not parse");
        }
    }

    #[test]
    fn one_factor_fills_a_slot_or_is_denied() {
        let p = policy("provider:google:g1", "any-passkey");
        assert_eq!(
            evaluate(&p, &[Factor::provider("google", "g1")]),
            Evaluation::NeedSecond { filled: Slot::A }
        );
        assert_eq!(
            evaluate(&p, &[Factor::passkey("k1")]),
            Evaluation::NeedSecond { filled: Slot::B }
        );
        assert!(matches!(
            evaluate(&p, &[Factor::provider("github", "h1")]),
            Evaluation::Denied { .. }
        ));
    }

    #[test]
    fn same_path_twice_never_completes() {
        let p = policy("any-passkey", "any-passkey");
        let k = Factor::passkey("k1");
        assert_eq!(
            evaluate(&p, &[k.clone(), k]),
            Evaluation::Denied {
                reason: "factor_repeated"
            }
        );
        let p = policy("any-other-provider", "any-other-provider");
        let g = Factor::provider("google", "g1");
        assert!(matches!(
            evaluate(&p, &[g.clone(), g]),
            Evaluation::Denied { .. }
        ));
    }

    #[test]
    fn identical_specific_slots_are_refused_at_set_time() {
        let a = FactorRef::parse("passkey:k1").unwrap();
        assert!(validate_slots(&a, &a).is_err());
        let g = FactorRef::parse("provider:google:g1").unwrap();
        assert!(validate_slots(&g, &g).is_err());
        assert!(validate_slots(&FactorRef::AnyPasskey, &FactorRef::AnyPasskey).is_ok());
    }

    #[test]
    fn two_providers_must_be_different_providers() {
        let p = policy("any-other-provider", "any-other-provider");
        assert_eq!(
            evaluate(
                &p,
                &[
                    Factor::provider("google", "g1"),
                    Factor::provider("github", "h1")
                ]
            ),
            Evaluation::Complete
        );
        // Two identities at the same provider are not two SSOs.
        assert!(matches!(
            evaluate(
                &p,
                &[
                    Factor::provider("google", "g1"),
                    Factor::provider("google", "g2")
                ]
            ),
            Evaluation::Denied { .. }
        ));
    }

    #[test]
    fn store_set_change_clear_with_history() {
        let store = FactorPolicyStore::open(None).unwrap();
        assert_eq!(store.policy("acct").unwrap(), None);
        let a = FactorRef::parse("provider:google:g1").unwrap();
        assert_eq!(
            store
                .set_policy("acct", &a, &FactorRef::AnyPasskey, "test")
                .unwrap(),
            EVENT_SET
        );
        assert_eq!(
            store
                .set_policy("acct", &a, &FactorRef::AnyOtherProvider, "test")
                .unwrap(),
            EVENT_CHANGE
        );
        let p = store.policy("acct").unwrap().unwrap();
        assert_eq!(p.slot_b, FactorRef::AnyOtherProvider);
        assert!(store.clear_policy("acct", "test").unwrap());
        assert!(!store.clear_policy("acct", "test").unwrap());
        assert_eq!(store.policy("acct").unwrap(), None);
        let events: Vec<_> = store
            .history("acct")
            .unwrap()
            .into_iter()
            .map(|e| e.event)
            .collect();
        assert_eq!(events, [EVENT_SET, EVENT_CHANGE, EVENT_CLEAR]);
        // The history is append-only.
        let conn = store.conn.lock().unwrap();
        assert!(
            conn.execute("DELETE FROM factor_policy_events", [])
                .is_err()
        );
        assert!(
            conn.execute("UPDATE factor_policy_events SET actor = 'x'", [])
                .is_err()
        );
    }

    #[test]
    fn pending_records_are_single_use_and_expire() {
        let store = PendingAuthStore::new();
        let record = PendingAuth {
            account_id: "acct".into(),
            first: Factor::passkey("k1"),
            first_identity_key: "passkey:k1".into(),
            filled: Slot::A,
            continuation: Continuation {
                client_id: "c".into(),
                redirect_uri: "https://rp/cb".into(),
                code_challenge: "x".into(),
                nonce: None,
                scope: "openid".into(),
                rp_state: None,
            },
            expires_at: 0,
        };
        let h = store.park(record.clone()).unwrap();
        assert!(store.peek(&h).is_some());
        assert!(store.take(&h).is_some());
        assert!(store.take(&h).is_none());
        let expired = PendingAuth {
            expires_at: now_unix() - 1,
            ..record
        };
        let h = store.park(expired).unwrap();
        assert!(store.peek(&h).is_none());
        assert!(store.take(&h).is_none());
    }

    fn r(s: &str) -> FactorRef {
        FactorRef::parse(s).unwrap()
    }

    #[test]
    fn a_policy_must_name_held_paths() {
        let held = [
            HeldPath::provider("google", "g1"),
            HeldPath::passkey("k1", None),
        ];
        assert!(check_satisfiable(&r("provider:google:g1"), &r("any-passkey"), &held).is_ok());
        assert!(check_satisfiable(&r("provider:google:g1"), &r("passkey:k1"), &held).is_ok());
        // A path the account does not hold.
        assert!(check_satisfiable(&r("provider:github:h1"), &r("any-passkey"), &held).is_err());
        assert!(check_satisfiable(&r("provider:google:g1"), &r("passkey:k2"), &held).is_err());
    }

    #[test]
    fn a_policy_must_be_completable_by_two_distinct_held_paths() {
        // One provider, no passkey: nothing can fill a passkey slot.
        let held = [HeldPath::provider("google", "g1")];
        assert!(check_satisfiable(&r("provider:google:g1"), &r("any-passkey"), &held).is_err());
        // Two identities at one provider are not two SSOs.
        let held = [
            HeldPath::provider("google", "g1"),
            HeldPath::provider("google", "g2"),
        ];
        assert!(
            check_satisfiable(&r("any-other-provider"), &r("any-other-provider"), &held).is_err()
        );
        let held = [
            HeldPath::provider("google", "g1"),
            HeldPath::provider("github", "h1"),
        ];
        assert!(
            check_satisfiable(&r("any-other-provider"), &r("any-other-provider"), &held).is_ok()
        );
    }

    #[test]
    fn passkey_pairs_need_a_provider_first_step_today() {
        // Two passkeys and no provider identity: no sign-in can start.
        let held = [HeldPath::passkey("k1", None), HeldPath::passkey("k2", None)];
        assert!(check_satisfiable(&r("any-passkey"), &r("any-passkey"), &held).is_err());
        // A path-bound passkey serves only its own provider's sign-in.
        let held = [
            HeldPath::provider("google", "g1"),
            HeldPath::passkey("k1", Some("github")),
        ];
        assert!(check_satisfiable(&r("provider:google:g1"), &r("any-passkey"), &held).is_err());
        let held = [
            HeldPath::provider("google", "g1"),
            HeldPath::passkey("k1", Some("google")),
        ];
        assert!(check_satisfiable(&r("provider:google:g1"), &r("any-passkey"), &held).is_ok());
    }

    #[test]
    fn only_a_session_that_satisfied_the_policy_satisfies_it() {
        let p = policy("provider:google:g1", "any-passkey");
        let session = |factors: Vec<Factor>| crate::session::Session {
            account_id: "acct".into(),
            identity_key: "google:g1".into(),
            expires_at: i64::MAX,
            factors,
        };
        assert!(session_satisfies(
            &p,
            &session(vec![
                Factor::provider("google", "g1"),
                Factor::passkey("k1")
            ])
        ));
        assert!(!session_satisfies(
            &p,
            &session(vec![Factor::provider("google", "g1")])
        ));
        assert!(!session_satisfies(&p, &session(vec![])));
    }
}
