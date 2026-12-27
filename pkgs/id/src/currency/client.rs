//! Stateful graph-native currency client (#2803, graph tranche).
//!
//! The client owns an in-memory local signed event set and matching bodies. It
//! signs intents, but only the deterministic fold decides what counted in this
//! observed set. This is an experimental API, not a production wallet or
//! payment processor: the current fold is not yet conformant with the spec
//! rules for causal funding, causal cap checks, or unresolved-fork treatment.
//! Outcomes may change as events arrive; retries are idempotent across
//! restarts only through [`GraphCurrencyClient::submit`] with persisted
//! idempotency records, and through payment receipts; callers must not use balances, supply, snapshots, or `Applied`
//! verdicts for authorization or external effects. Gateway submission and
//! ledger-bound currencies intentionally live elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use p2panda_core::{Hash, SeqNum, SigningKey};

use crate::chain::Event;
use crate::currency::fold::{CurrencyFold, FoldOutcome, fold_events};
use crate::currency::graph::{
    CurrencyBinding, CurrencyDefinition, CurrencyId, RECEIPT_KIND, SupplyCap, TokenBurn,
    TokenError, TokenIssue, TokenReceipt, TokenTransfer, sign_burn, sign_definition, sign_issue,
    sign_receipt, sign_transfer,
};
use crate::currency::snapshot::{self, SnapshotError, TokenSnapshot, sign_snapshot};
use crate::currency::{IssuerId, issuer_id};
use crate::issuer_rotation::ChainStatus;

mod convert;

/// Errors from graph-native client operations.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// A graph-only operation was requested for a ledger-bound currency.
    #[error("currency is not graph-bound")]
    NotGraphBound,
    /// A signing or body-contract operation failed.
    #[error(transparent)]
    Token(#[from] TokenError),
    /// The local graph has not registered the named currency.
    #[error("currency is not present in the local graph")]
    UnknownCurrency,
    /// The caller is not the issuer of the named currency.
    #[error("client key is not authorized for this currency operation")]
    NotIssuer,
    /// A snapshot cannot be made for this local graph state.
    #[error("snapshot is unavailable for this local graph state: {0:?}")]
    Snapshot(SnapshotError),
    /// The local signing chain exhausted its sequence-number range.
    #[error("author sequence number is exhausted")]
    SequenceExhausted,
    /// A chain has multiple observed events at the same highest sequence.
    #[error("cannot author against an unresolved author-chain fork")]
    UnresolvedFork,
    /// An idempotency ID was reused for a different intent. This is never
    /// retried into a second operation.
    #[error("idempotency ID was already used for a different intent")]
    IdempotencyConflict,
    /// A conversion failed the spec §5 pre-execution checks.
    #[error(transparent)]
    Execution(#[from] crate::currency::swap::ExecutionError),
    /// This client's key is not the party the swap call needs.
    #[error("client key is not the right party to this swap")]
    NotSwapParty,
    /// The swap agreement is not signed by the parties it needs yet.
    #[error("swap agreement is not signed by both parties")]
    SwapNotAgreed,
    /// The agreement's terms are not what the cited offer yields.
    #[error("swap agreement terms do not match the offer")]
    SwapMismatch,
    /// This client already signed its leg of the swap.
    #[error("this client already sent its swap leg")]
    SwapLegAlreadySent,
    /// The swap's completion window has closed.
    #[error("swap completion window has closed")]
    SwapWindowClosed,
    /// The swap has not executed, so no receipt may be emitted.
    #[error("swap has not executed")]
    SwapNotExecuted,
}

/// A mutating call the client can replay safely under an idempotency ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// [`GraphCurrencyClient::issue`].
    Issue {
        /// Currency to issue.
        currency: CurrencyId,
        /// First holder.
        to: IssuerId,
        /// Minor units.
        amount: u128,
        /// Optional description.
        memo: Option<String>,
    },
    /// [`GraphCurrencyClient::pay`].
    Pay {
        /// Currency to pay in.
        currency: CurrencyId,
        /// Recipient.
        to: IssuerId,
        /// Minor units.
        amount: u128,
        /// Optional description.
        memo: Option<String>,
    },
    /// [`GraphCurrencyClient::award`].
    Award {
        /// Currency to award in.
        currency: CurrencyId,
        /// Recipient.
        to: IssuerId,
        /// Minor units.
        amount: u128,
        /// The cause, such as a match ID.
        memo: String,
    },
    /// [`GraphCurrencyClient::burn`].
    Burn {
        /// Currency to burn.
        currency: CurrencyId,
        /// Minor units.
        amount: u128,
    },
}

/// One idempotency ID bound to its intent and signed event.
///
/// Persist these beside the client's events to keep retries safe across
/// restarts, and hand them back with
/// [`GraphCurrencyClient::restore_idempotency`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdempotencyRecord {
    /// Caller-generated idempotency ID, persisted before the first attempt.
    pub id: Hash,
    /// The intent the ID was first used for.
    pub intent: Intent,
    /// Event ID signed for that intent.
    pub event_id: Hash,
}

/// Result of a signed mutation.
///
/// A graph intent is returned even if the local fold says it is void or
/// pending; those are state outcomes, not signing errors. `Applied` means only that the current in-memory event set folds it
/// as applied; it is not durable acceptance, a receipt, or authorization for
/// an external side effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MutationResult {
    /// Content-addressed signed event ID.
    pub event_id: Hash,
    /// Current local fold verdict for that event.
    pub outcome: FoldOutcome,
}

/// A payment this client acknowledged with a signed `token.receipt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedPayment {
    /// Event ID of the acknowledged transfer.
    pub payment: Hash,
    /// Event ID of the receipt this client signed for it.
    pub receipt: Hash,
    /// The effect the receipt records.
    pub effect: String,
    /// Whether the local fold had applied the payment when it was accepted.
    /// `false` only for a payment a [`RiskTier`] let through while it was
    /// still [`FoldOutcome::Pending`].
    pub counted: bool,
}

/// How far [`GraphCurrencyClient::accept_payment_tiered`] acts on a payment
/// the local fold has not applied yet (spec §4 graph binding, abuse case 2).
///
/// A payment is asserted but unfolded while its causal ancestry is missing
/// from the observed set ([`FoldOutcome::Pending`]). A tier lets an app act
/// on such a payment when it is small, accepting that it may later fold as
/// overdrawn or forked. A payment the fold has judged `Invalid` or `Disputed`
/// is never accepted, whatever the tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RiskTier {
    /// Unfolded payments of strictly less than this amount are accepted.
    /// Zero, the default, accepts applied payments only.
    pub unfolded_below: u128,
}

impl RiskTier {
    /// Accept only payments the local fold has applied.
    pub const FOLDED_ONLY: Self = Self { unfolded_below: 0 };

    /// Whether a payment with this fold verdict and amount may be acted on.
    #[must_use]
    pub const fn admits(self, outcome: FoldOutcome, amount: u128) -> bool {
        match outcome {
            FoldOutcome::Applied => true,
            FoldOutcome::Pending => amount < self.unfolded_below,
            _ => false,
        }
    }
}

/// An in-memory graph-native view over a caller-provided signing key.
///
/// This type offers no persistence; retry idempotency is opt-in through
/// [`Self::submit`]. Its balances, supply,
/// snapshots, and mutation outcomes are experimental local projections; the
/// current fold does not yet implement the spec's causal-funding, causal-cap,
/// and unresolved-fork rules. Do not use them for authorization or external
/// effects.
#[derive(Debug)]
pub struct GraphCurrencyClient {
    key: SigningKey,
    events: Vec<Event>,
    bodies: BTreeMap<Hash, Vec<u8>>,
    requests: BTreeMap<Hash, IdempotencyRecord>,
}

impl GraphCurrencyClient {
    /// Start with an empty local graph and the given signing key.
    #[must_use]
    pub const fn new(key: SigningKey) -> Self {
        Self {
            key,
            events: Vec::new(),
            bodies: BTreeMap::new(),
            requests: BTreeMap::new(),
        }
    }

    /// Add a previously verified graph event and its body to the client's view.
    ///
    /// Signature and chain verification are the ingest layer's responsibility;
    /// the fold still checks body hashes before using the supplied body.
    pub fn observe(&mut self, event: Event, body: Option<Vec<u8>>) {
        if let Some(body) = body
            && event.header.payload_hash == Some(Hash::digest(&body))
        {
            self.bodies.entry(event.id).or_insert(body);
        }
        if !self.events.iter().any(|held| held.id == event.id) {
            self.events.push(event);
        }
    }

    /// All locally observed events.
    #[must_use]
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Bodies keyed by their signed event IDs, suitable for [`fold_events`].
    #[must_use]
    pub const fn bodies(&self) -> &BTreeMap<Hash, Vec<u8>> {
        &self.bodies
    }

    /// The current deterministic view of the local graph.
    #[must_use]
    pub fn fold(&self) -> CurrencyFold {
        fold_events(&self.events, &self.bodies)
    }

    /// Sign and append a currency definition with the selected balance binding.
    ///
    /// This client can construct a ledger-bound definition, but graph-only
    /// operations reject it; executing ledger operations belongs to the
    /// separately gated gateway client.
    pub fn define_currency(
        &mut self,
        name: impl Into<String>,
        symbol: impl Into<String>,
        scale: u8,
        supply: SupplyCap,
        binding: CurrencyBinding,
    ) -> Result<CurrencyId, ClientError> {
        let definition = CurrencyDefinition {
            name: name.into(),
            symbol: symbol.into(),
            scale,
            supply,
            binding,
            memo: None,
        };
        let (currency, event) = sign_definition(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            &definition,
            self.frontier()?,
        )?;
        self.record(event, definition.body()?);
        Ok(currency)
    }

    /// Sign and append an issuance. The issuer check is performed before
    /// signing; cap acceptance is reported by the resulting fold outcome.
    pub fn issue(
        &mut self,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: Option<String>,
    ) -> Result<MutationResult, ClientError> {
        self.require_graph(currency)?;
        if issuer_id(&self.key) != currency.issuer() {
            return Err(ClientError::NotIssuer);
        }
        let body = TokenIssue {
            currency: currency.compact_hash(),
            amount,
            to,
            memo,
        };
        let encoded = body.body()?;
        let event = sign_issue(
            &self.key,
            self.next_seq()?,
            self.backlink(),
            currency,
            &body,
            self.frontier()?,
        )?;
        Ok(self.record_mutation(event, encoded))
    }

    /// Sign a holder-transfer intent. Insufficient funds are a fold verdict,
    /// not a signing-time failure. This is not a payment receipt and must not
    /// be used to trigger an irreversible external effect.
    pub fn pay(
        &mut self,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: Option<String>,
    ) -> Result<MutationResult, ClientError> {
        self.transfer(currency, to, amount, memo)
    }

    /// Sign a holder burn intent. The current local fold reports whether the
    /// burn is applied; this is not durable acceptance or an authorization
    /// signal.
    pub fn burn(
        &mut self,
        currency: &CurrencyId,
        amount: u128,
    ) -> Result<MutationResult, ClientError> {
        self.require_graph(currency)?;
        let seq = self.next_seq()?;
        let body = TokenBurn {
            currency: currency.compact_hash(),
            amount,
            seq_ref: u64::from(seq),
        };
        let encoded = body.body()?;
        let event = sign_burn(&self.key, seq, self.backlink(), &body, self.frontier()?)?;
        Ok(self.record_mutation(event, encoded))
    }

    /// Sign an award transfer intent through the same contract as [`Self::pay`].
    /// The memo should carry the cause reference (for example a match ID). This
    /// does not establish causal funding or restart-safe idempotency.
    pub fn award(
        &mut self,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: String,
    ) -> Result<MutationResult, ClientError> {
        self.transfer(currency, to, amount, Some(memo))
    }

    /// Return the balance in the current local fold, or `UnknownCurrency` if
    /// no definition exists. This is not an authoritative or durable balance.
    pub fn balance(&self, currency: &CurrencyId, of: &IssuerId) -> Result<u128, ClientError> {
        self.require_graph(currency)?;
        let fold = self.fold();
        if fold.definition(&currency.compact_hash()).is_none() {
            return Err(ClientError::UnknownCurrency);
        }
        Ok(fold.balance(&currency.compact_hash(), of))
    }

    /// Return `(issued, burned, counted_supply)` from the current local fold.
    /// This is not an authoritative or durable supply, and the current fold
    /// is not yet conformant with the specified causal-cap and fork rules.
    pub fn supply(&self, currency: &CurrencyId) -> Result<(u128, u128, u128), ClientError> {
        self.require_graph(currency)?;
        let fold = self.fold();
        let id = currency.compact_hash();
        if fold.definition(&id).is_none() {
            return Err(ClientError::UnknownCurrency);
        }
        Ok((fold.issued(&id), fold.burned(&id), fold.supply(&id)))
    }

    /// Create and sign a snapshot at the current decided graph frontier.
    pub fn snapshot(&mut self, currency: &CurrencyId) -> Result<TokenSnapshot, ClientError> {
        self.require_graph(currency)?;
        let fold = self.fold();
        let id = currency.compact_hash();
        let state = snapshot::snapshot(&fold, &id).map_err(ClientError::Snapshot)?;
        let body = state.body()?;
        let active_issuer = match fold.generation_chain(&id) {
            None => currency.issuer(),
            Some(chain) if chain.status == ChainStatus::Settled => *chain.active_key(),
            Some(_) => return Err(ClientError::NotIssuer),
        };
        if issuer_id(&self.key) != active_issuer {
            return Err(ClientError::NotIssuer);
        }
        let seq = self.next_seq()?;
        let backlink = self.backlink();
        let frontier = self.frontier()?;
        let event = if active_issuer == currency.issuer() {
            sign_snapshot(&self.key, seq, backlink, currency, &state, frontier)?
        } else {
            snapshot::sign_generation_snapshot(
                &self.key, seq, backlink, currency, &state, frontier,
            )?
        };
        self.record(event, body);
        Ok(state)
    }

    /// Find applied transfers matching a payment predicate, to any recipient.
    /// [`Self::accept_payment`] builds the effect and receipt lifecycle on top.
    pub fn matching_payments(
        &self,
        currency: &CurrencyId,
        min_amount: u128,
        memo_contains: Option<&str>,
    ) -> Result<Vec<Hash>, ClientError> {
        self.require_graph(currency)?;
        let id = currency.compact_hash();
        let fold = self.fold();
        Ok(self
            .events
            .iter()
            .filter(|event| {
                event.header.extensions.kind == super::graph::TRANSFER_KIND
                    && fold.outcome(&event.id) == Some(FoldOutcome::Applied)
                    && self
                        .bodies
                        .get(&event.id)
                        .and_then(|body| TokenTransfer::from_body(body).ok())
                        .is_some_and(|transfer| {
                            transfer.currency == id
                                && transfer.amount >= min_amount
                                && memo_contains.is_none_or(|needle| {
                                    transfer
                                        .memo
                                        .as_deref()
                                        .is_some_and(|memo| memo.contains(needle))
                                })
                        })
            })
            .map(|event| event.id)
            .collect())
    }

    /// Run `intent` at most once under the caller's idempotency ID.
    ///
    /// The first call signs the intent and binds `id` to it and to the signed
    /// event. A retry with the same `id` and the same intent signs nothing and
    /// reports that event's current fold verdict (`Pending` if the event is not
    /// in the observed set). Reusing `id` for a different intent is
    /// [`ClientError::IdempotencyConflict`]. Persist `id` before the first call
    /// and the records from [`Self::idempotency_records`] together with the
    /// events, so a restarted client cannot sign the intent twice.
    ///
    /// # Errors
    ///
    /// [`ClientError::IdempotencyConflict`], or the errors of the method the
    /// intent names. A failed first attempt binds nothing, so it can be retried.
    pub fn submit(&mut self, id: Hash, intent: Intent) -> Result<MutationResult, ClientError> {
        if let Some(record) = self.requests.get(&id) {
            if record.intent != intent {
                return Err(ClientError::IdempotencyConflict);
            }
            let event_id = record.event_id;
            return Ok(MutationResult {
                event_id,
                outcome: self
                    .fold()
                    .outcome(&event_id)
                    .unwrap_or(FoldOutcome::Pending),
            });
        }
        let result = match &intent {
            Intent::Issue {
                currency,
                to,
                amount,
                memo,
            } => self.issue(currency, *to, *amount, memo.clone())?,
            Intent::Pay {
                currency,
                to,
                amount,
                memo,
            } => self.pay(currency, *to, *amount, memo.clone())?,
            Intent::Award {
                currency,
                to,
                amount,
                memo,
            } => self.award(currency, *to, *amount, memo.clone())?,
            Intent::Burn { currency, amount } => self.burn(currency, *amount)?,
        };
        self.requests.insert(
            id,
            IdempotencyRecord {
                id,
                intent,
                event_id: result.event_id,
            },
        );
        Ok(result)
    }

    /// Every idempotency binding this client holds, in ID order.
    pub fn idempotency_records(&self) -> impl Iterator<Item = &IdempotencyRecord> {
        self.requests.values()
    }

    /// Restore a persisted idempotency binding after a restart.
    ///
    /// # Errors
    ///
    /// [`ClientError::IdempotencyConflict`] if the ID is already bound to a
    /// different intent or event.
    pub fn restore_idempotency(&mut self, record: IdempotencyRecord) -> Result<(), ClientError> {
        match self.requests.get(&record.id) {
            Some(held) if *held != record => Err(ClientError::IdempotencyConflict),
            Some(_) => Ok(()),
            None => {
                self.requests.insert(record.id, record);
                Ok(())
            }
        }
    }

    /// Acknowledge applied payments to this client's key (spec §4, graph binding).
    ///
    /// Each applied `token.transfer` in `currency` addressed to this client,
    /// of at least `min_amount` and whose memo contains `memo_contains` when
    /// given, is offered once to `effect`. When `effect` returns the effect it
    /// took, the client signs a `token.receipt` naming that payment; when it
    /// returns `None`, nothing is signed and a later call offers the payment
    /// again. A payment that already has a receipt from this key in the
    /// observed set is skipped, so re-observing the chain after a restart does
    /// not fire an effect twice. Receipts move no funds: the fold ignores them.
    ///
    /// Only payments the local fold applies are offered; use
    /// [`Self::accept_payment_tiered`] to act on small unfolded payments. The
    /// module's caveat on fold conformance applies to what counts as applied.
    ///
    /// # Errors
    ///
    /// [`ClientError::UnknownCurrency`] or [`ClientError::NotGraphBound`] for a
    /// currency this client cannot accept, an empty effect as
    /// [`TokenError::EmptyEffect`], and the authoring errors of [`Self::pay`].
    pub fn accept_payment<F>(
        &mut self,
        currency: &CurrencyId,
        min_amount: u128,
        memo_contains: Option<&str>,
        effect: F,
    ) -> Result<Vec<AcceptedPayment>, ClientError>
    where
        F: FnMut(Hash, &TokenTransfer) -> Option<String>,
    {
        self.accept_payment_tiered(
            currency,
            min_amount,
            memo_contains,
            RiskTier::FOLDED_ONLY,
            effect,
        )
    }

    /// [`Self::accept_payment`] with a [`RiskTier`] for payments the local
    /// fold has not applied yet. Each accepted payment reports whether it was
    /// counted when accepted. A payment acted on while unfolded keeps its
    /// receipt if it later folds as invalid: the receipt records what the app
    /// did, and the tier is the app's bound on that exposure.
    ///
    /// # Errors
    ///
    /// As [`Self::accept_payment`].
    pub fn accept_payment_tiered<F>(
        &mut self,
        currency: &CurrencyId,
        min_amount: u128,
        memo_contains: Option<&str>,
        tier: RiskTier,
        mut effect: F,
    ) -> Result<Vec<AcceptedPayment>, ClientError>
    where
        F: FnMut(Hash, &TokenTransfer) -> Option<String>,
    {
        self.require_graph(currency)?;
        let me = issuer_id(&self.key);
        let id = currency.compact_hash();
        let fold = self.fold();
        let receipted = self.receipted_payments();
        let candidates: Vec<(Hash, TokenTransfer, bool)> = self
            .events
            .iter()
            .filter(|event| {
                event.header.extensions.kind == super::graph::TRANSFER_KIND
                    && !receipted.contains(&event.id)
            })
            .filter_map(|event| {
                let transfer = TokenTransfer::from_body(self.bodies.get(&event.id)?).ok()?;
                let outcome = fold.outcome(&event.id)?;
                let matches = transfer.currency == id
                    && transfer.to == me
                    && transfer.amount >= min_amount
                    && memo_contains.is_none_or(|needle| {
                        transfer
                            .memo
                            .as_deref()
                            .is_some_and(|memo| memo.contains(needle))
                    })
                    && tier.admits(outcome, transfer.amount);
                matches.then_some((event.id, transfer, outcome == FoldOutcome::Applied))
            })
            .collect();
        let mut accepted = Vec::new();
        for (payment, transfer, counted) in candidates {
            let Some(taken) = effect(payment, &transfer) else {
                continue;
            };
            let receipt = TokenReceipt {
                payment,
                effect: taken,
                memo: None,
            };
            let body = receipt.body()?;
            let seq = self.next_seq()?;
            let event = sign_receipt(&self.key, seq, self.backlink(), &receipt, self.frontier()?)?;
            let receipt_id = event.id;
            self.record(event, body);
            accepted.push(AcceptedPayment {
                payment,
                receipt: receipt_id,
                effect: receipt.effect,
                counted,
            });
        }
        Ok(accepted)
    }

    /// Payments this client's key has already signed a receipt for.
    fn receipted_payments(&self) -> BTreeSet<Hash> {
        let me = issuer_id(&self.key);
        self.events
            .iter()
            .filter(|event| {
                event.header.extensions.kind == RECEIPT_KIND
                    && event.header.verifying_key.as_bytes() == &me
            })
            .filter_map(|event| TokenReceipt::from_body(self.bodies.get(&event.id)?).ok())
            .map(|receipt| receipt.payment)
            .collect()
    }

    fn transfer(
        &mut self,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: Option<String>,
    ) -> Result<MutationResult, ClientError> {
        self.require_graph(currency)?;
        let seq = self.next_seq()?;
        let body = TokenTransfer {
            currency: currency.compact_hash(),
            amount,
            to,
            seq_ref: u64::from(seq),
            memo,
            agreement: None,
        };
        let encoded = body.body()?;
        let event = sign_transfer(&self.key, seq, self.backlink(), &body, self.frontier()?)?;
        Ok(self.record_mutation(event, encoded))
    }

    fn require_graph(&self, currency: &CurrencyId) -> Result<(), ClientError> {
        let fold = self.fold();
        let Some((_, definition)) = fold.definition(&currency.compact_hash()) else {
            return Err(ClientError::UnknownCurrency);
        };
        if definition.binding == CurrencyBinding::Graph {
            Ok(())
        } else {
            Err(ClientError::NotGraphBound)
        }
    }

    fn next_seq(&self) -> Result<SeqNum, ClientError> {
        let author = issuer_id(&self.key);
        let mut by_seq = BTreeMap::<u32, Hash>::new();
        for event in self
            .events
            .iter()
            .filter(|event| event.header.verifying_key.as_bytes() == &author)
        {
            let seq = event.header.seq_num;
            if by_seq
                .insert(seq, event.id)
                .is_some_and(|held| held != event.id)
            {
                return Err(ClientError::UnresolvedFork);
            }
        }
        let latest = self
            .events
            .iter()
            .filter(|event| event.header.verifying_key.as_bytes() == &author)
            .max_by_key(|event| event.header.seq_num);
        latest.map_or(Ok(0), |event| {
            event
                .header
                .seq_num
                .checked_add(1)
                .ok_or(ClientError::SequenceExhausted)
        })
    }

    fn backlink(&self) -> Option<Hash> {
        let author = issuer_id(&self.key);
        self.events
            .iter()
            .filter(|event| event.header.verifying_key.as_bytes() == &author)
            .max_by_key(|event| event.header.seq_num)
            .map(|event| event.id)
    }

    fn frontier(&self) -> Result<Vec<Hash>, ClientError> {
        let author = issuer_id(&self.key);
        let mut latest = BTreeMap::<IssuerId, &Event>::new();
        let mut seen_seq = BTreeMap::<(IssuerId, u32), Hash>::new();
        for event in &self.events {
            let key: IssuerId = *event.header.verifying_key.as_bytes();
            let seq = event.header.seq_num;
            if key != author
                && seen_seq
                    .insert((key, seq), event.id)
                    .is_some_and(|held| held != event.id)
            {
                return Err(ClientError::UnresolvedFork);
            }
            if key == author {
                continue;
            }
            if latest
                .get(&key)
                .is_none_or(|held| held.header.seq_num < event.header.seq_num)
            {
                latest.insert(key, event);
            }
        }
        Ok(latest.values().map(|event| event.id).collect())
    }

    fn record(&mut self, event: Event, body: Vec<u8>) {
        self.bodies.insert(event.id, body);
        self.events.push(event);
    }

    fn record_mutation(&mut self, event: Event, body: Vec<u8>) -> MutationResult {
        let event_id = event.id;
        self.record(event, body);
        MutationResult {
            event_id,
            outcome: self
                .fold()
                .outcome(&event_id)
                .unwrap_or(FoldOutcome::Pending),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    #[test]
    fn snapshot_signer_tracks_the_active_issuer_generation() {
        use crate::issuer_rotation::{IssuerRotation, RotationMode, sign_rotation};

        let issuer_key = key(7);
        let successor_key = key(8);
        let mut issuer = GraphCurrencyClient::new(issuer_key.clone());
        let currency = issuer
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        let definition_event = issuer.events()[0].clone();

        let mut rotation = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&issuer_key),
            currency.compact_hash(),
            0,
            None,
            issuer_id(&successor_key),
            None,
        );
        rotation.prove_successor(&successor_key).unwrap();
        let rotation_event = sign_rotation(
            &issuer_key,
            1,
            Some(definition_event.id),
            &rotation,
            vec![definition_event.id],
        )
        .unwrap();
        issuer.observe(rotation_event, None);

        // The retired generation must not sign a snapshot of the new frontier.
        assert!(matches!(
            issuer.snapshot(&currency),
            Err(ClientError::NotIssuer)
        ));

        let mut successor = GraphCurrencyClient::new(successor_key.clone());
        for event in issuer.events().iter().cloned() {
            successor.observe(event.clone(), issuer.bodies().get(&event.id).cloned());
        }
        successor.snapshot(&currency).unwrap();

        let snapshot_event = successor.events().last().unwrap();
        let snapshot_body = successor.bodies().get(&snapshot_event.id).unwrap();
        assert_eq!(
            snapshot_event.header.verifying_key.as_bytes(),
            issuer_id(&successor_key).as_slice()
        );
        assert!(
            snapshot::verify_snapshot(
                snapshot_event,
                Some(snapshot_body),
                successor.events(),
                successor.bodies(),
            )
            .is_ok()
        );
    }

    #[test]
    fn graph_native_issue_and_pay_example_folds_end_to_end() {
        let mut alice = GraphCurrencyClient::new(key(7));
        let bob_id = issuer_id(&key(9));
        let currency = alice
            .define_currency(
                "alice-credits",
                "AC",
                2,
                SupplyCap { capped: 10_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        assert_eq!(
            alice
                .issue(&currency, bob_id, 10_000, Some("welcome".to_owned()))
                .unwrap()
                .outcome,
            FoldOutcome::Applied
        );
        assert_eq!(alice.balance(&currency, &bob_id).unwrap(), 10_000);
        assert_eq!(alice.supply(&currency).unwrap(), (10_000, 0, 10_000));
        assert_eq!(
            alice.matching_payments(&currency, 1, None).unwrap().len(),
            0
        );

        let mut bob = GraphCurrencyClient::new(key(9));
        for event in alice.events().iter().cloned() {
            bob.observe(event.clone(), alice.bodies().get(&event.id).cloned());
        }
        let payment = bob
            .pay(
                &currency,
                issuer_id(&key(7)),
                2_500,
                Some("coffee".to_owned()),
            )
            .unwrap();
        assert_eq!(payment.outcome, FoldOutcome::Applied);
        assert_eq!(bob.balance(&currency, &bob_id).unwrap(), 7_500);
        assert_eq!(bob.balance(&currency, &issuer_id(&key(7))).unwrap(), 2_500);
        assert_eq!(
            bob.matching_payments(&currency, 2_500, Some("coffee"))
                .unwrap(),
            vec![payment.event_id]
        );

        let payment_event = bob.events().last().unwrap().clone();
        alice.observe(
            payment_event.clone(),
            bob.bodies().get(&payment_event.id).cloned(),
        );
        assert_eq!(alice.balance(&currency, &bob_id).unwrap(), 7_500);
        assert_eq!(
            alice.balance(&currency, &issuer_id(&key(7))).unwrap(),
            2_500
        );
        assert_eq!(
            alice
                .matching_payments(&currency, 2_500, Some("coffee"))
                .unwrap(),
            vec![payment.event_id]
        );

        let snapshot = alice.snapshot(&currency).unwrap();
        assert_eq!(snapshot.issued, 10_000);
        assert_eq!(snapshot.frontier.len(), 2);
    }

    #[test]
    fn authoring_refuses_a_fork_at_any_observed_author_sequence() {
        let issuer = key(7);
        let mut client = GraphCurrencyClient::new(issuer);
        let currency = client
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        let fork_definition = CurrencyDefinition {
            name: "other season".to_owned(),
            symbol: "OS".to_owned(),
            scale: 0,
            supply: SupplyCap { capped: 100 },
            binding: CurrencyBinding::Graph,
            memo: None,
        };
        let (_, fork) = sign_definition(&key(7), 0, None, &fork_definition, vec![]).unwrap();
        client.observe(fork, Some(fork_definition.body().unwrap()));

        assert!(matches!(
            client.issue(&currency, issuer_id(&key(9)), 1, None),
            Err(ClientError::UnresolvedFork)
        ));
    }

    #[test]
    fn frontier_refuses_a_non_local_author_fork() {
        let mut client = GraphCurrencyClient::new(key(7));
        let first = CurrencyDefinition {
            name: "first".to_owned(),
            symbol: "F".to_owned(),
            scale: 0,
            supply: SupplyCap { capped: 100 },
            binding: CurrencyBinding::Graph,
            memo: None,
        };
        let second = CurrencyDefinition {
            name: "second".to_owned(),
            symbol: "S".to_owned(),
            ..first.clone()
        };
        let (_, first_event) = sign_definition(&key(8), 0, None, &first, vec![]).unwrap();
        let (_, second_event) = sign_definition(&key(8), 0, None, &second, vec![]).unwrap();
        client.observe(first_event, Some(first.body().unwrap()));
        client.observe(second_event, Some(second.body().unwrap()));

        assert!(matches!(
            client.define_currency(
                "local",
                "L",
                0,
                SupplyCap { capped: 10 },
                CurrencyBinding::Graph,
            ),
            Err(ClientError::UnresolvedFork)
        ));
    }

    #[test]
    fn over_cap_issue_is_visible_as_a_void_intent() {
        let mut alice = GraphCurrencyClient::new(key(7));
        let currency = alice
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 4 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        assert_eq!(
            alice
                .issue(&currency, issuer_id(&key(8)), 5, None)
                .unwrap()
                .outcome,
            FoldOutcome::Invalid(crate::currency::fold::InvalidReason::OverCap)
        );
        assert_eq!(alice.supply(&currency).unwrap(), (0, 0, 0));
    }

    #[test]
    fn burn_reduces_holder_balance_and_counted_supply() {
        let mut alice = GraphCurrencyClient::new(key(7));
        let alice_id = issuer_id(&key(7));
        let currency = alice
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        assert_eq!(
            alice.issue(&currency, alice_id, 10, None).unwrap().outcome,
            FoldOutcome::Applied
        );

        assert_eq!(
            alice.burn(&currency, 4).unwrap().outcome,
            FoldOutcome::Applied
        );
        assert_eq!(alice.balance(&currency, &alice_id).unwrap(), 6);
        assert_eq!(alice.supply(&currency).unwrap(), (10, 4, 6));
    }

    #[test]
    fn burn_returns_fold_verdict_for_insufficient_funds_and_rejects_ledger_currency() {
        let mut client = GraphCurrencyClient::new(key(7));
        let graph_currency = client
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        assert_eq!(
            client.burn(&graph_currency, 1).unwrap().outcome,
            FoldOutcome::Invalid(crate::currency::fold::InvalidReason::InsufficientFunds)
        );

        let ledger_currency = client
            .define_currency(
                "anchored",
                "A",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Ledger { ledger: 42 },
            )
            .unwrap();
        assert!(matches!(
            client.burn(&ledger_currency, 1),
            Err(ClientError::NotGraphBound)
        ));
    }

    #[test]
    fn non_issuer_cannot_author_an_issuance() {
        let mut issuer = GraphCurrencyClient::new(key(7));
        let currency = issuer
            .define_currency(
                "season",
                "S",
                0,
                SupplyCap { capped: 100 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        let mut holder = GraphCurrencyClient::new(key(9));
        for (event, body) in issuer.events().iter().cloned().map(|event| {
            let body = issuer.bodies().get(&event.id).cloned();
            (event, body)
        }) {
            holder.observe(event, body);
        }

        assert!(matches!(
            holder.issue(&currency, issuer_id(&key(9)), 1, None),
            Err(ClientError::NotIssuer)
        ));
        assert_eq!(holder.events().len(), 1);
    }

    #[test]
    fn game_prize_pool_awards_and_payment_matching_work_end_to_end() {
        // Oracle: #2041 §9 — issue once to the pool, award the winner with
        // match provenance, and make the applied award discoverable as a payment.
        let mut game = GraphCurrencyClient::new(key(7));
        let pool = issuer_id(&key(7));
        let winner = issuer_id(&key(9));
        let currency = game
            .define_currency(
                "season-coins",
                "SC",
                0,
                SupplyCap { capped: 1_000_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();

        assert_eq!(
            game.issue(&currency, pool, 1_000_000, Some("season pool".to_owned()))
                .unwrap()
                .outcome,
            FoldOutcome::Applied
        );
        let award = game
            .award(&currency, winner, 250, "match:example-42".to_owned())
            .unwrap();

        assert_eq!(award.outcome, FoldOutcome::Applied);
        assert_eq!(game.balance(&currency, &pool).unwrap(), 999_750);
        assert_eq!(game.balance(&currency, &winner).unwrap(), 250);
        assert_eq!(game.supply(&currency).unwrap(), (1_000_000, 0, 1_000_000));
        assert_eq!(
            game.matching_payments(&currency, 250, Some("example-42"))
                .unwrap(),
            vec![award.event_id]
        );
    }

    #[test]
    fn definition_preserves_binding_and_graph_operations_reject_ledger_currency() {
        // Oracle: #2251 §4 — define_currency accepts a binding; graph-only
        // mutation must not pretend to execute a ledger-bound currency.
        let mut client = GraphCurrencyClient::new(key(7));
        let currency = client
            .define_currency(
                "anchored",
                "A",
                2,
                SupplyCap { capped: 1_000 },
                CurrencyBinding::Ledger { ledger: 42 },
            )
            .unwrap();

        assert!(matches!(
            client.issue(&currency, issuer_id(&key(9)), 1, None),
            Err(ClientError::NotGraphBound)
        ));
    }

    #[test]
    fn issue_and_pay_reject_unknown_currency_ids() {
        // Oracle: #2041 §4 — issue and pay report `UnknownCurrency` when the
        // supplied identity has no definition in the client's observed graph.
        let mut client = GraphCurrencyClient::new(key(7));
        let unknown = CurrencyId::from_definition(
            issuer_id(&key(8)),
            &CurrencyDefinition {
                name: "not observed".to_owned(),
                symbol: "NO".to_owned(),
                scale: 0,
                supply: SupplyCap { capped: 100 },
                binding: CurrencyBinding::Graph,
                memo: None,
            },
        )
        .unwrap();

        assert!(matches!(
            client.issue(&unknown, issuer_id(&key(9)), 1, None),
            Err(ClientError::UnknownCurrency)
        ));
        assert!(matches!(
            client.pay(&unknown, issuer_id(&key(9)), 1, None),
            Err(ClientError::UnknownCurrency)
        ));
        assert_eq!(client.events().len(), 0);
    }

    fn shop_with_paying_customer() -> (GraphCurrencyClient, GraphCurrencyClient, CurrencyId) {
        let mut shop = GraphCurrencyClient::new(key(7));
        let customer_id = issuer_id(&key(9));
        let currency = shop
            .define_currency(
                "shop-credits",
                "SC",
                0,
                SupplyCap { capped: 1_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        shop.issue(&currency, customer_id, 1_000, None).unwrap();
        let mut customer = GraphCurrencyClient::new(key(9));
        for event in shop.events().iter().cloned() {
            let body = shop.bodies().get(&event.id).cloned();
            customer.observe(event, body);
        }
        (shop, customer, currency)
    }

    fn copy_new_events(from: &GraphCurrencyClient, to: &mut GraphCurrencyClient) {
        for event in from.events().iter().cloned() {
            let body = from.bodies().get(&event.id).cloned();
            to.observe(event, body);
        }
    }

    #[test]
    fn accept_payment_signs_one_receipt_per_payment_and_moves_no_funds() {
        let (mut shop, mut customer, currency) = shop_with_paying_customer();
        let shop_id = issuer_id(&key(7));
        let customer_id = issuer_id(&key(9));
        let order = customer
            .pay(&currency, shop_id, 40, Some("order-7".to_owned()))
            .unwrap();
        customer
            .pay(&currency, shop_id, 3, Some("order-8".to_owned()))
            .unwrap();
        customer
            .pay(&currency, shop_id, 50, Some("tip".to_owned()))
            .unwrap();
        copy_new_events(&customer, &mut shop);

        let mut offered = Vec::new();
        let accepted = shop
            .accept_payment(&currency, 10, Some("order"), |payment, transfer| {
                offered.push(payment);
                Some(format!("ship:{}", transfer.amount))
            })
            .unwrap();
        assert_eq!(offered, vec![order.event_id]);
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].payment, order.event_id);
        assert_eq!(accepted[0].effect, "ship:40");

        let receipt_event = shop.events().last().unwrap();
        assert_eq!(receipt_event.id, accepted[0].receipt);
        assert_eq!(receipt_event.header.extensions.kind, RECEIPT_KIND);
        assert_eq!(
            shop.fold().outcome(&receipt_event.id),
            Some(FoldOutcome::Ignored)
        );
        assert_eq!(shop.balance(&currency, &shop_id).unwrap(), 93);
        assert_eq!(shop.balance(&currency, &customer_id).unwrap(), 907);
        assert_eq!(shop.supply(&currency).unwrap(), (1_000, 0, 1_000));

        let again = shop
            .accept_payment(&currency, 10, Some("order"), |_, _| {
                panic!("an acknowledged payment must not be offered again")
            })
            .unwrap();
        assert_eq!(again.len(), 0);

        let mut restarted = GraphCurrencyClient::new(key(7));
        copy_new_events(&shop, &mut restarted);
        let after_restart = restarted
            .accept_payment(&currency, 10, Some("order"), |_, _| {
                panic!("a receipt on the chain must survive a restart")
            })
            .unwrap();
        assert_eq!(after_restart.len(), 0);
    }

    #[test]
    fn accept_payment_skips_other_recipients_and_retries_declined_effects() {
        let (mut shop, mut customer, currency) = shop_with_paying_customer();
        let shop_id = issuer_id(&key(7));
        let bystander = issuer_id(&key(11));
        customer
            .pay(&currency, bystander, 60, Some("order-1".to_owned()))
            .unwrap();
        let order = customer
            .pay(&currency, shop_id, 60, Some("order-2".to_owned()))
            .unwrap();
        copy_new_events(&customer, &mut shop);

        let declined = shop
            .accept_payment(&currency, 1, None, |_, _| None)
            .unwrap();
        assert_eq!(declined.len(), 0);
        assert!(
            shop.events()
                .iter()
                .all(|event| event.header.extensions.kind != RECEIPT_KIND)
        );

        let accepted = shop
            .accept_payment(&currency, 1, None, |_, _| Some("granted".to_owned()))
            .unwrap();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].payment, order.event_id);

        assert!(matches!(
            shop.accept_payment(&currency, 1, None, |_, _| Some(String::new())),
            Ok(none) if none.is_empty()
        ));
    }

    #[test]
    fn accept_payment_refuses_an_empty_effect_and_unknown_currency() {
        let (mut shop, mut customer, currency) = shop_with_paying_customer();
        customer
            .pay(&currency, issuer_id(&key(7)), 5, None)
            .unwrap();
        copy_new_events(&customer, &mut shop);
        let before = shop.events().len();
        assert!(matches!(
            shop.accept_payment(&currency, 1, None, |_, _| Some(String::new())),
            Err(ClientError::Token(TokenError::EmptyEffect))
        ));
        assert_eq!(shop.events().len(), before);

        let mut stranger = GraphCurrencyClient::new(key(12));
        assert!(matches!(
            stranger.accept_payment(&currency, 1, None, |_, _| Some("x".to_owned())),
            Err(ClientError::UnknownCurrency)
        ));
    }

    #[test]
    fn a_risk_tier_admits_only_small_unfolded_payments() {
        let (mut shop, mut customer, currency) = shop_with_paying_customer();
        let shop_id = issuer_id(&key(7));
        let first = customer.pay(&currency, shop_id, 40, None).unwrap();
        let small = customer.pay(&currency, shop_id, 5, None).unwrap();
        let large = customer.pay(&currency, shop_id, 50, None).unwrap();
        // The shop sees the later payments but not the first, so their
        // ancestry is missing and the fold holds them pending.
        for event in customer.events().iter().cloned() {
            if event.id != first.event_id {
                let body = customer.bodies().get(&event.id).cloned();
                shop.observe(event, body);
            }
        }
        assert_eq!(
            shop.fold().outcome(&small.event_id),
            Some(FoldOutcome::Pending)
        );

        let folded_only = shop
            .accept_payment(&currency, 1, None, |_, _| Some("ship".to_owned()))
            .unwrap();
        assert_eq!(folded_only.len(), 0);

        let tier = RiskTier { unfolded_below: 10 };
        let accepted = shop
            .accept_payment_tiered(&currency, 1, None, tier, |_, _| Some("ship".to_owned()))
            .unwrap();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].payment, small.event_id);
        assert!(!accepted[0].counted);

        // Once the missing payment arrives, the large one applies and is
        // accepted as counted; the small one is not offered again.
        let body = customer.bodies().get(&first.event_id).cloned();
        let event = customer
            .events()
            .iter()
            .find(|event| event.id == first.event_id)
            .cloned()
            .unwrap();
        shop.observe(event, body);
        let later = shop
            .accept_payment_tiered(&currency, 1, None, tier, |_, _| Some("ship".to_owned()))
            .unwrap();
        let payments: BTreeSet<_> = later.iter().map(|accepted| accepted.payment).collect();
        assert_eq!(payments, BTreeSet::from([first.event_id, large.event_id]));
        assert!(later.iter().all(|accepted| accepted.counted));
    }

    #[test]
    fn a_risk_tier_never_admits_a_judged_payment() {
        let tier = RiskTier {
            unfolded_below: u128::MAX,
        };
        assert!(tier.admits(FoldOutcome::Applied, 1));
        assert!(tier.admits(FoldOutcome::Pending, 1));
        assert!(!RiskTier::FOLDED_ONLY.admits(FoldOutcome::Pending, 1));
        assert!(!tier.admits(FoldOutcome::Ignored, 1));
        assert!(!tier.admits(
            FoldOutcome::Disputed(crate::currency::fold::DisputeReason::ForkedChain),
            1
        ));
    }

    #[test]
    fn worked_example_a_issues_one_hundred_self_tokens_to_another_id() {
        // Oracle: #2041 §8, graph-native variant — Alice defines
        // "alice-credits" at scale 2 capped at 10000 and gives Bob 100.00.
        let mut alice = GraphCurrencyClient::new(key(7));
        let bob = issuer_id(&key(9));
        let currency = alice
            .define_currency(
                "alice-credits",
                "AC",
                2,
                SupplyCap { capped: 10_000 },
                CurrencyBinding::Graph,
            )
            .unwrap();
        let issued = alice
            .issue(&currency, bob, 10_000, Some("welcome".to_owned()))
            .unwrap();
        assert_eq!(issued.outcome, FoldOutcome::Applied);
        assert_eq!(currency.issuer(), issuer_id(&key(7)));

        let mut bob_wallet = GraphCurrencyClient::new(key(9));
        copy_new_events(&alice, &mut bob_wallet);
        assert_eq!(bob_wallet.balance(&currency, &bob).unwrap(), 10_000);
        assert_eq!(bob_wallet.supply(&currency).unwrap(), (10_000, 0, 10_000));
        let snapshot = alice.snapshot(&currency).unwrap();
        assert_eq!((snapshot.issued, snapshot.burned), (10_000, 0));
        assert_ne!(snapshot.frontier.len(), 0);
    }

    #[test]
    fn submit_replays_a_retry_and_refuses_a_reused_id() {
        let (mut shop, mut customer, currency) = shop_with_paying_customer();
        let shop_id = issuer_id(&key(7));
        let request = Hash::digest(b"order-7 checkout");
        let intent = Intent::Pay {
            currency,
            to: shop_id,
            amount: 40,
            memo: Some("order-7".to_owned()),
        };
        let first = customer.submit(request, intent.clone()).unwrap();
        assert_eq!(first.outcome, FoldOutcome::Applied);
        let signed = customer.events().len();

        let retry = customer.submit(request, intent.clone()).unwrap();
        assert_eq!(retry, first);
        assert_eq!(customer.events().len(), signed);
        assert_eq!(customer.balance(&currency, &shop_id).unwrap(), 40);

        let changed = Intent::Pay {
            currency,
            to: shop_id,
            amount: 41,
            memo: Some("order-7".to_owned()),
        };
        assert!(matches!(
            customer.submit(request, changed),
            Err(ClientError::IdempotencyConflict)
        ));
        assert_eq!(customer.events().len(), signed);

        let records: Vec<IdempotencyRecord> = customer.idempotency_records().cloned().collect();
        let mut restarted = GraphCurrencyClient::new(key(9));
        copy_new_events(&customer, &mut restarted);
        for record in records {
            restarted.restore_idempotency(record).unwrap();
        }
        assert_eq!(restarted.submit(request, intent).unwrap(), first);
        assert_eq!(restarted.events().len(), signed);
        assert_eq!(restarted.balance(&currency, &shop_id).unwrap(), 40);

        copy_new_events(&customer, &mut shop);
        assert_eq!(shop.balance(&currency, &shop_id).unwrap(), 40);
    }

    #[test]
    fn submit_binds_nothing_on_a_failed_first_attempt() {
        let (_, mut customer, currency) = shop_with_paying_customer();
        let request = Hash::digest(b"bad issue");
        let not_ours = Intent::Issue {
            currency,
            to: issuer_id(&key(9)),
            amount: 5,
            memo: None,
        };
        assert!(matches!(
            customer.submit(request, not_ours),
            Err(ClientError::NotIssuer)
        ));
        assert_eq!(customer.idempotency_records().count(), 0);

        let burn = Intent::Burn {
            currency,
            amount: 5,
        };
        let burned = customer.submit(request, burn).unwrap();
        assert_eq!(burned.outcome, FoldOutcome::Applied);
        let held = customer.idempotency_records().next().unwrap().clone();
        assert_eq!(held.event_id, burned.event_id);
        assert!(matches!(
            customer.restore_idempotency(IdempotencyRecord {
                event_id: Hash::digest(b"other"),
                ..held.clone()
            }),
            Err(ClientError::IdempotencyConflict)
        ));
        customer.restore_idempotency(held).unwrap();
    }
}
