//! The production currency gateway service (#5522 slice of design
//! #2043 phase 3; successor tracking on #10070 item 1).
//!
//! [`gateway_poc::GatewayPoc`] composed the control plane once, as
//! a proof of concept, and its write-up named exactly what a
//! production composition still owed:
//!
//! - **Item 13 — durable idempotency.** The PoC's receipt store is
//!   an in-process map keyed by (device, op, client request id);
//!   the write-up's own production answer is "a durable store
//!   keyed by the idempotency ID itself". That store is this
//!   module's [`IntentStore`]: every mutating request the gateway
//!   accepts becomes a [`GatewayIntent`] under its §4.3
//!   idempotency ID, and a retry — in this process or after a
//!   restart — is answered from the record, never re-executed
//!   blind.
//! - **Write-ahead execution (invariant 6).** For the value ops
//!   (`issue`, `transfer`) the intent is persisted in
//!   [`IntentState::Recorded`] state, carrying the exact
//!   pre-generated ledger transfer (whose ID is the idempotency
//!   ID, §4.3 step 2), *before* the transfer is submitted. A crash
//!   therefore leaves a record recovery can finish without
//!   minting new IDs: if the transfer is on the ledger, the intent
//!   finalizes as posted; if it is not, the stored transfer is
//!   resubmitted under the same ID, which the cluster dedups.
//! - **Item 5, partially — restart-safe service state.** The
//!   PoC's issued-supply counters and minter set live in service
//!   memory and recount from zero after a restart. Here they are
//!   rebuilt at [`GatewayService::open`] from the durable intent
//!   log (posted issues re-sum supply; posted grants re-form the
//!   minter set), while the supplied registry store is replayed
//!   when empty or checked against the intent-derived snapshot
//!   before reuse. Currency key
//!   bindings recorded through
//!   [`GatewayService::record_definition`] are persisted too.
//!   Posted grant intents are replayed into the rebuilt registry,
//!   and the minter set is then read back from the registry's
//!   store ([`Registry::minters`], #10070 item 1), so the store,
//!   not a second copy kept beside it, answers who may mint.
//! - **Two-way reconciliation (invariant 7).**
//!   [`GatewayService::reconcile_intents`] joins the intent log
//!   against the ledger in both directions: every posted intent
//!   must name a ledger transfer that is present and identical,
//!   and every ledger transfer stamped with a graph object this
//!   gateway recorded must belong to an intent. Mismatches are
//!   [`IntentFinding`]s appended to the store's durable findings
//!   log — never silently dropped, never repaired by the check
//!   itself. This is the intent-level join; the F4 supply audit
//!   and graph-linkage job ([`super::reconcile`]) remains the
//!   ledger↔graph checker and is exposed unchanged as
//!   [`GatewayService::audit`].
//!
//! **Single logical writer (design §4.5).** All mutation runs
//! through this one object's `&mut self` pipeline; exactly one
//! service instance may own a given ledger backend and intent
//! store at a time. Leader election / hot standby is a deployment
//! property above this type, but the type is the seam it guards:
//! there is no second write path around it.
//!
//! **Scope, stated plainly.** The service executes the op
//! set the PoC proved — `register_currency`, `grant_minter`,
//! `issue`, `transfer` — plus the lifecycle ops `freeze` and
//! `sunset` (#13342, next bullet) and `convert` (#14393, the
//! [`convert`] submodule: a verified or quoted conversion
//! executed as one linked transfer chain under the same
//! write-ahead, idempotency and reconciliation rules, through
//! [`GatewayService::handle_convert`] because the request must
//! present the rate authorisation it relies on);
//! `balance`/`history` are reads and stay off
//! the write pipeline (see
//! [`GatewayService::holder_balance`]). Abuse controls (design
//! §4.3 step 6) and graph chain-continuity validation remain as
//! absent as the PoC left them (its write-up items 10–11).
//!
//! - **Lifecycle ops (#13342).** `freeze`/`sunset` execute
//!   through the registry's status-transition write and are
//!   recorded as posted intents like registration and grants:
//!   no ledger transfer exists to write ahead of, and the
//!   transition itself is idempotent, so a retry whose intent
//!   finalize was lost re-executes harmlessly and is answered
//!   with the receipt it should have had. [`GatewayService::open`]
//!   replays posted freeze/sunset intents over the rebuilt
//!   registry records, so a status survives restart. Which
//!   layer refuses what: F3 authorization refuses the value
//!   ops (`issue`, `transfer`, `convert`, `grant_minter`) on a
//!   non-active currency with `InactiveCurrency` — the view's
//!   `active` flag is the registry record's status, so a
//!   transition lands in authorization the moment it lands in
//!   the registry; lifecycle ops are authorized on existence
//!   plus issuer only (sunset must stay reachable from
//!   frozen); the registry owns transition legality —
//!   issuer-only there too, repeats idempotent, sunset
//!   terminal ([`RegistryError::InvalidTransition`]). A posted
//!   transition the rebuilt registry refuses at replay — the
//!   intent names a currency no register intent rebuilt, or the
//!   move is no longer legal — does not abort the boot (#13620):
//!   the refusal is appended to the durable findings log as
//!   [`IntentFinding::LifecycleReplayRefused`] and replay
//!   continues, so one dangling intent cannot brick restart for
//!   every healthy currency.
//!
//! **Idempotency-key discipline.** The idempotency ID is a hash
//! of (account, op, client request id). A client that reuses a
//! client request id for a *different* request gets the original
//! request's recorded outcome back; that is what an idempotency
//! key means, and it is the caller's side of the contract.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use id_currency_registry::{
    AccountKind, CurrencyRegistrySnapshot, CurrencyStatus, Factory, FactoryError, InMemoryStore,
    IssuerGrant, RegisterAccount, RegisterCurrency as RegistryRegister, Registry, RegistryError,
    Store, StoreError, SupplyPolicy,
};
use serde::{Deserialize, Serialize};

use crate::chain::{ChainError, Event};
mod anchored;
mod convert;

pub use anchored::{AnchoredRefusal, GatewayAnchoredFinding, GatewayAnchoredReport};
pub use convert::{
    ConversionLegRef, ConversionLegRole, ConversionOutcome, ConversionPresentation,
    ConversionReceipt, ConversionRecord, ConversionResponse, GatewayConversionControl,
};

use crate::currency::conversion::{ConversionVerifier, FailedPreSubmit};
use crate::currency::gateway::{
    Authorized, CurrencyOp, DeviceResolver, FixedDevices, GatewayError, GrantMinter, Issue,
    RegisterCurrency, Transfer, authorize, idempotency_id, verify_envelope,
};
use crate::currency::gateway_poc::{
    BackendCluster, GraphLog, PocError, Receipt, RegistryView, SignedReceipt, check_event,
    mint_currency_id, sign_receipt_with,
};
use crate::currency::graph::{
    BodyError, CurrencyBinding, CurrencyDefinition, CurrencyId, TokenError, TokenIssue,
    TokenTransfer,
};
use crate::currency_poc::ledger::{LedgerBackend, Transfer as LedgerTransfer, TransferError};
use crate::directory_auth::{ReplayGuard, Signed};
use crate::hosted_binding::hex_encode;

/// Postgres-backed registry store, enabled by the explicit
/// `currency-registry-postgres` feature on `id`.
#[cfg(feature = "currency-registry-postgres")]
pub use id_currency_registry::PostgresStore;

/// Everything that can refuse a gateway-service request or one of
/// its store operations, typed so a caller can tell a forged
/// envelope from a registry refusal from the cluster's verdict
/// from a durability failure.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The F3 pipeline refused the request (envelope, window,
    /// replay, or a §4.2 authorization check).
    #[error(transparent)]
    Gateway(#[from] GatewayError),
    /// The F1 registry refused (duplicate id or symbol, unknown
    /// currency, non-issuer grant).
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The durable registry rows do not match the gateway's posted
    /// register/grant/status intents. Startup refuses rather than
    /// overwriting either source or serving divergent state.
    #[error("durable registry and gateway intent log disagree: {0}")]
    RegistryMismatch(String),
    /// The F2 factory could not reach the cluster.
    #[error(transparent)]
    Factory(#[from] FactoryError),
    /// The cluster's verdict on the submitted transfer, verbatim.
    #[error("cluster refused the transfer: {0:?}")]
    Cluster(TransferError),
    /// The ledger backend failed outside a per-item verdict.
    #[error("ledger backend failure: {0}")]
    Backend(String),
    /// The presented graph object does not match the request
    /// (wrong kind, author, body hash, or fields).
    #[error("graph object does not match the request: {0}")]
    GraphMismatch(&'static str),
    /// The request names a currency key the gateway has no
    /// definition indexed for.
    #[error("currency is not known to the gateway")]
    UnknownCurrencyKey,
    /// The op is authorized by F3 but outside this service's
    /// scope (see the module docs for which and why).
    #[error("operation is outside the gateway service scope: {0}")]
    Unsupported(&'static str),
    /// A graph body failed its own validation.
    #[error(transparent)]
    Token(#[from] TokenError),
    /// A graph body failed to encode or decode.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// A presented graph event's bytes failed chain verification.
    #[error(transparent)]
    Chain(#[from] ChainError),
    /// The durable intent store could not read or write. A write
    /// failure on the write-ahead path refuses the request before
    /// any ledger submission: no durability, no execution.
    #[error("intent store failure: {0}")]
    IntentStore(String),
    /// This retry names a request the cluster already refused;
    /// the recorded verdict is replayed instead of resubmitting.
    #[error("cluster refused this request when it was first submitted: {0}")]
    StoredVerdict(String),
    /// The ledger's state contradicts the stored intent (a
    /// transfer with the intent's ID but different contents).
    /// Surfaced, never resolved by overwriting either side.
    #[error("ledger state contradicts the stored intent: {0}")]
    IntentConflict(String),
    /// The conversion verifier refused the submission before
    /// any ledger write (`FAILED_PRE_SUBMIT`, #3801/#3802).
    #[error(transparent)]
    Conversion(#[from] FailedPreSubmit),
    /// The verified conversion does not fit the request or the
    /// gateway's currencies (wrong pair, same currency, a quote
    /// whose amounts no longer match the authorisation's terms).
    #[error("conversion does not match the request: {0}")]
    ConversionMismatch(&'static str),
    /// The pure batch builder refused the conversion's terms
    /// (rate, scale, fee, or account shape), before any ledger
    /// write.
    #[error("conversion batch refused: {0}")]
    ConversionBatch(String),
}

impl From<PocError> for ServiceError {
    fn from(error: PocError) -> Self {
        match error {
            PocError::Gateway(inner) => Self::Gateway(inner),
            PocError::Registry(inner) => Self::Registry(inner),
            PocError::Factory(inner) => Self::Factory(inner),
            PocError::Cluster(inner) => Self::Cluster(inner),
            PocError::Backend(inner) => Self::Backend(inner),
            PocError::GraphMismatch(inner) => Self::GraphMismatch(inner),
            PocError::UnknownCurrencyKey => Self::UnknownCurrencyKey,
            PocError::Unsupported(inner) => Self::Unsupported(inner),
            PocError::Token(inner) => Self::Token(inner),
            PocError::Body(inner) => Self::Body(inner),
            PocError::Chain(inner) => Self::Chain(inner),
        }
    }
}

/// Where a gateway intent stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentState {
    /// Persisted write-ahead, not yet finalized: the ledger
    /// submission either never happened or its outcome was lost
    /// with the process. Recovery (on retry, or the operator's
    /// reconciliation) resolves it against the ledger by transfer
    /// ID — never by resubmitting under a new ID.
    Recorded,
    /// The operation completed; for value ops the named transfer
    /// is on the ledger. The recorded receipt is the outcome.
    Posted,
    /// The cluster refused the submission. The refusal is the
    /// recorded outcome; a retry replays it.
    Failed,
}

/// The registration parameters of a `register_currency` intent,
/// kept so [`GatewayService::open`] can rebuild the registry
/// record after a restart (the registry crate's own durable
/// store adapter remains that crate's seam; the intent log is
/// this service's source of truth for what it registered).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrationRecord {
    /// Currency display name.
    pub name: String,
    /// Currency symbol.
    pub symbol: String,
    /// Decimal scale.
    pub scale: u8,
    /// The finite supply cap.
    pub cap: u128,
}

/// The durable record of one accepted gateway request, keyed by
/// its §4.3 idempotency ID. One record is the whole join between
/// the signed authorization, the ledger operation it produced,
/// and the receipt that answers for both (invariant 7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayIntent {
    /// The §4.3 idempotency ID: hash of account ‖ op ‖ client
    /// request id. Also the ledger transfer ID for value ops.
    pub idempotency: u128,
    /// The account the request acted for (post device resolution).
    pub account: String,
    /// The op name, as on the wire (`issue`, `transfer`, …).
    pub op: String,
    /// Lifecycle state.
    pub state: IntentState,
    /// The registry `currency_id`, once known.
    pub currency_id: Option<String>,
    /// The graph currency key (compact hash, hex), once known.
    pub currency_key: Option<String>,
    /// The TigerBeetle ledger, once allocated.
    pub ledger_id: Option<u32>,
    /// The exact pre-generated ledger transfer for value ops,
    /// stored before submission so a crash recovery resubmits
    /// byte-identical contents under the same ID.
    pub transfer: Option<LedgerTransfer>,
    /// The exact pre-generated linked chain for a `convert`
    /// intent (source leg, optional fee leg, destination leg),
    /// stored before submission like `transfer`. Empty for
    /// every other op.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legs: Vec<LedgerTransfer>,
    /// The conversion's terms (`convert` intents only):
    /// [`GatewayService::open`] rebuilds the authorisation usage
    /// book from these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion: Option<ConversionRecord>,
    /// The `user_data_128` graph stamp carried by the transfer.
    pub graph_stamp: Option<u128>,
    /// The graph object recording this write (event id, hex).
    pub graph_object: Option<String>,
    /// The account granted minting rights (grant intents only);
    /// [`GatewayService::open`] rebuilds the minter set from these.
    pub minter: Option<String>,
    /// The registration parameters (register intents only);
    /// [`GatewayService::open`] rebuilds the registry record
    /// from these, so a restarted service serves the currency
    /// without the caller re-registering.
    pub registration: Option<RegistrationRecord>,
    /// The signed receipt's body, once the intent finalizes.
    /// Re-signing it with the gateway key reproduces the original
    /// [`SignedReceipt`] (ed25519 signatures are deterministic).
    pub receipt: Option<Receipt>,
    /// The cluster's refusal, verbatim, for failed intents.
    pub failure: Option<String>,
}

impl GatewayIntent {
    /// A fresh write-ahead record for a value op.
    fn recorded(
        authorized: &Authorized,
        op: &CurrencyOp,
        currency_id: String,
        currency_key: &[u8; 32],
        ledger_id: u32,
        transfer: LedgerTransfer,
        graph_stamp: u128,
        graph_object: String,
    ) -> Self {
        Self {
            idempotency: authorized.idempotency,
            account: authorized.account.clone(),
            op: op.name().to_owned(),
            state: IntentState::Recorded,
            currency_id: Some(currency_id),
            currency_key: Some(hex_encode(currency_key)),
            ledger_id: Some(ledger_id),
            transfer: Some(transfer),
            legs: Vec::new(),
            conversion: None,
            graph_stamp: Some(graph_stamp),
            graph_object: Some(graph_object),
            minter: None,
            registration: None,
            receipt: None,
            failure: None,
        }
    }

    /// A finalized record for an op with no ledger transfer
    /// (registration, minter grant).
    fn posted_simple(
        authorized: &Authorized,
        op: &CurrencyOp,
        currency_id: String,
        currency_key: Option<&[u8; 32]>,
        ledger_id: u32,
        minter: Option<String>,
        registration: Option<RegistrationRecord>,
        receipt: Receipt,
    ) -> Self {
        Self {
            idempotency: authorized.idempotency,
            account: authorized.account.clone(),
            op: op.name().to_owned(),
            state: IntentState::Posted,
            currency_id: Some(currency_id),
            currency_key: currency_key.map(|key| hex_encode(key)),
            ledger_id: Some(ledger_id),
            transfer: None,
            legs: Vec::new(),
            conversion: None,
            graph_stamp: None,
            graph_object: None,
            minter,
            registration,
            receipt: Some(receipt),
            failure: None,
        }
    }

    /// The receipt this intent answers with, rebuilt from its
    /// recorded fields. Used when a recorded intent finalizes
    /// during recovery and when a value intent's stored receipt
    /// is re-issued.
    fn build_receipt(&self) -> Receipt {
        Receipt {
            op: self.op.clone(),
            account: self.account.clone(),
            idempotency: hex_encode(&self.idempotency.to_be_bytes()),
            currency_id: self.currency_id.clone(),
            currency: self.currency_key.clone(),
            ledger_id: self.ledger_id,
            transfer_id: self
                .transfer
                .as_ref()
                .or_else(|| self.legs.first())
                .map(|t| hex_encode(&t.id.to_be_bytes())),
            graph_object: self.graph_object.clone(),
        }
    }
}

/// One drift between the intent log and the ledger, as
/// [`GatewayService::reconcile_intents`] finds it (invariant 7).
/// Findings are report-only: reconciliation never repairs,
/// deletes, or rewrites either side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "finding", rename_all = "snake_case")]
pub enum IntentFinding {
    /// An intent still in `Recorded` state: its submission
    /// outcome was never finalized. A client retry resolves it;
    /// until then it is an operator-visible loose end.
    UnresolvedIntent {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The op the intent was executing.
        op: String,
    },
    /// A posted intent whose transfer is not on the ledger: the
    /// authorization claims value moved and the balance truth
    /// has no record of it.
    PostedIntentMissingTransfer {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The transfer ID that should be on the ledger.
        transfer_id: u128,
    },
    /// A posted intent whose ledger transfer differs from the
    /// transfer the intent stored (amount, accounts, ledger,
    /// stamp, or code): one of the two records is not describing
    /// the operation the other describes.
    PostedIntentTransferMismatch {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The transfer ID both sides name.
        transfer_id: u128,
    },
    /// An intent the cluster refused, whose transfer is on the
    /// ledger anyway: the refusal and the balance truth cannot
    /// both be the whole story.
    FailedIntentTransferPresent {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The transfer ID found on the ledger.
        transfer_id: u128,
    },
    /// A ledger transfer stamped with a graph object this
    /// gateway recorded, which no intent in the store produced:
    /// a ledger write without its authorization record.
    LedgerTransferWithoutIntent {
        /// The orphan transfer's ID.
        transfer_id: u128,
        /// The ledger it sits on.
        ledger_id: u32,
        /// The graph stamp it carries.
        user_data_128: u128,
    },
    /// A posted lifecycle intent (`freeze`/`sunset`) that
    /// restart replay could not apply to the rebuilt registry:
    /// the currency is unknown to the rebuilt registry, the
    /// account is not its issuer, or the transition is no
    /// longer legal (#13620). [`GatewayService::open`] appends
    /// the refusal here and boots anyway — one dangling intent
    /// must not brick restart for every healthy currency. The
    /// intent itself stays in the log, untouched; the finding
    /// is the operator-visible record that it was skipped.
    LifecycleReplayRefused {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The lifecycle op the intent was executing
        /// (`freeze` or `sunset`).
        op: String,
        /// The currency the intent named.
        currency_id: String,
        /// The registry's refusal, verbatim.
        reason: String,
    },
    /// A posted `grant_minter` intent that restart replay could
    /// not apply to the rebuilt registry: the currency is unknown
    /// to the rebuilt registry, or the granting account is not
    /// its issuer (#10070 item 1). Recorded like
    /// [`IntentFinding::LifecycleReplayRefused`]: the open
    /// continues, the minter is not restored, and the intent
    /// stays in the log untouched.
    GrantReplayRefused {
        /// The intent's idempotency ID.
        idempotency: u128,
        /// The currency the intent named.
        currency_id: String,
        /// The minter account the intent granted.
        minter: String,
        /// The registry's refusal, verbatim.
        reason: String,
    },
}

/// One findings-log line: a finding plus the time of the
/// reconciliation run that produced it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingRecord {
    /// When the run happened (caller's clock, unix seconds).
    pub run_at: u64,
    /// The drift found.
    pub finding: IntentFinding,
}

/// The outcome of one [`GatewayService::reconcile_intents`] run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentReconReport {
    /// Intents examined.
    pub intents_checked: usize,
    /// Ledger transfers examined in the orphan direction.
    pub ledger_transfers_checked: usize,
    /// Every drift found (also appended to the durable log).
    pub findings: Vec<IntentFinding>,
}

impl IntentReconReport {
    /// Whether the run found no drift at all.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

/// The durable store behind the gateway service: intent records
/// keyed by idempotency ID, currency key bindings, and the
/// append-only findings log. Implementations must make `put`
/// atomic enough that a crash mid-write leaves the previous
/// record or the new one, never a torn one
/// ([`FileIntentStore`] writes via temp file + rename + fsync).
pub trait IntentStore {
    /// The intent recorded under `idempotency`, if any.
    ///
    /// # Errors
    ///
    /// Returns a description of the read failure.
    fn get(&self, idempotency: u128) -> Result<Option<GatewayIntent>, String>;
    /// Insert or replace the intent under its idempotency ID.
    ///
    /// # Errors
    ///
    /// Returns a description of the write failure.
    fn put(&mut self, intent: &GatewayIntent) -> Result<(), String>;
    /// Every intent in the store, in idempotency order.
    ///
    /// # Errors
    ///
    /// Returns a description of the read failure.
    fn all(&self) -> Result<Vec<GatewayIntent>, String>;
    /// The registry `currency_id` bound to a graph currency key.
    ///
    /// # Errors
    ///
    /// Returns a description of the read failure.
    fn binding(&self, key: &[u8; 32]) -> Result<Option<String>, String>;
    /// Bind a graph currency key to a registry `currency_id`.
    ///
    /// # Errors
    ///
    /// Returns a description of the write failure.
    fn put_binding(&mut self, key: &[u8; 32], currency_id: &str) -> Result<(), String>;
    /// Every key binding, in key order.
    ///
    /// # Errors
    ///
    /// Returns a description of the read failure.
    fn bindings(&self) -> Result<Vec<([u8; 32], String)>, String>;
    /// Append one reconciliation run's findings to the durable
    /// log. Appending an empty set is a no-op.
    ///
    /// # Errors
    ///
    /// Returns a description of the write failure.
    fn append_findings(&mut self, findings: &[FindingRecord]) -> Result<(), String>;
    /// Persist a graph object the gateway recorded: the encoded event
    /// and its body, under the event's `user_data_128` stamp. Writing
    /// the same stamp again replaces the record.
    ///
    /// # Errors
    ///
    /// Returns a description of the write failure.
    fn put_graph_object(&mut self, stamp: u128, event: &[u8], body: &[u8]) -> Result<(), String>;
    /// Every persisted graph object as (encoded event, body), in stamp
    /// order. [`GatewayService::open`] rebuilds the graph log from these.
    ///
    /// # Errors
    ///
    /// Returns a description of the read failure.
    fn graph_objects(&self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String>;
}

/// An [`IntentStore`] in process memory. For tests and ephemeral
/// compositions; it provides the semantics, not the durability —
/// production compositions use [`FileIntentStore`].
#[derive(Debug, Default)]
pub struct InMemoryIntentStore {
    intents: BTreeMap<u128, GatewayIntent>,
    bindings: BTreeMap<[u8; 32], String>,
    findings: Vec<FindingRecord>,
    graph_objects: BTreeMap<u128, (Vec<u8>, Vec<u8>)>,
}

impl InMemoryIntentStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every finding appended so far, in append order.
    #[must_use]
    pub fn findings(&self) -> &[FindingRecord] {
        &self.findings
    }
}

impl IntentStore for InMemoryIntentStore {
    fn get(&self, idempotency: u128) -> Result<Option<GatewayIntent>, String> {
        Ok(self.intents.get(&idempotency).cloned())
    }

    fn put(&mut self, intent: &GatewayIntent) -> Result<(), String> {
        self.intents.insert(intent.idempotency, intent.clone());
        Ok(())
    }

    fn all(&self) -> Result<Vec<GatewayIntent>, String> {
        Ok(self.intents.values().cloned().collect())
    }

    fn binding(&self, key: &[u8; 32]) -> Result<Option<String>, String> {
        Ok(self.bindings.get(key).cloned())
    }

    fn put_binding(&mut self, key: &[u8; 32], currency_id: &str) -> Result<(), String> {
        self.bindings.insert(*key, currency_id.to_owned());
        Ok(())
    }

    fn bindings(&self) -> Result<Vec<([u8; 32], String)>, String> {
        Ok(self
            .bindings
            .iter()
            .map(|(key, value)| (*key, value.clone()))
            .collect())
    }

    fn append_findings(&mut self, findings: &[FindingRecord]) -> Result<(), String> {
        self.findings.extend_from_slice(findings);
        Ok(())
    }

    fn put_graph_object(&mut self, stamp: u128, event: &[u8], body: &[u8]) -> Result<(), String> {
        self.graph_objects
            .insert(stamp, (event.to_vec(), body.to_vec()));
        Ok(())
    }

    fn graph_objects(&self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        Ok(self.graph_objects.values().cloned().collect())
    }
}

/// An [`IntentStore`] on disk: one JSON file per intent under
/// `intents/`, one JSON file per graph object under `graph/`, a
/// `bindings.json` map, and an append-only `findings.jsonl`, all
/// under one directory. Every record write
/// is temp-file + fsync + rename + directory fsync (the
/// conversion intent store's pattern,
/// [`crate::currency_poc::intent`]), so a crash leaves the old
/// record or the new one, never a torn one.
#[derive(Debug)]
pub struct FileIntentStore {
    dir: PathBuf,
    bindings: BTreeMap<[u8; 32], String>,
}

impl FileIntentStore {
    /// Open (creating if needed) the store rooted at `dir`,
    /// loading the persisted key bindings.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be created or the bindings
    /// file cannot be read or parsed.
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        for sub in ["intents", "graph"] {
            fs::create_dir_all(dir.join(sub))
                .map_err(|error| format!("create intent store {}: {error}", dir.display()))?;
        }
        let bindings = match fs::read(dir.join("bindings.json")) {
            Ok(bytes) => {
                let raw: BTreeMap<String, String> = serde_json::from_slice(&bytes)
                    .map_err(|error| format!("parse bindings.json: {error}"))?;
                let mut parsed = BTreeMap::new();
                for (key_hex, currency_id) in raw {
                    let key = decode_key(&key_hex)
                        .ok_or_else(|| format!("bindings.json key {key_hex} is not 32-byte hex"))?;
                    parsed.insert(key, currency_id);
                }
                parsed
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(format!("read bindings.json: {error}")),
        };
        Ok(Self { dir, bindings })
    }

    fn intent_path(&self, idempotency: u128) -> PathBuf {
        self.dir
            .join("intents")
            .join(format!("{idempotency:032x}.json"))
    }

    fn graph_path(&self, stamp: u128) -> PathBuf {
        self.dir.join("graph").join(format!("{stamp:032x}.json"))
    }

    fn bindings_path(&self) -> PathBuf {
        self.dir.join("bindings.json")
    }

    fn findings_path(&self) -> PathBuf {
        self.dir.join("findings.jsonl")
    }

    fn persist_bindings(&self) -> Result<(), String> {
        let raw: BTreeMap<String, String> = self
            .bindings
            .iter()
            .map(|(key, value)| (hex_encode(key), value.clone()))
            .collect();
        let bytes =
            serde_json::to_vec(&raw).map_err(|error| format!("encode bindings: {error}"))?;
        write_atomic(&self.bindings_path(), &bytes)
    }
}

/// Decode a 32-byte hex key, as [`FileIntentStore`] persists
/// bindings keys.
fn decode_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut key = [0_u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

/// Write `bytes` to `path` atomically: temp file in the same
/// directory, fsync, rename over the target, fsync the directory
/// so the rename itself is durable.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|error| format!("write {}: {error}", tmp.display()))?;
    fs::File::open(&tmp)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("fsync {}: {error}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|error| format!("rename to {}: {error}", path.display()))?;
    if let Some(parent) = path.parent() {
        fs::File::open(parent)
            .and_then(|dir| dir.sync_all())
            .map_err(|error| format!("fsync dir {}: {error}", parent.display()))?;
    }
    Ok(())
}

impl IntentStore for FileIntentStore {
    fn get(&self, idempotency: u128) -> Result<Option<GatewayIntent>, String> {
        match fs::read(self.intent_path(idempotency)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| format!("parse intent {idempotency:032x}: {error}")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("read intent {idempotency:032x}: {error}")),
        }
    }

    fn put(&mut self, intent: &GatewayIntent) -> Result<(), String> {
        let bytes = serde_json::to_vec(intent)
            .map_err(|error| format!("encode intent {:032x}: {error}", intent.idempotency))?;
        write_atomic(&self.intent_path(intent.idempotency), &bytes)
    }

    fn all(&self) -> Result<Vec<GatewayIntent>, String> {
        let mut intents = Vec::new();
        let entries = fs::read_dir(self.dir.join("intents"))
            .map_err(|error| format!("read intents dir: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("read intents dir: {error}"))?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                let bytes =
                    fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
                let intent: GatewayIntent = serde_json::from_slice(&bytes)
                    .map_err(|error| format!("parse {}: {error}", path.display()))?;
                intents.push(intent);
            }
        }
        intents.sort_by_key(|intent| intent.idempotency);
        Ok(intents)
    }

    fn binding(&self, key: &[u8; 32]) -> Result<Option<String>, String> {
        Ok(self.bindings.get(key).cloned())
    }

    fn put_binding(&mut self, key: &[u8; 32], currency_id: &str) -> Result<(), String> {
        self.bindings.insert(*key, currency_id.to_owned());
        self.persist_bindings()
    }

    fn bindings(&self) -> Result<Vec<([u8; 32], String)>, String> {
        Ok(self
            .bindings
            .iter()
            .map(|(key, value)| (*key, value.clone()))
            .collect())
    }

    fn append_findings(&mut self, findings: &[FindingRecord]) -> Result<(), String> {
        if findings.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for record in findings {
            let line = serde_json::to_string(record)
                .map_err(|error| format!("encode finding: {error}"))?;
            text.push_str(&line);
            text.push('\n');
        }
        append_findings_with_parent_sync(&self.findings_path(), text.as_bytes(), |dir| {
            fs::File::open(dir)
                .and_then(|dir| dir.sync_all())
                .map_err(|error| format!("fsync dir {}: {error}", dir.display()))
        })
    }

    fn put_graph_object(&mut self, stamp: u128, event: &[u8], body: &[u8]) -> Result<(), String> {
        let record = StoredGraphObject {
            event: hex_encode(event),
            body: hex_encode(body),
        };
        let bytes = serde_json::to_vec(&record)
            .map_err(|error| format!("encode graph object {stamp:032x}: {error}"))?;
        write_atomic(&self.graph_path(stamp), &bytes)
    }

    fn graph_objects(&self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let mut paths = Vec::new();
        let entries = fs::read_dir(self.dir.join("graph"))
            .map_err(|error| format!("read graph dir: {error}"))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("read graph dir: {error}"))?
                .path();
            if path.extension().is_some_and(|ext| ext == "json") {
                paths.push(path);
            }
        }
        paths.sort();
        let mut objects = Vec::with_capacity(paths.len());
        for path in paths {
            let bytes =
                fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
            let record: StoredGraphObject = serde_json::from_slice(&bytes)
                .map_err(|error| format!("parse {}: {error}", path.display()))?;
            let (Some(event), Some(body)) = (decode_hex(&record.event), decode_hex(&record.body))
            else {
                return Err(format!("{} is not hex", path.display()));
            };
            objects.push((event, body));
        }
        Ok(objects)
    }
}

/// One persisted graph object, hex-encoded.
#[derive(Serialize, Deserialize)]
struct StoredGraphObject {
    event: String,
    body: String,
}

/// Decode lower- or upper-case hex of any even length.
fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok())
        .collect()
}

/// [`FileIntentStore::append_findings`] with the parent-directory sync
/// step supplied by the caller, so a test can inject the post-create
/// sync failure that must be reported instead of acknowledged as
/// durable. Appends to an existing findings log are durable once the
/// file data is synced, but a freshly created log is a new directory
/// entry: without a parent sync after creation, a crash can lose the
/// whole log even though the append reported success — and the loader
/// treats a missing log as no findings. The creation path therefore
/// syncs the parent and propagates a failure.
fn append_findings_with_parent_sync(
    path: &std::path::Path,
    bytes: &[u8],
    sync_parent: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<(), String> {
    let created = !path.exists();
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("open findings log: {error}"))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("append findings log: {error}"))?;
    if created {
        let dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        sync_parent(dir).map_err(|error| {
            format!(
                "{error} (after create; the new file at {} is not durable)",
                path.display()
            )
        })?;
    }
    Ok(())
}

/// How many transfers per ledger one reconciliation run scans
/// in the orphan direction. Bounded so the check stays cheap;
/// the F4 job ([`super::reconcile`]) is the unbounded auditor.
const ORPHAN_SCAN_LIMIT: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegistryStartupMode {
    ReplayIntents,
    AlreadyReplayed,
}

fn normalize_registry_snapshot(mut snapshot: CurrencyRegistrySnapshot) -> CurrencyRegistrySnapshot {
    snapshot
        .allocations
        .sort_by_key(|allocation| allocation.ledger_id);
    snapshot.currencies.sort_by(|left, right| {
        (&left.currency_id, left.ledger_id).cmp(&(&right.currency_id, right.ledger_id))
    });
    snapshot.grants.sort_by(|left, right| {
        (
            left.ledger_id,
            left.role.as_str(),
            &left.account_id,
            &left.granted_by,
        )
            .cmp(&(
                right.ledger_id,
                right.role.as_str(),
                &right.account_id,
                &right.granted_by,
            ))
    });
    snapshot
}

fn registry_startup_mode<S: Store>(
    store: &S,
    expected: &CurrencyRegistrySnapshot,
) -> Result<RegistryStartupMode, ServiceError> {
    let expected = normalize_registry_snapshot(expected.clone());
    if let Some(actual) = store.currency_registry_snapshot() {
        let actual = normalize_registry_snapshot(actual);
        if actual == expected {
            return Ok(RegistryStartupMode::AlreadyReplayed);
        }
        if actual == CurrencyRegistrySnapshot::default() {
            return Ok(RegistryStartupMode::ReplayIntents);
        }
        return Err(ServiceError::RegistryMismatch(format!(
            "store snapshot differs from posted intents ({} allocations, {} currencies, {} grants expected; {} allocations, {} currencies, {} grants found)",
            expected.allocations.len(),
            expected.currencies.len(),
            expected.grants.len(),
            actual.allocations.len(),
            actual.currencies.len(),
            actual.grants.len(),
        )));
    }

    // A custom Store can keep source compatibility by relying on the
    // default no-snapshot method. For those stores, compare every row the
    // intent log can name. Implementations with additional rows should
    // override `currency_registry_snapshot` so unreferenced rows are also
    // included in the fail-closed comparison.
    let has_known_rows = expected.allocations.iter().any(|allocation| {
        store.allocation(allocation.ledger_id).is_some()
            || store.currency_by_ledger(allocation.ledger_id).is_some()
    }) || expected.currencies.iter().any(|currency| {
        store.currency_by_id(&currency.currency_id).is_some()
            || store.currency_by_ledger(currency.ledger_id).is_some()
    });
    if !has_known_rows {
        return Ok(RegistryStartupMode::ReplayIntents);
    }

    for allocation in &expected.allocations {
        if store.allocation(allocation.ledger_id) != Some(allocation) {
            return Err(ServiceError::RegistryMismatch(format!(
                "allocation {} differs from the posted register intent",
                allocation.ledger_id
            )));
        }
    }
    for currency in &expected.currencies {
        if store.currency_by_id(&currency.currency_id) != Some(currency)
            || store.currency_by_ledger(currency.ledger_id) != Some(currency)
        {
            return Err(ServiceError::RegistryMismatch(format!(
                "currency {} differs from the posted register intent",
                currency.currency_id
            )));
        }
        let expected_grants: Vec<IssuerGrant> = expected
            .grants
            .iter()
            .filter(|grant| grant.ledger_id == currency.ledger_id)
            .cloned()
            .collect();
        let actual_grants = store.grants_for_ledger(currency.ledger_id);
        if normalize_registry_snapshot(CurrencyRegistrySnapshot {
            allocations: Vec::new(),
            currencies: Vec::new(),
            grants: actual_grants,
        })
        .grants
            != expected_grants
        {
            return Err(ServiceError::RegistryMismatch(format!(
                "grants for currency {} differ from the posted grant intents",
                currency.currency_id
            )));
        }
    }
    Ok(RegistryStartupMode::AlreadyReplayed)
}

fn replay_registry<S: Store>(
    store: S,
    registrations: &[&GatewayIntent],
    grants: &[&GatewayIntent],
    all: &[GatewayIntent],
) -> Result<(Registry<S>, Vec<IntentFinding>, BTreeSet<String>), ServiceError> {
    let mut registry = Registry::new(store);
    let mut ordered_registrations = registrations.to_vec();
    ordered_registrations.sort_by_key(|intent| intent.ledger_id.unwrap_or(u32::MAX));
    for intent in ordered_registrations {
        let (Some(currency_id), Some(params)) = (&intent.currency_id, &intent.registration) else {
            continue;
        };
        let record = registry
            .register_currency(RegistryRegister {
                currency_id: currency_id.clone(),
                name: params.name.clone(),
                symbol: params.symbol.clone(),
                scale: params.scale,
                issuer_id: intent.account.clone(),
                supply_policy: SupplyPolicy {
                    mintable: true,
                    cap: Some(params.cap),
                    policy_uri: None,
                },
                graph_object_id: None,
            })
            .map_err(ServiceError::Registry)?;
        if Some(record.ledger_id) != intent.ledger_id {
            return Err(ServiceError::RegistryMismatch(format!(
                "currency {currency_id} was assigned ledger {}, but its intent records {:?}",
                record.ledger_id, intent.ledger_id
            )));
        }
    }

    let mut refused = Vec::new();
    let mut granted_currencies = BTreeSet::new();
    for intent in grants {
        let (Some(currency_id), Some(minter)) = (&intent.currency_id, &intent.minter) else {
            continue;
        };
        match registry.grant_minter(currency_id, minter.clone(), intent.account.clone()) {
            Ok(()) | Err(RegistryError::Store(StoreError::DuplicateGrant)) => {
                granted_currencies.insert(currency_id.clone());
            }
            Err(error) => refused.push(IntentFinding::GrantReplayRefused {
                idempotency: intent.idempotency,
                currency_id: currency_id.clone(),
                minter: minter.clone(),
                reason: error.to_string(),
            }),
        }
    }
    for target_op in ["freeze", "sunset"] {
        for intent in all {
            if intent.state != IntentState::Posted || intent.op != target_op {
                continue;
            }
            let Some(currency_id) = &intent.currency_id else {
                continue;
            };
            let moved = if target_op == "freeze" {
                registry.freeze_currency(currency_id, intent.account.clone())
            } else {
                registry.sunset_currency(currency_id, intent.account.clone())
            };
            if let Err(error) = moved {
                refused.push(IntentFinding::LifecycleReplayRefused {
                    idempotency: intent.idempotency,
                    op: target_op.to_owned(),
                    currency_id: currency_id.clone(),
                    reason: error.to_string(),
                });
            }
        }
    }
    Ok((registry, refused, granted_currencies))
}

/// The production currency gateway: the single logical writer
/// (design §4.5) running the §4.3 pipeline over the landed F1
/// registry, F2 factory, and F3 envelope, with durable
/// write-ahead intents ([`IntentStore`]) between authorization
/// and ledger submission. Generic over the ledger backend (the
/// #2289 seam: in-memory in tests, TigerBeetle in production)
/// and the intent store ([`FileIntentStore`] in production).
pub struct GatewayService<B: LedgerBackend, I: IntentStore, R: Store = InMemoryStore> {
    registry: Registry<R>,
    backend: B,
    devices: FixedDevices,
    replays: ReplayGuard,
    gateway_key: ed25519_dalek::SigningKey,
    currency_ids: BTreeMap<[u8; 32], String>,
    minters: BTreeMap<String, HashSet<String>>,
    issued: BTreeMap<String, u128>,
    indexed_accounts: HashSet<u128>,
    graph: GraphLog,
    conversions: ConversionVerifier,
    intents: I,
}

impl<B: LedgerBackend, I: IntentStore> GatewayService<B, I, InMemoryStore> {
    /// Preserve the original in-memory open path for tests and
    /// prototypes. Production callers can pass their durable registry
    /// implementation to [`GatewayService::open_with_registry_store`].
    pub fn open(
        backend: B,
        gateway_key: ed25519_dalek::SigningKey,
        intents: I,
    ) -> Result<Self, ServiceError> {
        Self::open_with_registry_store(backend, gateway_key, intents, InMemoryStore::new())
    }
}

impl<B: LedgerBackend, I: IntentStore, R: Store> GatewayService<B, I, R> {
    /// Open the service over `backend`, signing receipts with
    /// `gateway_key`, with durable state in `intents`.
    ///
    /// Opening rebuilds the service's state from the intent
    /// log (module docs, item 5): currency key bindings, the
    /// registry records themselves (posted register intents
    /// carry their registration parameters), issued supply per
    /// currency (posted issue intents), and the minter set
    /// (posted grant intents, replayed into the registry and read
    /// back from its store). The registry runs over the caller-supplied
    /// `Store` implementation. An empty store is
    /// replayed from the intent log; an already populated store must
    /// match that replay exactly before the service is allowed to
    /// serve. The in-memory [`GatewayService::open`] path remains
    /// source-compatible.
    ///
    /// # Errors
    ///
    /// Fails if the intent store cannot be read, or if a
    /// rebuilt registry record lands on a different ledger than
    /// the intent log recorded (the allocator is deterministic;
    /// a divergence means the log and the registry disagree
    /// about history, and opening refuses rather than serving a
    /// currency on the wrong ledger). A posted lifecycle
    /// transition the rebuilt registry refuses is not a failure:
    /// it is appended to the durable findings log as
    /// [`IntentFinding::LifecycleReplayRefused`] and opening
    /// continues (#13620), and a posted grant the rebuilt registry
    /// refuses is appended the same way as
    /// [`IntentFinding::GrantReplayRefused`] — failing to append that finding is
    /// a store failure and does fail the open, so a refusal is
    /// never silently dropped.
    pub fn open_with_registry_store(
        backend: B,
        gateway_key: ed25519_dalek::SigningKey,
        mut intents: I,
        registry_store: R,
    ) -> Result<Self, ServiceError> {
        let mut currency_ids = BTreeMap::new();
        for (key, currency_id) in intents.bindings().map_err(ServiceError::IntentStore)? {
            currency_ids.insert(key, currency_id);
        }
        let all = intents.all().map_err(ServiceError::IntentStore)?;
        let mut issued: BTreeMap<String, u128> = BTreeMap::new();
        let mut grants: Vec<&GatewayIntent> = Vec::new();
        let mut registrations: Vec<&GatewayIntent> = Vec::new();
        let mut conversions = ConversionVerifier::new();
        for intent in &all {
            // Conversion usage counts every intent that holds a
            // cap reservation: posted ones, and recorded ones whose
            // outcome is still unresolved (#2063 §2.4: the
            // reservation survives a crash and is released only
            // by a definite failure).
            if intent.op == "convert" && intent.state != IntentState::Failed {
                if let Some(record) = &intent.conversion {
                    if let Some(lp) = decode_key(&record.lp) {
                        conversions.record_posted(&lp, record.authorisation_id, record.amount_in);
                    }
                }
            }
            if intent.state != IntentState::Posted {
                continue;
            }
            match intent.op.as_str() {
                "issue" => {
                    if let (Some(currency_id), Some(transfer)) =
                        (&intent.currency_id, &intent.transfer)
                    {
                        *issued.entry(currency_id.clone()).or_default() += transfer.amount;
                    }
                }
                "grant_minter" => {
                    if intent.currency_id.is_some() && intent.minter.is_some() {
                        grants.push(intent);
                    }
                }
                "register_currency" => {
                    if intent.registration.is_some() {
                        registrations.push(intent);
                    }
                }
                _ => {}
            }
        }
        // Reconstruct the exact registry projection from the intent log
        // in memory first. This is side-effect free and lets startup
        // compare a durable store before replay can write into it.
        registrations.sort_by_key(|intent| intent.ledger_id.unwrap_or(u32::MAX));
        let (expected_registry, expected_refused, expected_granted_currencies) =
            replay_registry(InMemoryStore::new(), &registrations, &grants, &all)?;
        let expected_snapshot = expected_registry
            .store()
            .currency_registry_snapshot()
            .ok_or_else(|| {
                ServiceError::RegistryMismatch(
                    "the in-memory registry cannot expose its startup snapshot".to_owned(),
                )
            })?;
        let startup_mode = registry_startup_mode(&registry_store, &expected_snapshot)?;
        let (registry, refused, granted_currencies) = match startup_mode {
            RegistryStartupMode::ReplayIntents => {
                replay_registry(registry_store, &registrations, &grants, &all)?
            }
            RegistryStartupMode::AlreadyReplayed => (
                Registry::new(registry_store),
                expected_refused,
                expected_granted_currencies,
            ),
        };
        // The minter set is read back from the registry store, whether
        // it was just replayed or was already an exact durable match.
        let mut minters: BTreeMap<String, HashSet<String>> = BTreeMap::new();
        for currency_id in granted_currencies {
            let granted: HashSet<String> = registry.minters(&currency_id).into_iter().collect();
            minters.insert(currency_id, granted);
        }
        if !refused.is_empty() {
            // `open` takes no caller clock (the service never
            // reads a wall clock; every timed entry point takes
            // the caller's time), so boot findings carry
            // `run_at: 0` — the findings log's marker for "found
            // at boot, before any timed run".
            let records: Vec<FindingRecord> = refused
                .into_iter()
                .map(|finding| FindingRecord { run_at: 0, finding })
                .collect();
            intents
                .append_findings(&records)
                .map_err(ServiceError::IntentStore)?;
        }
        let mut graph = GraphLog::default();
        for (bytes, body) in intents.graph_objects().map_err(ServiceError::IntentStore)? {
            let event = crate::chain::decode(&bytes)?;
            if event.header.payload_hash != Some(p2panda_core::Hash::digest(&body)) {
                return Err(ServiceError::IntentStore(format!(
                    "stored graph object {} does not match its body",
                    event.id.to_hex()
                )));
            }
            graph.record(&event, &body);
        }
        Ok(Self {
            registry,
            backend,
            devices: FixedDevices::new(),
            replays: ReplayGuard::after_boot(0, Duration::ZERO),
            gateway_key,
            currency_ids,
            minters,
            issued,
            indexed_accounts: HashSet::new(),
            graph,
            conversions,
            intents,
        })
    }

    /// Attach a device (public key, lower-case hex) to the
    /// account it acts for (design §4.1b).
    pub fn attach_device(&mut self, device: &str, account: &str) {
        self.devices.attach(device, account);
    }

    /// The gateway's receipt-verifying key.
    #[must_use]
    pub fn verifying_key(&self) -> ed25519_dalek::VerifyingKey {
        self.gateway_key.verifying_key()
    }

    /// The graph log of stamped objects recorded by this
    /// service instance.
    #[must_use]
    pub const fn graph(&self) -> &GraphLog {
        &self.graph
    }

    /// The ledger backend, for read-side lookups.
    #[must_use]
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// The intent store, for operator inspection.
    #[must_use]
    pub const fn intents(&self) -> &I {
        &self.intents
    }

    /// Consume the service and return its ledger backend, e.g.
    /// to hand the same cluster connection to a successor
    /// instance on restart.
    pub fn into_backend(self) -> B {
        self.backend
    }

    /// The registry record for a currency key, once its
    /// definition is recorded.
    #[must_use]
    pub fn registry_record(&self, key: &[u8; 32]) -> Option<id_currency_registry::CurrencyRecord> {
        self.currency_ids
            .get(key)
            .and_then(|currency_id| self.registry.resolve(currency_id).cloned())
    }

    /// The minter accounts the registry's store holds for a
    /// currency key, in grant order (#10070 item 1). Empty when
    /// the key is unknown or no minter was granted.
    #[must_use]
    pub fn registry_minters(&self, key: &[u8; 32]) -> Vec<String> {
        self.currency_ids
            .get(key)
            .map(|currency_id| self.registry.minters(currency_id))
            .unwrap_or_default()
    }

    /// An account's spendable balance in a currency, read from
    /// the ledger (the balance truth), or `None` if the currency
    /// or account is unknown to the service.
    #[must_use]
    pub fn holder_balance(&self, key: &[u8; 32], owner: &str) -> Option<u128> {
        let record = self.registry_record(key)?;
        let spec =
            id_currency_registry::account_spec(record.ledger_id, AccountKind::Holder, owner, "");
        let balance = self.backend.account_balance(spec.id)?;
        Some(balance.spendable())
    }

    /// Record a currency's signed definition object (PoC
    /// write-up item 3): the issuer's canonical claim (§2.4),
    /// signed after registration allocated the ledger it names.
    /// Indexes the currency key for later envelopes, files the
    /// object in the graph log, and — beyond the PoC — persists
    /// the key binding in the intent store so a restarted
    /// service serves the currency without re-recording.
    ///
    /// # Errors
    ///
    /// Fails if the event does not verify, is not a definition,
    /// its body hash or author disagrees, the definition names
    /// no ledger or a ledger no registration allocated, the
    /// definition's fields disagree with the registry record, or
    /// the binding cannot be persisted.
    pub fn record_definition(
        &mut self,
        event: &Event,
        body: &[u8],
    ) -> Result<CurrencyId, ServiceError> {
        let event = crate::chain::decode(&event.bytes)?;
        if event.header.extensions.kind != super::graph::DEFINE_KIND {
            return Err(ServiceError::GraphMismatch(
                "event is not a currency definition",
            ));
        }
        if event.header.payload_hash != Some(p2panda_core::Hash::digest(body)) {
            return Err(ServiceError::GraphMismatch("definition body hash"));
        }
        let definition = CurrencyDefinition::from_body(body)?;
        let CurrencyBinding::Ledger { ledger } = definition.binding else {
            return Err(ServiceError::GraphMismatch(
                "definition does not name a ledger",
            ));
        };
        let record = self
            .registry
            .store()
            .currency_by_ledger(ledger)
            .ok_or(ServiceError::UnknownCurrencyKey)?
            .clone();
        let author = crate::currency::author_id(&event);
        if hex_encode(&author) != record.issuer_id {
            return Err(ServiceError::GraphMismatch(
                "definition author is not the currency issuer",
            ));
        }
        if definition.name != record.name
            || definition.symbol != record.symbol
            || definition.scale != record.scale
            || definition.supply.capped != record.supply_policy.cap.unwrap_or(u128::MAX)
        {
            return Err(ServiceError::GraphMismatch(
                "definition disagrees with the registry record",
            ));
        }
        let id = CurrencyId::from_definition(author, &definition)?;
        let key = *id.compact_hash().as_bytes();
        self.intents
            .put_binding(&key, &record.currency_id)
            .map_err(ServiceError::IntentStore)?;
        self.currency_ids.insert(key, record.currency_id);
        self.record_graph(&event, body)?;
        Ok(id)
    }

    /// Run one signed request through the pipeline (§4.3):
    /// verify, resolve, answer from the intent store if this
    /// request already has a recorded outcome, authorize, then
    /// execute. `graph` carries the client-signed graph object
    /// for the write ops (PoC write-up item 9).
    ///
    /// # Errors
    ///
    /// Returns the typed refusal of whichever step refused:
    /// envelope and authorization failures, registry and factory
    /// failures as themselves, the cluster's verdict on a
    /// submitted transfer, a stored verdict on a retry of a
    /// refused request, and intent-store failures (which refuse
    /// before any ledger submission on the write-ahead path).
    pub fn handle(
        &mut self,
        signed: &Signed,
        body: &[u8],
        now: u64,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        let verified = verify_envelope(&mut self.replays, signed, body, now)?;
        // The intent answer precedes authorization (§4.3's
        // ordering, PoC write-up item 13): a retry of a request
        // already served gets its recorded outcome back, keyed
        // by the idempotency ID itself. Resolving the device is
        // not authorization; the registry checks below still run
        // for every request without a recorded outcome.
        let account = self
            .devices
            .resolve_account(&verified.device)
            .ok_or(GatewayError::UnknownDevice)?;
        let idempotency = idempotency_id(&account, &verified.request);
        if let Some(intent) = self
            .intents
            .get(idempotency)
            .map_err(ServiceError::IntentStore)?
        {
            return self.replay(intent, graph);
        }
        let authorized = {
            let view = RegistryView::new(
                &self.registry,
                &self.currency_ids,
                &self.minters,
                &self.issued,
            );
            authorize(&view, &account, &verified.request.op)?;
            Authorized {
                account,
                idempotency,
            }
        };
        match &verified.request.op {
            CurrencyOp::RegisterCurrency(op) => self.register(&authorized, op),
            CurrencyOp::GrantMinter(op) => self.grant_minter(&authorized, op),
            CurrencyOp::Issue(op) => self.issue(&authorized, op, graph),
            CurrencyOp::Transfer(op) => self.transfer(&authorized, op, graph),
            CurrencyOp::Freeze(op) => self.set_status(
                &authorized,
                &verified.request.op,
                &op.currency,
                CurrencyStatus::Frozen,
            ),
            CurrencyOp::Sunset(op) => self.set_status(
                &authorized,
                &verified.request.op,
                &op.currency,
                CurrencyStatus::Sunset,
            ),
            // A conversion must present the rate authorisation it
            // relies on, which the F3 op does not carry: it runs
            // through `handle_convert`.
            CurrencyOp::Convert(_) => Err(ServiceError::Unsupported(
                "convert (present the rate authorisation through handle_convert)",
            )),
            other => Err(ServiceError::Unsupported(other.name())),
        }
    }

    /// Answer a retry from its recorded intent: the stored
    /// receipt for a posted intent, the stored verdict for a
    /// failed one, and ledger recovery for one left recorded by
    /// a crash (module docs, invariant 6).
    fn replay(
        &mut self,
        intent: GatewayIntent,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        match intent.state {
            IntentState::Posted => {
                if let Some((event, body)) = graph {
                    self.record_graph(event, body)?;
                }
                let receipt = intent.receipt.clone().ok_or_else(|| {
                    ServiceError::IntentStore(format!(
                        "posted intent {:032x} carries no receipt",
                        intent.idempotency
                    ))
                })?;
                Ok(sign_receipt_with(&self.gateway_key, receipt)?)
            }
            IntentState::Failed => Err(ServiceError::StoredVerdict(
                intent.failure.clone().unwrap_or_default(),
            )),
            IntentState::Recorded => {
                if let Some((event, body)) = graph {
                    self.record_graph(event, body)?;
                }
                if intent.op == "convert" {
                    return self.recover_conversion(intent);
                }
                self.recover_recorded(intent)
            }
        }
    }

    /// Resolve a write-ahead intent whose submission outcome was
    /// lost: look the stored transfer up by ID. Present and
    /// identical — the submission landed; finalize as posted.
    /// Absent — the submission never landed; resubmit the stored
    /// transfer under the same ID. Present but different — the
    /// ID was reused by another writer; that is a conflict to
    /// surface, never to overwrite.
    fn recover_recorded(
        &mut self,
        mut intent: GatewayIntent,
    ) -> Result<SignedReceipt, ServiceError> {
        let transfer = intent.transfer.clone().ok_or_else(|| {
            ServiceError::IntentStore(format!(
                "recorded intent {:032x} carries no transfer",
                intent.idempotency
            ))
        })?;
        match self.backend.try_lookup_transfer(transfer.id) {
            Ok(Some(found)) if found == transfer => self.finalize_posted(&mut intent, true),
            Ok(Some(_)) => Err(ServiceError::IntentConflict(format!(
                "transfer {} exists with contents other than intent {:032x} recorded",
                transfer.id, intent.idempotency
            ))),
            Ok(None) => match self.submit(transfer) {
                Ok(fresh) => self.finalize_posted(&mut intent, fresh),
                Err(error) => {
                    let verdict = match &error {
                        ServiceError::Cluster(cluster) => format!("{cluster:?}"),
                        other => other.to_string(),
                    };
                    intent.state = IntentState::Failed;
                    intent.failure = Some(verdict);
                    self.intents
                        .put(&intent)
                        .map_err(ServiceError::IntentStore)?;
                    Err(error)
                }
            },
            Err(error) => Err(ServiceError::Backend(error.to_string())),
        }
    }

    /// Mark an intent posted, count its supply effect once, and
    /// answer with its receipt. `fresh` says the transfer posted
    /// in this call (or was just found on the ledger); supply is
    /// counted here and only here, so finalization is the single
    /// place an issue enters the service's issued view — and the
    /// restart rebuild re-derives the same totals from the log.
    fn finalize_posted(
        &mut self,
        intent: &mut GatewayIntent,
        fresh: bool,
    ) -> Result<SignedReceipt, ServiceError> {
        if intent.op == "issue" && fresh {
            if let (Some(currency_id), Some(transfer)) = (&intent.currency_id, &intent.transfer) {
                *self.issued.entry(currency_id.clone()).or_default() += transfer.amount;
            }
        }
        let receipt = intent.build_receipt();
        intent.state = IntentState::Posted;
        intent.receipt = Some(receipt.clone());
        self.intents
            .put(intent)
            .map_err(ServiceError::IntentStore)?;
        Ok(sign_receipt_with(&self.gateway_key, receipt)?)
    }

    fn register(
        &mut self,
        authorized: &Authorized,
        op: &RegisterCurrency,
    ) -> Result<SignedReceipt, ServiceError> {
        let currency_id = mint_currency_id(&authorized.account, op);
        // A registration whose intent finalize was lost to a
        // crash is re-answered from the registry record it
        // already created: the minted id is deterministic, so a
        // record under it with this issuer *is* this request's
        // outcome.
        let record = match self.registry.resolve(&currency_id).cloned() {
            Some(record) if record.issuer_id == authorized.account => record,
            Some(_) => {
                return Err(ServiceError::Registry(RegistryError::Store(
                    StoreError::DuplicateCurrencyId(currency_id),
                )));
            }
            None => self.registry.register_currency(RegistryRegister {
                currency_id: currency_id.clone(),
                name: op.name.clone(),
                symbol: op.symbol.clone(),
                scale: op.scale,
                issuer_id: authorized.account.clone(),
                supply_policy: SupplyPolicy {
                    mintable: true,
                    cap: Some(op.cap),
                    policy_uri: None,
                },
                graph_object_id: None,
            })?,
        };
        let accounts = {
            let mut cluster = BackendCluster::new(&mut self.backend);
            Factory::ensure_currency_accounts(&mut cluster, &record, &authorized.account, &[])?
        };
        self.index_account(
            &record,
            accounts.issuer,
            &record.issuer_id,
            AccountKind::Issuer,
        )?;
        self.index_account(
            &record,
            accounts.fee,
            id_currency_registry::PLATFORM_OWNER_ID,
            AccountKind::Fee,
        )?;
        self.index_account(
            &record,
            accounts.burn,
            id_currency_registry::PLATFORM_OWNER_ID,
            AccountKind::Burn,
        )?;
        let receipt = Receipt {
            op: "register_currency".to_owned(),
            account: authorized.account.clone(),
            idempotency: hex_encode(&authorized.idempotency.to_be_bytes()),
            currency_id: Some(record.currency_id.clone()),
            currency: None,
            ledger_id: Some(record.ledger_id),
            transfer_id: None,
            graph_object: None,
        };
        let intent = GatewayIntent::posted_simple(
            authorized,
            &CurrencyOp::RegisterCurrency(op.clone()),
            record.currency_id.clone(),
            None,
            record.ledger_id,
            None,
            Some(RegistrationRecord {
                name: op.name.clone(),
                symbol: op.symbol.clone(),
                scale: op.scale,
                cap: op.cap,
            }),
            receipt.clone(),
        );
        self.intents
            .put(&intent)
            .map_err(ServiceError::IntentStore)?;
        Ok(sign_receipt_with(&self.gateway_key, receipt)?)
    }

    fn grant_minter(
        &mut self,
        authorized: &Authorized,
        op: &GrantMinter,
    ) -> Result<SignedReceipt, ServiceError> {
        let currency_id = self
            .currency_ids
            .get(&op.currency)
            .cloned()
            .ok_or(ServiceError::UnknownCurrencyKey)?;
        match self.registry.grant_minter(
            &currency_id,
            op.minter.clone(),
            authorized.account.clone(),
        ) {
            Ok(()) => {}
            // A grant whose intent finalize was lost to a crash
            // has already landed; the duplicate refusal *is* the
            // evidence, and the outcome is the grant.
            Err(RegistryError::Store(StoreError::DuplicateGrant)) => {}
            Err(error) => return Err(ServiceError::Registry(error)),
        }
        self.minters
            .entry(currency_id.clone())
            .or_default()
            .insert(op.minter.clone());
        let record = self
            .registry
            .resolve(&currency_id)
            .cloned()
            .ok_or(ServiceError::UnknownCurrencyKey)?;
        let receipt = Receipt {
            op: "grant_minter".to_owned(),
            account: authorized.account.clone(),
            idempotency: hex_encode(&authorized.idempotency.to_be_bytes()),
            currency_id: Some(currency_id.clone()),
            currency: Some(hex_encode(&op.currency)),
            ledger_id: Some(record.ledger_id),
            transfer_id: None,
            graph_object: None,
        };
        let intent = GatewayIntent::posted_simple(
            authorized,
            &CurrencyOp::GrantMinter(op.clone()),
            currency_id,
            Some(&op.currency),
            record.ledger_id,
            Some(op.minter.clone()),
            None,
            receipt.clone(),
        );
        self.intents
            .put(&intent)
            .map_err(ServiceError::IntentStore)?;
        Ok(sign_receipt_with(&self.gateway_key, receipt)?)
    }

    /// Execute a `freeze`/`sunset` (#13342): the registry's
    /// status-transition write, recorded as a posted intent the
    /// same way registration and grants are. There is no ledger
    /// transfer to write ahead of; the write-ahead discipline
    /// for these ops is the transition's own idempotence — if
    /// the intent finalize is lost to a crash after the
    /// transition landed, the client's retry re-executes a
    /// repeat transition, which the registry answers as an
    /// idempotent success, and the intent is recorded then.
    /// [`GatewayService::open`] replays posted transitions over
    /// the rebuilt registry records, so the status survives
    /// restarts.
    fn set_status(
        &mut self,
        authorized: &Authorized,
        op: &CurrencyOp,
        key: &[u8; 32],
        target: CurrencyStatus,
    ) -> Result<SignedReceipt, ServiceError> {
        let currency_id = self
            .currency_ids
            .get(key)
            .cloned()
            .ok_or(ServiceError::UnknownCurrencyKey)?;
        let record = match target {
            CurrencyStatus::Frozen => self
                .registry
                .freeze_currency(&currency_id, authorized.account.clone())?,
            CurrencyStatus::Sunset => self
                .registry
                .sunset_currency(&currency_id, authorized.account.clone())?,
            CurrencyStatus::Active => {
                return Err(ServiceError::Unsupported(
                    "no gateway op transitions a currency to active",
                ));
            }
        };
        let receipt = Receipt {
            op: op.name().to_owned(),
            account: authorized.account.clone(),
            idempotency: hex_encode(&authorized.idempotency.to_be_bytes()),
            currency_id: Some(currency_id.clone()),
            currency: Some(hex_encode(key)),
            ledger_id: Some(record.ledger_id),
            transfer_id: None,
            graph_object: None,
        };
        let intent = GatewayIntent::posted_simple(
            authorized,
            op,
            currency_id,
            Some(key),
            record.ledger_id,
            None,
            None,
            receipt.clone(),
        );
        self.intents
            .put(&intent)
            .map_err(ServiceError::IntentStore)?;
        Ok(sign_receipt_with(&self.gateway_key, receipt)?)
    }

    fn issue(
        &mut self,
        authorized: &Authorized,
        op: &Issue,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        let (event, body) =
            graph.ok_or(ServiceError::GraphMismatch("issue carries no graph object"))?;
        let record = self.record_for(&op.currency)?;
        let event = check_event(event, body, super::graph::ISSUE_KIND, &record.issuer_id)?;
        let token = TokenIssue::from_body(body)?;
        if token.currency.as_bytes() != &op.currency
            || token.amount != op.amount
            || hex_encode(&token.to) != op.to
        {
            return Err(ServiceError::GraphMismatch(
                "issue body disagrees with the request",
            ));
        }
        let issuer_tb = self.ensure_account(&record, &record.issuer_id, AccountKind::Issuer)?;
        let holder_tb = self.ensure_account(&record, &op.to, AccountKind::Holder)?;
        let stamp = GraphLog::stamp_of(&event);
        let transfer = LedgerTransfer {
            id: authorized.idempotency,
            debit_account_id: issuer_tb,
            credit_account_id: holder_tb,
            amount: op.amount,
            ledger: record.ledger_id,
            user_data_128: stamp,
            code: id_currency_registry::factory::transfer_code::ISSUANCE_START,
            linked: false,
        };
        // Write-ahead: the intent, carrying the exact transfer,
        // is durable before the ledger sees anything. If this
        // write fails the request refuses here — no durability,
        // no execution.
        let mut intent = GatewayIntent::recorded(
            authorized,
            &CurrencyOp::Issue(op.clone()),
            record.currency_id.clone(),
            &op.currency,
            record.ledger_id,
            transfer.clone(),
            stamp,
            event.id.to_hex(),
        );
        self.record_graph(&event, body)?;
        self.intents
            .put(&intent)
            .map_err(ServiceError::IntentStore)?;
        match self.submit(transfer) {
            Ok(fresh) => self.finalize_posted(&mut intent, fresh),
            Err(error) => {
                let verdict = match &error {
                    ServiceError::Cluster(cluster) => format!("{cluster:?}"),
                    other => other.to_string(),
                };
                intent.state = IntentState::Failed;
                intent.failure = Some(verdict);
                self.intents
                    .put(&intent)
                    .map_err(ServiceError::IntentStore)?;
                Err(error)
            }
        }
    }

    fn transfer(
        &mut self,
        authorized: &Authorized,
        op: &Transfer,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        let (event, body) = graph.ok_or(ServiceError::GraphMismatch(
            "transfer carries no graph object",
        ))?;
        let record = self.record_for(&op.currency)?;
        let event = check_event(event, body, super::graph::TRANSFER_KIND, &op.from)?;
        let token = TokenTransfer::from_body(body)?;
        if token.currency.as_bytes() != &op.currency
            || token.amount != op.amount
            || hex_encode(&token.to) != op.to
        {
            return Err(ServiceError::GraphMismatch(
                "transfer body disagrees with the request",
            ));
        }
        let from_tb = self.ensure_account(&record, &op.from, AccountKind::Holder)?;
        let to_tb = self.ensure_account(&record, &op.to, AccountKind::Holder)?;
        let stamp = GraphLog::stamp_of(&event);
        let transfer = LedgerTransfer {
            id: authorized.idempotency,
            debit_account_id: from_tb,
            credit_account_id: to_tb,
            amount: op.amount,
            ledger: record.ledger_id,
            user_data_128: stamp,
            code: id_currency_registry::factory::transfer_code::HOLDER_TRANSFER_START,
            linked: false,
        };
        let mut intent = GatewayIntent::recorded(
            authorized,
            &CurrencyOp::Transfer(op.clone()),
            record.currency_id.clone(),
            &op.currency,
            record.ledger_id,
            transfer.clone(),
            stamp,
            event.id.to_hex(),
        );
        self.record_graph(&event, body)?;
        self.intents
            .put(&intent)
            .map_err(ServiceError::IntentStore)?;
        match self.submit(transfer) {
            Ok(fresh) => self.finalize_posted(&mut intent, fresh),
            Err(error) => {
                let verdict = match &error {
                    ServiceError::Cluster(cluster) => format!("{cluster:?}"),
                    other => other.to_string(),
                };
                intent.state = IntentState::Failed;
                intent.failure = Some(verdict);
                self.intents
                    .put(&intent)
                    .map_err(ServiceError::IntentStore)?;
                Err(error)
            }
        }
    }

    /// File a graph object in the graph log, persisting it first so a
    /// restarted service resolves the stamps it wrote (#10070).
    fn record_graph(&mut self, event: &Event, body: &[u8]) -> Result<(), ServiceError> {
        self.intents
            .put_graph_object(GraphLog::stamp_of(event), &event.bytes, body)
            .map_err(ServiceError::IntentStore)?;
        self.graph.record(event, body);
        Ok(())
    }

    /// The registry record for a currency key.
    fn record_for(
        &self,
        key: &[u8; 32],
    ) -> Result<id_currency_registry::CurrencyRecord, ServiceError> {
        self.registry_record(key)
            .ok_or(ServiceError::UnknownCurrencyKey)
    }

    /// Factory-ensure one account on the ledger and record it
    /// in the registry's account index the first time it appears.
    fn ensure_account(
        &mut self,
        record: &id_currency_registry::CurrencyRecord,
        owner: &str,
        kind: AccountKind,
    ) -> Result<u128, ServiceError> {
        let tb_id = {
            let mut cluster = BackendCluster::new(&mut self.backend);
            Factory::ensure_account(&mut cluster, record.ledger_id, owner, kind, "")?
        };
        self.index_account(record, tb_id, owner, kind)?;
        Ok(tb_id)
    }

    fn index_account(
        &mut self,
        record: &id_currency_registry::CurrencyRecord,
        tb_id: u128,
        owner: &str,
        kind: AccountKind,
    ) -> Result<(), ServiceError> {
        if !self.indexed_accounts.insert(tb_id) {
            return Ok(());
        }
        self.registry.register_account(RegisterAccount {
            currency_id: record.currency_id.clone(),
            account_id: format!("{tb_id:032x}"),
            owner_id: owner.to_owned(),
            kind,
            salt: String::new(),
        })?;
        Ok(())
    }

    /// Submit one transfer; `Ok(true)` when it posted fresh,
    /// `Ok(false)` when the cluster reported it already exists
    /// under the same ID (the idempotent-replay verdict: the
    /// value moved exactly once, under this intent's ID).
    fn submit(&mut self, transfer: LedgerTransfer) -> Result<bool, ServiceError> {
        match self.backend.create_transfers(&[transfer]).pop() {
            Some(Ok(())) => Ok(true),
            Some(Err(TransferError::Exists)) => Ok(false),
            Some(Err(error)) => Err(ServiceError::Cluster(error)),
            None => Err(ServiceError::Backend(
                "ledger backend returned no transfer verdict".to_owned(),
            )),
        }
    }

    /// Run the F4 reconciliation and supply audit (issue #2320,
    /// design section 7.3) over every currency this gateway
    /// serves. Report-only; unchanged from the PoC composition.
    #[must_use]
    pub fn audit(&self, recent_limit: usize) -> crate::currency::reconcile::ReconReport {
        let mut report = crate::currency::reconcile::ReconReport::default();
        for key in self.currency_ids.keys() {
            let Some(record) = self.registry_record(key) else {
                continue;
            };
            let (recon, findings) = crate::currency::reconcile::audit_currency(
                &record,
                &self.backend,
                &self.graph,
                recent_limit,
            );
            report.currencies.push(recon);
            report.findings.extend(findings);
        }
        report
    }

    /// The two-way intent↔ledger join (invariant 7): every
    /// posted intent's transfer must be on the ledger and
    /// identical to the transfer the intent stored; every failed
    /// intent's transfer must be absent; every ledger transfer
    /// stamped with a graph object this gateway recorded must
    /// belong to an intent. Findings are appended to the store's
    /// durable findings log before the report returns — a
    /// mismatch is a durable finding, never silently dropped —
    /// and the check itself repairs nothing.
    ///
    /// # Errors
    ///
    /// Fails if the intent store cannot be read or the findings
    /// cannot be persisted, or if a ledger enumeration fails.
    pub fn reconcile_intents(&mut self, run_at: u64) -> Result<IntentReconReport, ServiceError> {
        let intents = self.intents.all().map_err(ServiceError::IntentStore)?;
        let mut report = IntentReconReport {
            intents_checked: intents.len(),
            ..IntentReconReport::default()
        };
        let mut intent_transfer_ids: HashSet<u128> = HashSet::new();
        for intent in &intents {
            // A value intent names one transfer; a conversion
            // names its whole linked chain, and every leg is
            // joined against the ledger the same way.
            let transfers: Vec<&LedgerTransfer> =
                intent.transfer.iter().chain(intent.legs.iter()).collect();
            if transfers.is_empty() {
                continue;
            }
            for transfer in &transfers {
                intent_transfer_ids.insert(transfer.id);
            }
            if intent.state == IntentState::Recorded {
                report.findings.push(IntentFinding::UnresolvedIntent {
                    idempotency: intent.idempotency,
                    op: intent.op.clone(),
                });
                continue;
            }
            for transfer in transfers {
                match intent.state {
                    IntentState::Recorded => {}
                    IntentState::Posted => match self.backend.try_lookup_transfer(transfer.id) {
                        Ok(Some(found)) if found == *transfer => {}
                        Ok(Some(_)) => {
                            report
                                .findings
                                .push(IntentFinding::PostedIntentTransferMismatch {
                                    idempotency: intent.idempotency,
                                    transfer_id: transfer.id,
                                });
                        }
                        Ok(None) => {
                            report
                                .findings
                                .push(IntentFinding::PostedIntentMissingTransfer {
                                    idempotency: intent.idempotency,
                                    transfer_id: transfer.id,
                                });
                        }
                        Err(error) => return Err(ServiceError::Backend(error.to_string())),
                    },
                    IntentState::Failed => match self.backend.try_lookup_transfer(transfer.id) {
                        Ok(Some(_)) => {
                            report
                                .findings
                                .push(IntentFinding::FailedIntentTransferPresent {
                                    idempotency: intent.idempotency,
                                    transfer_id: transfer.id,
                                });
                        }
                        Ok(None) => {}
                        Err(error) => return Err(ServiceError::Backend(error.to_string())),
                    },
                }
            }
        }
        // The orphan direction: ledger transfers carrying a
        // stamp this gateway's graph log resolves, which no
        // intent produced. Bounded per ledger
        // (ORPHAN_SCAN_LIMIT); the F4 audit is the unbounded
        // ledger↔graph checker.
        let mut ledgers: Vec<u32> = self
            .currency_ids
            .values()
            .filter_map(|currency_id| self.registry.resolve(currency_id))
            .map(|record| record.ledger_id)
            .collect();
        ledgers.sort_unstable();
        ledgers.dedup();
        for ledger in ledgers {
            let transfers = self
                .backend
                .try_transfers_on_ledger(ledger, ORPHAN_SCAN_LIMIT)
                .map_err(|error| ServiceError::Backend(error.to_string()))?;
            for transfer in transfers {
                report.ledger_transfers_checked += 1;
                if transfer.user_data_128 != 0
                    && self.graph.resolve(transfer.user_data_128).is_some()
                    && !intent_transfer_ids.contains(&transfer.id)
                {
                    report
                        .findings
                        .push(IntentFinding::LedgerTransferWithoutIntent {
                            transfer_id: transfer.id,
                            ledger_id: ledger,
                            user_data_128: transfer.user_data_128,
                        });
                }
            }
        }
        let records: Vec<FindingRecord> = report
            .findings
            .iter()
            .cloned()
            .map(|finding| FindingRecord { run_at, finding })
            .collect();
        self.intents
            .append_findings(&records)
            .map_err(ServiceError::IntentStore)?;
        Ok(report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::currency::gateway::{
        Balance as GwBalance, CurrencyRequest, Freeze as GwFreeze, GrantMinter as GwGrantMinter,
        Issue as GwIssue, RegisterCurrency as GwRegister, Sunset as GwSunset,
        Transfer as GwTransfer, sign_request,
    };
    use crate::currency::gateway_poc::verify_receipt;
    use crate::currency::graph::{SupplyCap, sign_definition, sign_issue, sign_transfer};
    use crate::currency::issuer_id;
    use crate::currency_poc::ledger::InMemoryLedger;
    use p2panda_core::SigningKey as PandaKey;

    const NOW: u64 = 10_000;
    const CAP: u128 = 150;

    /// One actor: a device key (envelope signer) and a separate
    /// account key (graph signer), per design §4.1b.
    struct Actor {
        device_key: ed25519_dalek::SigningKey,
        account_key: PandaKey,
        account: String,
        device: String,
    }

    fn actor(device_seed: u8, account_seed: u8) -> Actor {
        let device_key = ed25519_dalek::SigningKey::from_bytes(&[device_seed; 32]);
        let device = hex_encode(&device_key.verifying_key().to_bytes());
        let account_key = PandaKey::from_bytes(&[account_seed; 32]);
        let account = hex_encode(&issuer_id(&account_key));
        Actor {
            device_key,
            account_key,
            account,
            device,
        }
    }

    struct Fixture<B: LedgerBackend, I: IntentStore> {
        svc: GatewayService<B, I>,
        gateway_vk: ed25519_dalek::VerifyingKey,
        issuer: Actor,
        alice: Actor,
        bob: Actor,
        mallory: Actor,
        nonce: u64,
    }

    fn fixture_with<B: LedgerBackend, I: IntentStore>(backend: B, store: I) -> Fixture<B, I> {
        let gateway_key = ed25519_dalek::SigningKey::from_bytes(&[250; 32]);
        let gateway_vk = gateway_key.verifying_key();
        let mut svc = GatewayService::open(backend, gateway_key, store).expect("service opens");
        let issuer = actor(1, 11);
        let alice = actor(2, 22);
        let bob = actor(3, 33);
        let mallory = actor(4, 44);
        for a in [&issuer, &alice, &bob, &mallory] {
            svc.attach_device(&a.device, &a.account);
        }
        Fixture {
            svc,
            gateway_vk,
            issuer,
            alice,
            bob,
            mallory,
            nonce: 0,
        }
    }

    fn posted_registry_fixture(
        tag: &str,
    ) -> (
        PathBuf,
        InMemoryLedger,
        FileIntentStore,
        InMemoryStore,
        [u8; 32],
        String,
        id_currency_registry::CurrencyRecord,
    ) {
        let dir = temp_store_dir(tag);
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("intent store opens"),
        );
        let (_register, currency, _definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();

        let grant = CurrencyRequest {
            client_request_id: 7,
            op: CurrencyOp::GrantMinter(GwGrantMinter {
                currency: key,
                minter: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &grant, None).expect("grant posts");

        let freeze = CurrencyRequest {
            client_request_id: 8,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &freeze, None).expect("freeze posts");

        let persisted = fx.svc.registry.store().clone();
        let record = fx.svc.registry_record(&key).expect("currency record");
        let minter = fx.alice.account.clone();
        let backend = fx.svc.into_backend();
        let intents = FileIntentStore::open(dir.clone()).expect("intent store reopens");
        (dir, backend, intents, persisted, key, minter, record)
    }

    #[derive(Clone, Debug)]
    struct SnapshotlessStore(InMemoryStore);

    impl Store for SnapshotlessStore {
        fn insert_allocation(
            &mut self,
            allocation: id_currency_registry::Allocation,
        ) -> Result<(), StoreError> {
            self.0.insert_allocation(allocation)
        }

        fn allocation(&self, ledger_id: u32) -> Option<&id_currency_registry::Allocation> {
            self.0.allocation(ledger_id)
        }

        fn highest_in_range(&self, kind: id_currency_registry::LedgerKind) -> Option<u32> {
            self.0.highest_in_range(kind)
        }

        fn insert_currency(
            &mut self,
            record: id_currency_registry::CurrencyRecord,
        ) -> Result<(), StoreError> {
            self.0.insert_currency(record)
        }

        fn set_currency_status(
            &mut self,
            ledger_id: u32,
            status: id_currency_registry::CurrencyStatus,
        ) -> Result<(), StoreError> {
            self.0.set_currency_status(ledger_id, status)
        }

        fn currency_by_id(&self, currency_id: &str) -> Option<&id_currency_registry::CurrencyRecord> {
            self.0.currency_by_id(currency_id)
        }

        fn currency_by_ledger(&self, ledger_id: u32) -> Option<&id_currency_registry::CurrencyRecord> {
            self.0.currency_by_ledger(ledger_id)
        }

        fn symbol_taken(&self, issuer_id: &str, symbol: &str) -> bool {
            self.0.symbol_taken(issuer_id, symbol)
        }

        fn insert_grant(
            &mut self,
            grant: id_currency_registry::IssuerGrant,
        ) -> Result<(), StoreError> {
            self.0.insert_grant(grant)
        }

        fn grants_for_ledger(&self, ledger_id: u32) -> Vec<id_currency_registry::IssuerGrant> {
            self.0.grants_for_ledger(ledger_id)
        }

        fn insert_account(
            &mut self,
            account: id_currency_registry::AccountRecord,
        ) -> Result<(), StoreError> {
            self.0.insert_account(account)
        }
    }

    fn send<B: LedgerBackend, I: IntentStore>(
        fx: &mut Fixture<B, I>,
        device_key: &ed25519_dalek::SigningKey,
        request: &CurrencyRequest,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        fx.nonce += 1;
        let nonce = format!("nonce-{}", fx.nonce);
        let (signed, body) =
            sign_request(device_key, request, NOW, &nonce).expect("test request signs");
        fx.svc.handle(&signed, &body, NOW, graph)
    }

    /// Register the fixture currency and record its definition;
    /// returns the receipt, the graph currency id, and the
    /// definition event.
    fn registered<B: LedgerBackend, I: IntentStore>(
        fx: &mut Fixture<B, I>,
    ) -> (SignedReceipt, CurrencyId, Event) {
        let request = CurrencyRequest {
            client_request_id: 1,
            op: CurrencyOp::RegisterCurrency(GwRegister {
                name: "PoC Dollar".to_owned(),
                symbol: "POCD".to_owned(),
                scale: 2,
                cap: CAP,
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(fx, &device_key, &request, None).expect("register");
        assert_eq!(
            receipt.receipt.ledger_id,
            Some(id_currency_registry::CURRENCY_RANGE_START),
            "the first currency takes the first ledger of the currency range",
        );
        let definition = CurrencyDefinition {
            name: "PoC Dollar".to_owned(),
            symbol: "POCD".to_owned(),
            scale: 2,
            supply: SupplyCap { capped: CAP },
            binding: CurrencyBinding::Ledger {
                ledger: id_currency_registry::CURRENCY_RANGE_START,
            },
            memo: None,
        };
        let (currency, event) =
            sign_definition(&fx.issuer.account_key, 0, None, &definition, vec![])
                .expect("definition signs");
        let body = definition.body().expect("definition body");
        let recorded = fx
            .svc
            .record_definition(&event, &body)
            .expect("definition records");
        assert_eq!(recorded, currency);
        (receipt, currency, event)
    }

    /// One issuer-signed issuance of `amount` to Alice, presented
    /// with its graph object; returns the receipt and the event.
    fn issue_to_alice<B: LedgerBackend, I: IntentStore>(
        fx: &mut Fixture<B, I>,
        currency: &CurrencyId,
        definition: &Event,
        client_request_id: u128,
        amount: u128,
        seq: u32,
    ) -> (SignedReceipt, Event) {
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount,
            to: issuer_id(&fx.alice.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            seq,
            Some(definition.id),
            currency,
            &token,
            vec![],
        )
        .expect("issue event signs");
        let body = token.body().expect("issue body");
        let request = CurrencyRequest {
            client_request_id,
            op: CurrencyOp::Issue(GwIssue {
                currency: *currency.compact_hash().as_bytes(),
                amount,
                to: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(fx, &device_key, &request, Some((&event, &body))).expect("issue posts");
        (receipt, event)
    }

    /// One Alice → Bob transfer, presented with its graph object.
    fn transfer_alice_to_bob<B: LedgerBackend, I: IntentStore>(
        fx: &mut Fixture<B, I>,
        currency: &CurrencyId,
        client_request_id: u128,
        amount: u128,
        seq: u32,
        backlink: Option<p2panda_core::Hash>,
    ) -> Result<SignedReceipt, ServiceError> {
        let token = TokenTransfer {
            currency: currency.compact_hash(),
            amount,
            to: issuer_id(&fx.bob.account_key),
            seq_ref: u64::from(seq),
            memo: None,
            agreement: None,
        };
        let event = sign_transfer(&fx.alice.account_key, seq, backlink, &token, vec![])
            .expect("transfer signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id,
            op: CurrencyOp::Transfer(GwTransfer {
                currency: *currency.compact_hash().as_bytes(),
                from: fx.alice.account.clone(),
                to: fx.bob.account.clone(),
                amount,
            }),
        };
        let device_key = fx.alice.device_key.clone();
        send(fx, &device_key, &request, Some((&event, &body)))
    }

    /// A fresh empty directory for a file-backed store.
    fn temp_store_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "id-gateway-service-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// The whole flow over the durable store: register → define →
    /// issue → transfer, with a retry answered from the intent
    /// record (not re-executed) and a clean reconciliation.
    #[test]
    fn flow_posts_once_and_replays_from_the_durable_store() {
        let dir = temp_store_dir("flow");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (register_receipt, currency, definition) = registered(&mut fx);
        assert!(verify_receipt(&fx.gateway_vk, &register_receipt));
        let key = *currency.compact_hash().as_bytes();

        let (receipt, _issue_event) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        assert!(verify_receipt(&fx.gateway_vk, &receipt));
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(100));

        // Retry of the same client request: the stored receipt
        // answers, nothing posts twice.
        let (replay, _) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        assert_eq!(replay.receipt, receipt.receipt);
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(100));

        let transfer_receipt =
            transfer_alice_to_bob(&mut fx, &currency, 4, 40, 0, None).expect("transfer posts");
        assert!(verify_receipt(&fx.gateway_vk, &transfer_receipt));
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(60));
        assert_eq!(fx.svc.holder_balance(&key, &fx.bob.account), Some(40));

        // The durable record: three intents, all posted, readable
        // through a fresh store handle.
        let stored = FileIntentStore::open(dir.clone())
            .expect("store reopens")
            .all()
            .expect("intents read");
        assert_eq!(stored.len(), 3);
        assert!(stored.iter().all(|i| i.state == IntentState::Posted));

        // Invariant 7 holds on the happy path, and a clean run
        // appends nothing to the findings log.
        let report = fx.svc.reconcile_intents(NOW).expect("reconcile runs");
        assert!(report.is_clean(), "findings: {:?}", report.findings);
        assert_eq!(report.intents_checked, 3);
        let findings = fs::read_to_string(dir.join("findings.jsonl")).unwrap_or_default();
        assert!(findings.is_empty(), "clean run logged: {findings}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Restart: a new service instance over the same backend and
    /// the same intent store serves the currency without
    /// re-registration or re-recording the definition — the
    /// registry record, the key binding, the issued supply, and
    /// the minter set are all rebuilt from the intent log.
    #[test]
    fn restart_rebuilds_registry_supply_and_minters() {
        let dir = temp_store_dir("restart");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();

        // The issuer grants Alice minting rights.
        let grant = CurrencyRequest {
            client_request_id: 7,
            op: CurrencyOp::GrantMinter(GwGrantMinter {
                currency: key,
                minter: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &grant, None).expect("grant posts");

        let (receipt, issue_event) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        assert_eq!(fx.svc.registry_minters(&key), [fx.alice.account.clone()]);
        let backend = fx.svc.into_backend();

        // Restart: same backend, same store directory, fresh
        // service state.
        let mut fx = fixture_with(backend, FileIntentStore::open(dir.clone()).expect("reopen"));
        assert!(
            fx.svc.registry_record(&key).is_some(),
            "the registry record is rebuilt from the register intent",
        );
        // The grant was replayed into the rebuilt registry, so its
        // store answers who may mint (#10070 item 1).
        assert_eq!(fx.svc.registry_minters(&key), [fx.alice.account.clone()]);

        // The recorded issue answers from the log; no double issue.
        let (replay, _) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        assert_eq!(replay.receipt, receipt.receipt);
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(100));

        // Transfers work without re-recording the definition:
        // the key binding survived in the store.
        transfer_alice_to_bob(&mut fx, &currency, 4, 10, 0, None).expect("transfer after restart");
        assert_eq!(fx.svc.holder_balance(&key, &fx.bob.account), Some(10));

        // Issued supply was rebuilt: 100 of the 150 cap is spent,
        // so a further 60 is refused at authorization.
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount: 60,
            to: issuer_id(&fx.alice.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            2,
            Some(issue_event.id),
            &currency,
            &token,
            vec![],
        )
        .expect("over-cap issue signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 8,
            op: CurrencyOp::Issue(GwIssue {
                currency: key,
                amount: 60,
                to: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let error = send(&mut fx, &device_key, &request, Some((&event, &body)))
            .expect_err("over the rebuilt cap");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::CapExceeded)),
            "got {error:?}",
        );

        // The minter set was rebuilt. Issue objects are
        // issuer-signed by construction (the graph refuses any
        // other signer at signing time — PoC write-up item 12),
        // so the observable difference is at authorization: Bob
        // (never granted) presenting a valid issuer-signed issue
        // object is refused as a non-minter, while Alice
        // (granted in the previous life) presenting the same
        // class of object issues successfully.
        for (device_key, account, is_minter, client_request_id) in [
            (
                fx.bob.device_key.clone(),
                fx.bob.account.clone(),
                false,
                9_u128,
            ),
            (
                fx.alice.device_key.clone(),
                fx.alice.account.clone(),
                true,
                10_u128,
            ),
        ] {
            let recipient_key = if is_minter {
                &fx.alice.account_key
            } else {
                &fx.bob.account_key
            };
            let token = TokenIssue {
                currency: currency.compact_hash(),
                amount: 10,
                to: issuer_id(recipient_key),
                memo: None,
            };
            let event = sign_issue(
                &fx.issuer.account_key,
                2,
                Some(issue_event.id),
                &currency,
                &token,
                vec![],
            )
            .expect("minter attempt signs");
            let body = token.body().expect("body");
            let request = CurrencyRequest {
                client_request_id,
                op: CurrencyOp::Issue(GwIssue {
                    currency: key,
                    amount: 10,
                    to: account,
                }),
            };
            let outcome = send(&mut fx, &device_key, &request, Some((&event, &body)));
            if is_minter {
                outcome.expect("the granted minter issues after restart");
                assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(100));
            } else {
                let error = outcome.expect_err("the ungranted account is refused");
                assert!(
                    matches!(error, ServiceError::Gateway(GatewayError::NotAMinter)),
                    "got {error:?}",
                );
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Crash recovery: an intent left in `Recorded` state is
    /// resolved against the ledger on retry — finalized from the
    /// lookup when the submission landed, resubmitted under the
    /// same ID when it did not. Value moves exactly once either
    /// way (invariant 6).
    #[test]
    fn recorded_intent_recovers_after_crash() {
        let dir = temp_store_dir("crash");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let (receipt, _event) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);

        // Simulate the crash window: the transfer posted but the
        // finalize was lost — the intent on disk is back in
        // Recorded state with no receipt.
        let mut store = FileIntentStore::open(dir.clone()).expect("store reopens");
        let mut issue_intent = store
            .all()
            .expect("intents read")
            .into_iter()
            .find(|i| i.op == "issue")
            .expect("issue intent stored");
        issue_intent.state = IntentState::Recorded;
        issue_intent.receipt = None;
        store.put(&issue_intent).expect("tamper writes");
        drop(store);

        // The retry finalizes from the ledger lookup: same
        // receipt, no second posting, supply counted once.
        let (recovered, _) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        assert_eq!(recovered.receipt, receipt.receipt);
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(100));
        let stored = store_handle(&dir).all().expect("intents read");
        let issue_intent = stored.iter().find(|i| i.op == "issue").expect("intent");
        assert_eq!(issue_intent.state, IntentState::Posted);

        // The other half of the window: a Recorded intent whose
        // transfer never reached the ledger. Written directly to
        // the store, exactly as the crashed process left it. A
        // normal transfer first, so Bob's ledger account exists
        // (the crashed process had ensured it before recording).
        transfer_alice_to_bob(&mut fx, &currency, 8, 5, 0, None).expect("first transfer posts");
        assert_eq!(fx.svc.holder_balance(&key, &fx.bob.account), Some(5));
        let token = TokenTransfer {
            currency: currency.compact_hash(),
            amount: 25,
            to: issuer_id(&fx.bob.account_key),
            seq_ref: 0,
            memo: None,
            agreement: None,
        };
        let event =
            sign_transfer(&fx.alice.account_key, 0, None, &token, vec![]).expect("transfer signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 9,
            op: CurrencyOp::Transfer(GwTransfer {
                currency: key,
                from: fx.alice.account.clone(),
                to: fx.bob.account.clone(),
                amount: 25,
            }),
        };
        let idem = idempotency_id(&fx.alice.account, &request);
        let record = fx.svc.registry_record(&key).expect("record");
        let from_spec = id_currency_registry::account_spec(
            record.ledger_id,
            AccountKind::Holder,
            &fx.alice.account,
            "",
        );
        let to_spec = id_currency_registry::account_spec(
            record.ledger_id,
            AccountKind::Holder,
            &fx.bob.account,
            "",
        );
        let stamp = GraphLog::stamp_of(&event);
        let intent = GatewayIntent {
            idempotency: idem,
            account: fx.alice.account.clone(),
            op: "transfer".to_owned(),
            state: IntentState::Recorded,
            currency_id: Some(record.currency_id.clone()),
            currency_key: Some(hex_encode(&key)),
            ledger_id: Some(record.ledger_id),
            legs: Vec::new(),
            conversion: None,
            transfer: Some(LedgerTransfer {
                id: idem,
                debit_account_id: from_spec.id,
                credit_account_id: to_spec.id,
                amount: 25,
                ledger: record.ledger_id,
                user_data_128: stamp,
                code: id_currency_registry::factory::transfer_code::HOLDER_TRANSFER_START,
                linked: false,
            }),
            graph_stamp: Some(stamp),
            graph_object: Some(event.id.to_hex()),
            minter: None,
            registration: None,
            receipt: None,
            failure: None,
        };
        store_handle(&dir)
            .put(&intent)
            .expect("recorded intent writes");

        // The retry resubmits the stored transfer under the same
        // ID and finalizes.
        let device_key = fx.alice.device_key.clone();
        let recovered =
            send(&mut fx, &device_key, &request, Some((&event, &body))).expect("recovery posts");
        assert!(verify_receipt(&fx.gateway_vk, &recovered));
        assert_eq!(fx.svc.holder_balance(&key, &fx.alice.account), Some(70));
        assert_eq!(fx.svc.holder_balance(&key, &fx.bob.account), Some(30));
        let stored = store_handle(&dir).all().expect("intents read");
        let intent = stored
            .iter()
            .find(|i| i.idempotency == idem)
            .expect("intent");
        assert_eq!(intent.state, IntentState::Posted);
        let _ = fs::remove_dir_all(&dir);
    }

    fn store_handle(dir: &PathBuf) -> FileIntentStore {
        FileIntentStore::open(dir.clone()).expect("store opens")
    }

    /// A cluster refusal is a durable outcome: the intent is
    /// Failed on disk, and a retry replays the verdict instead of
    /// resubmitting.
    #[test]
    fn failed_verdict_is_durable_and_replayed() {
        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        issue_to_alice(&mut fx, &currency, &definition, 2, 50, 1);

        // Alice holds 50 and tries to send 80: the cluster
        // refuses (the gateway submits without reading a balance).
        let error = transfer_alice_to_bob(&mut fx, &currency, 5, 80, 0, None)
            .expect_err("overdraft refused");
        assert!(matches!(error, ServiceError::Cluster(_)), "got {error:?}");

        let request = CurrencyRequest {
            client_request_id: 5,
            op: CurrencyOp::Transfer(GwTransfer {
                currency: key,
                from: fx.alice.account.clone(),
                to: fx.bob.account.clone(),
                amount: 80,
            }),
        };
        let idem = idempotency_id(&fx.alice.account, &request);
        let intent = fx
            .svc
            .intents()
            .get(idem)
            .expect("intent reads")
            .expect("failed intent recorded");
        assert_eq!(intent.state, IntentState::Failed);
        assert!(intent.failure.is_some());

        // The retry replays the stored verdict; nothing is
        // resubmitted and nothing moved.
        let error = transfer_alice_to_bob(&mut fx, &currency, 5, 80, 0, None)
            .expect_err("retry replays the verdict");
        assert!(
            matches!(error, ServiceError::StoredVerdict(_)),
            "got {error:?}",
        );
        assert_eq!(fx.svc.holder_balance(&key, &fx.bob.account), Some(0));
        assert!(
            fx.svc
                .backend()
                .try_lookup_transfer(idem)
                .expect("lookup works")
                .is_none(),
            "the refused transfer never reached the ledger",
        );
    }

    /// Invariant 7, exercised: each drift kind is found, named,
    /// and appended to the durable findings log; the check
    /// repairs nothing.
    #[test]
    fn reconcile_intents_reports_each_drift_kind() {
        let dir = temp_store_dir("recon");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        transfer_alice_to_bob(&mut fx, &currency, 4, 40, 0, None).expect("transfer posts");

        let mut logged = 0_usize;
        let clean = fx.svc.reconcile_intents(NOW).expect("clean run");
        assert!(clean.is_clean(), "findings: {:?}", clean.findings);
        logged += clean.findings.len();

        let mut store = store_handle(&dir);
        let all = store.all().expect("intents read");
        let issue_intent = all
            .iter()
            .find(|i| i.op == "issue")
            .expect("issue intent")
            .clone();
        let transfer_intent = all
            .iter()
            .find(|i| i.op == "transfer")
            .expect("transfer intent")
            .clone();

        // (a) The stored transfer disagrees with the ledger's.
        let mut tampered = transfer_intent.clone();
        tampered.transfer.as_mut().expect("transfer").amount += 1;
        store.put(&tampered).expect("tamper writes");
        let report = fx.svc.reconcile_intents(NOW).expect("run a");
        assert!(
            report.findings.iter().any(|f| matches!(
                f,
                IntentFinding::PostedIntentTransferMismatch { transfer_id, .. }
                if *transfer_id == transfer_intent.idempotency
            )),
            "run a findings: {:?}",
            report.findings,
        );
        logged += report.findings.len();
        store.put(&transfer_intent).expect("restore writes");

        // (b) An intent that never finalized.
        let mut tampered = issue_intent.clone();
        tampered.state = IntentState::Recorded;
        store.put(&tampered).expect("tamper writes");
        let report = fx.svc.reconcile_intents(NOW).expect("run b");
        assert!(
            report.findings.iter().any(|f| matches!(
                f,
                IntentFinding::UnresolvedIntent { idempotency, .. }
                if *idempotency == issue_intent.idempotency
            )),
            "run b findings: {:?}",
            report.findings,
        );
        logged += report.findings.len();
        store.put(&issue_intent).expect("restore writes");

        // (c) The intent record is gone; its ledger transfer is
        // an orphan — a ledger write without its authorization.
        fs::remove_file(
            dir.join("intents")
                .join(format!("{:032x}.json", transfer_intent.idempotency)),
        )
        .expect("intent file removed");
        let report = fx.svc.reconcile_intents(NOW).expect("run c");
        assert!(
            report.findings.iter().any(|f| matches!(
                f,
                IntentFinding::LedgerTransferWithoutIntent { transfer_id, .. }
                if *transfer_id == transfer_intent.idempotency
            )),
            "run c findings: {:?}",
            report.findings,
        );
        logged += report.findings.len();

        // (d) A posted intent whose transfer was never submitted.
        let mut fabricated = transfer_intent.clone();
        fabricated.idempotency = 0xbeef;
        fabricated.transfer.as_mut().expect("transfer").id = 0xbeef;
        store.put(&fabricated).expect("fabrication writes");
        let report = fx.svc.reconcile_intents(NOW).expect("run d");
        assert!(
            report.findings.iter().any(|f| matches!(
                f,
                IntentFinding::PostedIntentMissingTransfer { transfer_id, .. }
                if *transfer_id == 0xbeef
            )),
            "run d findings: {:?}",
            report.findings,
        );
        logged += report.findings.len();

        // Every finding from every run is in the durable log.
        let log = fs::read_to_string(dir.join("findings.jsonl")).expect("findings log exists");
        assert_eq!(log.lines().count(), logged);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Authorization refusals happen before the write-ahead
    /// point: a refused request leaves no intent behind.
    #[test]
    fn authorization_refusals_write_no_intent() {
        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let count = |fx: &Fixture<InMemoryLedger, InMemoryIntentStore>| {
            fx.svc.intents().all().expect("intents read").len()
        };
        assert_eq!(count(&fx), 1, "only the register intent");

        // Mallory is neither issuer nor minter.
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount: 10,
            to: issuer_id(&fx.mallory.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            1,
            Some(definition.id),
            &currency,
            &token,
            vec![],
        )
        .expect("issue signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 2,
            op: CurrencyOp::Issue(GwIssue {
                currency: key,
                amount: 10,
                to: fx.mallory.account.clone(),
            }),
        };
        let device_key = fx.mallory.device_key.clone();
        let error = send(&mut fx, &device_key, &request, Some((&event, &body)))
            .expect_err("non-minter refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::NotAMinter)),
            "got {error:?}",
        );
        assert_eq!(count(&fx), 1);

        // A single issue above the cap is refused at
        // authorization, before any intent exists.
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount: CAP + 1,
            to: issuer_id(&fx.alice.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            1,
            Some(definition.id),
            &currency,
            &token,
            vec![],
        )
        .expect("issue signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 3,
            op: CurrencyOp::Issue(GwIssue {
                currency: key,
                amount: CAP + 1,
                to: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let error = send(&mut fx, &device_key, &request, Some((&event, &body)))
            .expect_err("over cap refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::CapExceeded)),
            "got {error:?}",
        );
        assert_eq!(count(&fx), 1);
    }

    /// Ops the envelope authorizes but this service does not
    /// execute are refused by name, not silently mishandled:
    /// reads stay off the write pipeline (the module docs'
    /// scope statement), so a balance read names itself
    /// unsupported here.
    #[test]
    fn unsupported_ops_refuse_by_name() {
        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, _definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let request = CurrencyRequest {
            client_request_id: 2,
            op: CurrencyOp::Balance(GwBalance {
                currency: key,
                account: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.alice.device_key.clone();
        let error = send(&mut fx, &device_key, &request, None).expect_err("unsupported op refused");
        assert!(
            matches!(error, ServiceError::Unsupported(_)),
            "got {error:?}",
        );
    }

    /// #13342: freeze executes through the registry transition
    /// and is recorded as a posted intent; the value ops then
    /// refuse at authorization (the F3 view's `active` flag is
    /// the registry record's status); sunset stays reachable
    /// from frozen; sunset is terminal.
    #[test]
    fn freeze_and_sunset_execute_and_value_ops_refuse() {
        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let (_receipt, _issue_event) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);

        // Freeze by the issuer posts, verifies, and lands in
        // the registry record.
        let freeze = CurrencyRequest {
            client_request_id: 10,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(&mut fx, &device_key, &freeze, None).expect("freeze posts");
        assert!(verify_receipt(&fx.gateway_vk, &receipt));
        assert_eq!(receipt.receipt.op, "freeze");
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Frozen)
        );

        // Issue and transfer now refuse at authorization.
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount: 10,
            to: issuer_id(&fx.alice.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            2,
            Some(definition.id),
            &currency,
            &token,
            vec![],
        )
        .expect("issue signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 11,
            op: CurrencyOp::Issue(GwIssue {
                currency: key,
                amount: 10,
                to: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let error = send(&mut fx, &device_key, &request, Some((&event, &body)))
            .expect_err("issue on a frozen currency refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::InactiveCurrency)),
            "got {error:?}",
        );
        let error = transfer_alice_to_bob(&mut fx, &currency, 12, 10, 0, None)
            .expect_err("transfer on a frozen currency refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::InactiveCurrency)),
            "got {error:?}",
        );

        // Sunset from frozen posts; the currency is terminal.
        let sunset = CurrencyRequest {
            client_request_id: 13,
            op: CurrencyOp::Sunset(GwSunset { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(&mut fx, &device_key, &sunset, None).expect("sunset posts");
        assert!(verify_receipt(&fx.gateway_vk, &receipt));
        assert_eq!(receipt.receipt.op, "sunset");
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Sunset)
        );

        // Freeze after sunset: the registry's typed refusal.
        let freeze = CurrencyRequest {
            client_request_id: 14,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        let error = send(&mut fx, &device_key, &freeze, None)
            .expect_err("freeze on a sunset currency refused");
        assert!(
            matches!(
                error,
                ServiceError::Registry(RegistryError::InvalidTransition { .. })
            ),
            "got {error:?}",
        );
    }

    /// #13342: freeze is issuer-only at authorization, an exact
    /// retry answers from the intent record, and a repeat under
    /// a fresh request id succeeds idempotently.
    #[test]
    fn freeze_is_issuer_only_and_repeats_answer() {
        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, _definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let freeze = CurrencyRequest {
            client_request_id: 10,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };

        // A non-issuer is refused at authorization; nothing moves.
        let device_key = fx.mallory.device_key.clone();
        let error =
            send(&mut fx, &device_key, &freeze, None).expect_err("non-issuer freeze refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::NotIssuer)),
            "got {error:?}",
        );
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Active)
        );

        // The issuer freezes; the exact retry replays the same
        // receipt from the intent record.
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(&mut fx, &device_key, &freeze, None).expect("freeze posts");
        let replay = send(&mut fx, &device_key, &freeze, None).expect("freeze retry replays");
        assert_eq!(replay.receipt, receipt.receipt);

        // A repeat under a fresh request id is an idempotent
        // success, not an error.
        let repeat = CurrencyRequest {
            client_request_id: 11,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        let receipt = send(&mut fx, &device_key, &repeat, None).expect("repeat freeze answers");
        assert!(verify_receipt(&fx.gateway_vk, &receipt));
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Frozen)
        );
    }

    /// #13342: a posted freeze survives a restart — `open`
    /// replays the transition over the registry record rebuilt
    /// from the register intent, and value ops stay refused.
    #[test]
    fn freeze_survives_restart_via_intent_replay() {
        let dir = temp_store_dir("freeze-restart");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let freeze = CurrencyRequest {
            client_request_id: 10,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &freeze, None).expect("freeze posts");
        let backend = fx.svc.into_backend();

        // Restart: same backend, same store directory, fresh
        // service state.
        let mut fx = fixture_with(backend, FileIntentStore::open(dir.clone()).expect("reopen"));
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Frozen),
            "the freeze is replayed over the rebuilt registry record",
        );

        // And authorization still refuses value ops against it.
        let token = TokenIssue {
            currency: currency.compact_hash(),
            amount: 10,
            to: issuer_id(&fx.alice.account_key),
            memo: None,
        };
        let event = sign_issue(
            &fx.issuer.account_key,
            1,
            Some(definition.id),
            &currency,
            &token,
            vec![],
        )
        .expect("issue signs");
        let body = token.body().expect("body");
        let request = CurrencyRequest {
            client_request_id: 11,
            op: CurrencyOp::Issue(GwIssue {
                currency: key,
                amount: 10,
                to: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        let error = send(&mut fx, &device_key, &request, Some((&event, &body)))
            .expect_err("issue after restart on a frozen currency refused");
        assert!(
            matches!(error, ServiceError::Gateway(GatewayError::InactiveCurrency)),
            "got {error:?}",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// #13620: a dangling lifecycle intent in the log — one the
    /// rebuilt registry refuses — must not brick restart. The
    /// healthy currency's posted freeze still replays, and both
    /// refusals land in the durable findings log.
    #[test]
    fn dangling_lifecycle_intents_do_not_brick_restart() {
        let dir = temp_store_dir("dangling-lifecycle");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, _definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let freeze = CurrencyRequest {
            client_request_id: 10,
            op: CurrencyOp::Freeze(GwFreeze { currency: key }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &freeze, None).expect("freeze posts");
        let issuer_account = fx.issuer.account.clone();
        let mallory_account = fx.mallory.account.clone();
        let backend = fx.svc.into_backend();

        // Read the healthy currency's registry id back from the
        // log, then inject two dangling lifecycle intents the
        // way a divergent history would hold them: a freeze for
        // a currency no register intent names, and a sunset of
        // the healthy currency attempted by a non-issuer.
        let currency_id = {
            let store = FileIntentStore::open(dir.clone()).expect("store reopens");
            store
                .all()
                .expect("intents read")
                .iter()
                .find(|intent| intent.op == "register_currency")
                .and_then(|intent| intent.currency_id.clone())
                .expect("the register intent names the currency")
        };
        {
            let mut store = FileIntentStore::open(dir.clone()).expect("store reopens");
            let dangling =
                |idempotency: u128, account: String, op: &str, named: String| GatewayIntent {
                    idempotency,
                    account,
                    op: op.to_owned(),
                    state: IntentState::Posted,
                    currency_id: Some(named),
                    currency_key: None,
                    ledger_id: None,
                    transfer: None,
                    legs: Vec::new(),
                    conversion: None,
                    graph_stamp: None,
                    graph_object: None,
                    minter: None,
                    registration: None,
                    receipt: None,
                    failure: None,
                };
            store
                .put(&dangling(
                    9_001,
                    issuer_account,
                    "freeze",
                    "cur-ghost".to_owned(),
                ))
                .expect("ghost freeze stored");
            store
                .put(&dangling(
                    9_002,
                    mallory_account,
                    "sunset",
                    currency_id.clone(),
                ))
                .expect("non-issuer sunset stored");
        }

        // Restart: the open succeeds despite both dangling
        // intents, and the healthy freeze still replays — the
        // refused sunset does not move the currency.
        let fx = fixture_with(backend, FileIntentStore::open(dir.clone()).expect("reopen"));
        assert_eq!(
            fx.svc.registry_record(&key).map(|record| record.status),
            Some(CurrencyStatus::Frozen),
            "the healthy freeze replays; the non-issuer sunset does not",
        );

        // Both refusals are durable findings, never dropped.
        // (The log is append-only and write-only — nothing in
        // the store reads it back — so the test inspects the
        // JSON lines directly; serde_json cannot deserialize
        // the u128 ids the format carries.)
        let logged = fs::read_to_string(dir.join("findings.jsonl")).expect("findings log written");
        let records: Vec<serde_json::Value> = logged
            .lines()
            .map(|line| serde_json::from_str(line).expect("finding line parses"))
            .collect();
        assert_eq!(records.len(), 2, "findings: {records:?}");
        for record in &records {
            assert_eq!(
                record["run_at"], 0,
                "boot findings carry run_at 0: {record}"
            );
            assert_eq!(
                record["finding"]["finding"], "lifecycle_replay_refused",
                "finding kind: {record}",
            );
        }
        let ghost = records
            .iter()
            .find(|record| record["finding"]["idempotency"] == 9_001)
            .expect("the ghost freeze is recorded");
        assert_eq!(ghost["finding"]["op"], "freeze");
        assert_eq!(ghost["finding"]["currency_id"], "cur-ghost");
        assert_eq!(
            ghost["finding"]["reason"],
            "no currency registered as cur-ghost",
        );
        let sunset = records
            .iter()
            .find(|record| record["finding"]["idempotency"] == 9_002)
            .expect("the non-issuer sunset is recorded");
        assert_eq!(sunset["finding"]["op"], "sunset");
        assert_eq!(sunset["finding"]["currency_id"], currency_id);
        assert!(
            sunset["finding"]["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("is not the issuer")),
            "reason: {sunset}",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Oracle (#10070 item 1): a posted grant the rebuilt registry
    // refuses is a boot finding, not a boot failure, and the minter
    // it named is not restored; the healthy grant still replays.
    #[test]
    fn dangling_grant_intents_are_findings_not_minters() {
        let dir = temp_store_dir("dangling-grant");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, _definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let grant = CurrencyRequest {
            client_request_id: 7,
            op: CurrencyOp::GrantMinter(GwGrantMinter {
                currency: key,
                minter: fx.alice.account.clone(),
            }),
        };
        let device_key = fx.issuer.device_key.clone();
        send(&mut fx, &device_key, &grant, None).expect("grant posts");
        let issuer_account = fx.issuer.account.clone();
        let mallory_account = fx.mallory.account.clone();
        let bob_account = fx.bob.account.clone();
        let alice_account = fx.alice.account.clone();
        let backend = fx.svc.into_backend();

        let currency_id = {
            let store = FileIntentStore::open(dir.clone()).expect("store reopens");
            store
                .all()
                .expect("intents read")
                .iter()
                .find(|intent| intent.op == "register_currency")
                .and_then(|intent| intent.currency_id.clone())
                .expect("the register intent names the currency")
        };
        {
            let mut store = FileIntentStore::open(dir.clone()).expect("store reopens");
            let dangling =
                |idempotency: u128, account: String, named: String, minter: String| GatewayIntent {
                    idempotency,
                    account,
                    op: "grant_minter".to_owned(),
                    state: IntentState::Posted,
                    currency_id: Some(named),
                    currency_key: None,
                    ledger_id: None,
                    transfer: None,
                    legs: Vec::new(),
                    conversion: None,
                    graph_stamp: None,
                    graph_object: None,
                    minter: Some(minter),
                    registration: None,
                    receipt: None,
                    failure: None,
                };
            store
                .put(&dangling(
                    9_101,
                    issuer_account,
                    "cur-ghost".to_owned(),
                    bob_account.clone(),
                ))
                .expect("ghost grant stored");
            store
                .put(&dangling(
                    9_102,
                    mallory_account,
                    currency_id.clone(),
                    bob_account,
                ))
                .expect("non-issuer grant stored");
        }

        let fx = fixture_with(backend, FileIntentStore::open(dir.clone()).expect("reopen"));
        assert_eq!(
            fx.svc.registry_minters(&key),
            [alice_account],
            "the healthy grant replays; neither dangling grant makes Bob a minter",
        );

        let logged = fs::read_to_string(dir.join("findings.jsonl")).expect("findings log written");
        let records: Vec<serde_json::Value> = logged
            .lines()
            .map(|line| serde_json::from_str(line).expect("finding line parses"))
            .collect();
        assert_eq!(records.len(), 2, "findings: {records:?}");
        for record in &records {
            assert_eq!(
                record["run_at"], 0,
                "boot findings carry run_at 0: {record}"
            );
            assert_eq!(
                record["finding"]["finding"], "grant_replay_refused",
                "finding kind: {record}",
            );
        }
        let ghost = records
            .iter()
            .find(|record| record["finding"]["idempotency"] == 9_101)
            .expect("the ghost grant is recorded");
        assert_eq!(ghost["finding"]["currency_id"], "cur-ghost");
        assert_eq!(
            ghost["finding"]["reason"],
            "no currency registered as cur-ghost",
        );
        let stranger = records
            .iter()
            .find(|record| record["finding"]["idempotency"] == 9_102)
            .expect("the non-issuer grant is recorded");
        assert_eq!(stranger["finding"]["currency_id"], currency_id);
        assert!(
            stranger["finding"]["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("is not the issuer")),
            "reason: {stranger}",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // Oracle (#16720): creating the findings log is a new directory
    // entry and needs a parent-directory sync after the file sync;
    // appending to an existing log does not (the file-data sync
    // already covers it).
    #[test]
    fn findings_append_syncs_the_parent_only_when_it_creates_the_log() {
        let dir = temp_store_dir("parentsync");
        fs::create_dir_all(&dir).expect("store dir");
        let path = dir.join("findings.jsonl");

        let syncs = std::cell::Cell::new(0_u32);
        append_findings_with_parent_sync(&path, b"{}\n", |synced_dir| {
            assert_eq!(synced_dir, dir);
            assert!(path.exists(), "sync ran before the file was created");
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .expect("first append");
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        append_findings_with_parent_sync(&path, b"{}\n", |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .expect("second append");
        assert_eq!(syncs.get(), 1, "append to an existing log must not re-sync");

        let text = fs::read_to_string(&path).expect("findings read back");
        assert_eq!(text.lines().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    // Oracle (#16720): a parent-directory sync failure on first
    // creation is returned to the caller as an error, not
    // acknowledged as a durable record.
    #[test]
    fn a_findings_parent_sync_failure_on_creation_is_not_acknowledged() {
        let dir = temp_store_dir("parentsyncfail");
        fs::create_dir_all(&dir).expect("store dir");
        let path = dir.join("findings.jsonl");
        let error = append_findings_with_parent_sync(&path, b"{}\n", |_| {
            Err("injected directory sync failure".to_owned())
        })
        .expect_err("creation sync failure must propagate");
        assert!(
            error.contains("not durable") && error.contains("injected directory sync failure"),
            "creation sync failure must propagate, got {error}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// The deployment config naming the fixture currency's fee account,
    /// the one account the gateway does not derive for the anchored check.
    fn anchored_fee_config<B: LedgerBackend, I: IntentStore>(
        fx: &Fixture<B, I>,
        key: &[u8; 32],
    ) -> crate::currency::anchored_root::AccountMap {
        let record = fx.svc.registry_record(key).expect("record");
        let fee = id_currency_registry::account_spec(
            record.ledger_id,
            AccountKind::Fee,
            id_currency_registry::PLATFORM_OWNER_ID,
            "",
        )
        .id;
        crate::currency::anchored_root::AccountMap::from([(
            fee,
            crate::currency::anchored_root::LedgerIdentity::Named([0xfe; 32]),
        )])
    }

    /// #10070 item 2: the gateway computes the anchored snapshot from its
    /// own posted intents and the ledger. The executed graph holders and
    /// the normalized ledger accounts give the same root, the mint offset
    /// balances, and the body carries the ledger fields.
    #[test]
    fn the_gateway_builds_the_anchored_snapshot_from_its_executed_objects() {
        use crate::currency::snapshot::{FrontierEntry, TokenSnapshot, balance_root};

        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let (_receipt, issue) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        transfer_alice_to_bob(&mut fx, &currency, 3, 30, 0, None).expect("transfer posts");
        let named = anchored_fee_config(&fx, &key);

        let report = fx.svc.anchored_report(&key, &named).expect("report runs");
        assert!(report.is_clean(), "{report:?}");
        let alice = issuer_id(&fx.alice.account_key);
        let bob = issuer_id(&fx.bob.account_key);
        let expected = balance_root(&currency.compact_hash(), &[(alice, 70), (bob, 30)]);
        assert_eq!(report.roots.balance_root, expected);
        assert_eq!(report.roots.ledger.ledger_accounts_root, expected);
        assert_eq!(
            report.roots.ledger.mint_source_net,
            num_bigint::BigInt::from(-100)
        );
        let issuer = issuer_id(&fx.issuer.account_key);
        let authors: Vec<(crate::currency::IssuerId, u64)> = report
            .frontier
            .iter()
            .map(|entry| (entry.author, entry.seq))
            .collect();
        let mut want = vec![(issuer, 1), (alice, 0)];
        want.sort_unstable();
        assert_eq!(
            authors, want,
            "the frontier names each author's executed head"
        );
        assert!(report.frontier.contains(&FrontierEntry {
            author: issuer,
            seq: 1,
            head: issue.id,
        }));

        let snapshot = fx
            .svc
            .anchored_snapshot(&key, &named, 7)
            .expect("a clean check builds the snapshot");
        assert_eq!(snapshot.currency, currency.compact_hash());
        assert_eq!((snapshot.issued, snapshot.burned), (100, 0));
        assert_eq!(snapshot.balance_root, expected);
        assert_eq!(snapshot.ledger_pos, Some(7));
        assert_eq!(snapshot.ledger_accounts_root, Some(expected));
        let body = snapshot.body().expect("valid body");
        assert_eq!(TokenSnapshot::from_body(&body).expect("decodes"), snapshot);
    }

    /// The fee account is deployment config: unnamed, it is the root
    /// check's unmapped-account finding and no snapshot is built. Config
    /// naming a holder account under another identity does not move it,
    /// because the derived entry wins.
    #[test]
    fn the_anchored_snapshot_needs_the_fee_account_named_and_keeps_derived_holders() {
        use crate::currency::anchored_root::{
            AccountMap, AnchoredFinding, AnchoredSnapshotError, LedgerIdentity,
        };

        let mut fx = fixture_with(InMemoryLedger::default(), InMemoryIntentStore::new());
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        let record = fx.svc.registry_record(&key).expect("record");
        let fee = id_currency_registry::account_spec(
            record.ledger_id,
            AccountKind::Fee,
            id_currency_registry::PLATFORM_OWNER_ID,
            "",
        )
        .id;

        let refusal = fx
            .svc
            .anchored_snapshot(&key, &AccountMap::new(), 7)
            .expect_err("an unnamed fee account refuses");
        assert!(
            matches!(
                &refusal,
                AnchoredRefusal::Roots(AnchoredSnapshotError::Findings(findings))
                    if findings == &[AnchoredFinding::UnmappedAccount { account: fee }]
            ),
            "{refusal:?}"
        );

        let alice_account = id_currency_registry::account_spec(
            record.ledger_id,
            AccountKind::Holder,
            &fx.alice.account,
            "",
        )
        .id;
        let mut named = anchored_fee_config(&fx, &key);
        named.insert(alice_account, LedgerIdentity::Named([0xaa; 32]));
        let map = fx.svc.anchored_account_map(&key).expect("map");
        assert_eq!(
            map.get(&alice_account),
            Some(&LedgerIdentity::Holder(issuer_id(&fx.alice.account_key)))
        );
        let report = fx.svc.anchored_report(&key, &named).expect("report runs");
        assert!(report.is_clean(), "{report:?}");
    }

    /// The graph log survives a restart: the intent store persists every
    /// graph object, so a reopened gateway builds the same anchored
    /// snapshot and its audit resolves every stamp. A graph object the
    /// store lost is the missing-object finding (and, with the issue gone,
    /// the transfer leaves its sender negative), so no snapshot is built.
    #[test]
    fn a_restarted_gateway_rebuilds_its_graph_log_from_the_store() {
        let dir = temp_store_dir("anchored-restart");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let key = *currency.compact_hash().as_bytes();
        let (_receipt, issue) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        transfer_alice_to_bob(&mut fx, &currency, 3, 30, 0, None).expect("transfer posts");
        let named = anchored_fee_config(&fx, &key);
        let before = fx
            .svc
            .anchored_snapshot(&key, &named, 7)
            .expect("snapshot before the restart");

        let reopen = |backend| {
            GatewayService::open(
                backend,
                ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
                FileIntentStore::open(dir.clone()).expect("store reopens"),
            )
            .expect("service reopens")
        };
        let restarted = reopen(fx.svc.into_backend());
        assert!(
            restarted
                .graph()
                .resolve(GraphLog::stamp_of(&issue))
                .is_some(),
            "the issue's graph object resolves after the restart"
        );
        let audit = restarted.audit(100);
        assert!(audit.is_clean(), "{audit:?}");
        let after = restarted
            .anchored_snapshot(&key, &named, 7)
            .expect("snapshot after the restart");
        assert_eq!(after, before);

        fs::remove_file(
            dir.join("graph")
                .join(format!("{:032x}.json", GraphLog::stamp_of(&issue))),
        )
        .expect("graph object removed");
        let lost = reopen(restarted.into_backend());
        let refusal = lost
            .anchored_snapshot(&key, &named, 7)
            .expect_err("a lost graph object refuses");
        assert!(
            matches!(
                &refusal,
                AnchoredRefusal::Gateway(findings)
                    if matches!(
                        findings.as_slice(),
                        [GatewayAnchoredFinding::MissingGraphObject { .. }, GatewayAnchoredFinding::GraphBalanceInvalid { .. }]
                    )
            ),
            "{refusal:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A stored graph object whose body no longer matches its event
    /// refuses the open, as a diverged registry rebuild does.
    #[test]
    fn a_tampered_stored_graph_object_refuses_the_open() {
        let dir = temp_store_dir("graph-tamper");
        let mut fx = fixture_with(
            InMemoryLedger::default(),
            FileIntentStore::open(dir.clone()).expect("store opens"),
        );
        let (_register, currency, definition) = registered(&mut fx);
        let (_receipt, issue) = issue_to_alice(&mut fx, &currency, &definition, 2, 100, 1);
        let stamp = GraphLog::stamp_of(&issue);
        let mut store = FileIntentStore::open(dir.clone()).expect("store reopens");
        store
            .put_graph_object(stamp, &issue.bytes, b"not the body")
            .expect("tamper writes");
        let opened = GatewayService::open(
            fx.svc.into_backend(),
            ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
            FileIntentStore::open(dir.clone()).expect("store reopens"),
        );
        assert!(
            matches!(&opened, Err(ServiceError::IntentStore(detail)) if detail.contains("does not match")),
            "{:?}",
            opened.err()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Oracle: the registry snapshot after replay into an empty store is
    /// identical to the snapshot recorded by the original service. Posted
    /// register, grant, and status intents all survive the restart.
    #[test]
    fn open_with_registry_store_replays_into_an_empty_store() {
        let (dir, backend, intents, persisted, key, minter, expected_record) =
            posted_registry_fixture("registry-empty-replay");
        let expected_snapshot = persisted
            .currency_registry_snapshot()
            .expect("in-memory store has a snapshot");

        let opened = GatewayService::open_with_registry_store(
            backend,
            ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
            intents,
            InMemoryStore::new(),
        )
        .expect("empty registry store replays the intent log");

        assert_eq!(opened.registry_record(&key), Some(expected_record));
        assert_eq!(opened.registry_minters(&key), vec![minter]);
        assert_eq!(
            opened.registry.store().currency_registry_snapshot(),
            Some(expected_snapshot),
            "the replayed snapshot is the oracle for registration, grant, and status",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Oracle: reopening against a snapshot identical to the posted
    /// register/grant/status intents is idempotent and does not alter any
    /// registry row.
    #[test]
    fn open_with_matching_registry_store_is_idempotent() {
        let (dir, backend, intents, persisted, key, minter, expected_record) =
            posted_registry_fixture("registry-matching-reopen");
        let expected_snapshot = persisted
            .currency_registry_snapshot()
            .expect("in-memory store has a snapshot");

        let opened = GatewayService::open_with_registry_store(
            backend,
            ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
            intents,
            persisted,
        )
        .expect("matching durable registry reopens");

        assert_eq!(opened.registry_record(&key), Some(expected_record));
        assert_eq!(opened.registry_minters(&key), vec![minter]);
        assert_eq!(
            opened.registry.store().currency_registry_snapshot(),
            Some(expected_snapshot),
            "matching state is read back byte-for-byte without a duplicate allocation",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Oracle: a persisted currency row that differs from the registered
    /// intent is a typed mismatch, and the supplied store remains unchanged.
    #[test]
    fn open_with_conflicting_registry_store_fails_closed() {
        let (dir, backend, intents, _persisted, _key, _minter, expected_record) =
            posted_registry_fixture("registry-conflicting-reopen");
        let mut conflict_registry = Registry::new(InMemoryStore::new());
        conflict_registry
            .register_currency(RegistryRegister {
                currency_id: expected_record.currency_id.clone(),
                name: "conflicting name".to_owned(),
                symbol: expected_record.symbol.clone(),
                scale: expected_record.scale,
                issuer_id: expected_record.issuer_id.clone(),
                supply_policy: expected_record.supply_policy.clone(),
                graph_object_id: expected_record.graph_object_id.clone(),
            })
            .expect("conflicting registry fixture is valid in isolation");
        let conflict_store = conflict_registry.store().clone();
        let before = conflict_store
            .currency_registry_snapshot()
            .expect("in-memory store has a snapshot");

        let opened = GatewayService::open_with_registry_store(
            backend,
            ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
            intents,
            conflict_store.clone(),
        );

        assert!(
            matches!(&opened, Err(ServiceError::RegistryMismatch(_))),
            "conflicting durable state must refuse startup, got {opened:?}"
        );
        assert_eq!(
            conflict_store.currency_registry_snapshot(),
            Some(before),
            "a refusal never changes the durable registry snapshot",
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Oracle: a store without a complete snapshot cannot prove that
    /// unreferenced rows are absent, so startup refuses before changing it.
    #[test]
    fn open_with_snapshotless_store_refuses_unreferenced_currency() {
        let (dir, backend, intents, persisted, _key, _minter, _expected_record) =
            posted_registry_fixture("registry-snapshotless-extra-row");
        let ledger_id = persisted
            .highest_in_range(id_currency_registry::LedgerKind::Currency)
            .expect("registered fixture has a currency ledger")
            + 1;
        let mut store = SnapshotlessStore(persisted);
        store
            .insert_allocation(id_currency_registry::Allocation {
                ledger_id,
                kind: id_currency_registry::LedgerKind::Currency,
                owner_ref: "unlogged-currency".to_owned(),
            })
            .expect("extra allocation is valid in isolation");
        store
            .insert_currency(id_currency_registry::CurrencyRecord {
                ledger_id,
                currency_id: "unlogged-currency".to_owned(),
                name: "Unlogged currency".to_owned(),
                symbol: "UNLOGGED".to_owned(),
                scale: 2,
                issuer_id: "unlogged-issuer".to_owned(),
                supply_policy: SupplyPolicy {
                    mintable: true,
                    cap: Some(100),
                    policy_uri: None,
                },
                status: CurrencyStatus::Active,
                graph_object_id: None,
            })
            .expect("extra currency is valid in isolation");
        let before = store
            .0
            .currency_registry_snapshot()
            .expect("inner in-memory store can provide the full oracle snapshot");

        let opened = GatewayService::open_with_registry_store(
            backend,
            ed25519_dalek::SigningKey::from_bytes(&[250; 32]),
            intents,
            store.clone(),
        );

        assert!(
            matches!(opened, Err(ServiceError::RegistryMismatch(_))),
            "a snapshotless store with an unlogged currency must fail closed"
        );
        assert_eq!(store.0.currency_registry_snapshot(), Some(before));
        let _ = fs::remove_dir_all(&dir);
    }
}
