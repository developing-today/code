//! The ledger-anchored currency client (#2803; spec §4, anchored binding).
//!
//! [`super::client::GraphCurrencyClient`] serves a graph-bound currency from
//! the fold. This client serves a ledger-anchored one through the currency
//! gateway: it signs each request envelope with a device key, signs the graph
//! object the gateway records beside the ledger write with the account key,
//! and checks the gateway's signed receipt. The ledger is truth here, so a
//! refusal (insufficient funds, a cap, an inactive currency) comes back as an
//! error instead of a fold verdict (§4: the two bindings' one visible
//! difference).
//!
//! **Idempotency.** Every mutating call takes a caller-chosen idempotency ID.
//! The first call derives the request's `client_request_id` from it, signs the
//! graph object once, and keeps both in an [`AnchoredRecord`]. A retry with the
//! same ID and the same request resends exactly those, so the gateway answers
//! from its durable intent instead of executing again; reusing the ID for a
//! different request is [`AnchoredError::IdempotencyConflict`]. Persist the
//! records from [`AnchoredCurrencyClient::records`] and restore them with
//! [`AnchoredCurrencyClient::restore`] after a restart, together with the
//! account chain they carry.
//!
//! `convert` executes against a rate authorisation the caller presents; the
//! gateway answers with the conversion's terms and every ledger leg.
//!
//! `accept_payment` checks a payment the payer presents against the ledger:
//! the graph object must verify, and a ledger transfer stamped with it must
//! credit this account's holder account with exactly its amount (§4, anchored
//! binding: the §3 join for one object replaces the fold check).
//!
//! `supply` reads the issuer and burn accounts from the ledger. `snapshot`
//! signs, as the issuer, the anchored `token.snapshot` the gateway builds from
//! its executed objects and the ledger (§1.7, §3), so every §4 function has an
//! anchored form.

use std::collections::BTreeMap;

use id_currency_registry::{AccountKind, Store, account_spec};

use p2panda_core::{Hash, SeqNum, SigningKey};

use crate::chain::Event;
use crate::currency::anchored_root::AccountMap;
use crate::currency::gateway::{
    Convert, CurrencyOp, CurrencyRequest, GatewayError, Issue, RegisterCurrency, Transfer,
    sign_request,
};
use crate::currency::gateway_poc::{GraphLog, Receipt, SignedReceipt, verify_receipt};
use crate::currency::gateway_service::{
    AnchoredRefusal, ConversionPresentation, ConversionResponse, GatewayService, IntentStore,
    ServiceError,
};
use crate::currency::graph::{
    CurrencyBinding, CurrencyDefinition, CurrencyId, RECEIPT_KIND, SupplyCap, TRANSFER_KIND,
    TokenError, TokenIssue, TokenReceipt, TokenTransfer, sign_definition, sign_issue, sign_receipt,
    sign_transfer,
};
use crate::currency::snapshot::{TokenSnapshot, sign_snapshot};
use crate::currency::{IssuerId, author_id, issuer_id};
use crate::currency_poc::ledger::{AccountBalance, LedgerBackend, Transfer as LedgerTransfer};
use crate::directory_auth::Signed;
use crate::hosted_binding::hex_encode;

/// How the client reaches the currency gateway.
///
/// [`GatewayService`] implements it in process; a networked transport carries
/// the same three calls.
pub trait GatewayTransport {
    /// Run one signed request, with the graph object a write op presents.
    ///
    /// # Errors
    ///
    /// The gateway's refusal.
    fn send(
        &mut self,
        signed: &Signed,
        body: &[u8],
        now: u64,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError>;

    /// Record a signed currency definition after its registration.
    ///
    /// # Errors
    ///
    /// The gateway's refusal.
    fn record_definition(&mut self, event: &Event, body: &[u8])
    -> Result<CurrencyId, ServiceError>;

    /// A holder's spendable balance, if the gateway knows the currency and
    /// the holder's account.
    fn holder_balance(&self, currency: &[u8; 32], owner: &str) -> Option<u128>;

    /// Run one signed `convert` request against a presented rate
    /// authorisation.
    ///
    /// # Errors
    ///
    /// The gateway's refusal.
    fn convert(
        &mut self,
        signed: &Signed,
        body: &[u8],
        now: u64,
        presented: &ConversionPresentation,
    ) -> Result<ConversionResponse, ServiceError>;

    /// The ledger a currency is anchored to, if the gateway knows it.
    fn ledger_of(&self, currency: &[u8; 32]) -> Option<u32>;

    /// Every ledger transfer stamped with `stamp` in its `user_data_128`.
    fn stamped_transfers(&self, stamp: u128) -> Vec<LedgerTransfer>;

    /// The issuing account a currency's registration names, if the gateway
    /// knows the currency.
    fn issuer_of(&self, currency: &[u8; 32]) -> Option<String>;

    /// A ledger account's posted totals, if the ledger holds the account.
    fn account_totals(&self, account: u128) -> Option<AccountBalance>;

    /// The unsigned anchored `token.snapshot` body for a currency, built from
    /// the gateway's executed objects and the ledger read at `ledger_pos`.
    /// `named` maps the ledger accounts the gateway does not derive, such as
    /// the fee account (deployment configuration, spec §3).
    ///
    /// # Errors
    ///
    /// The gateway's refusal: the check could not run, or it found a
    /// disagreement.
    fn anchored_snapshot(
        &self,
        currency: &[u8; 32],
        named: &AccountMap,
        ledger_pos: u128,
    ) -> Result<TokenSnapshot, AnchoredRefusal>;
}

impl<B: LedgerBackend, I: IntentStore, R: Store> GatewayTransport for GatewayService<B, I, R> {
    fn send(
        &mut self,
        signed: &Signed,
        body: &[u8],
        now: u64,
        graph: Option<(&Event, &[u8])>,
    ) -> Result<SignedReceipt, ServiceError> {
        self.handle(signed, body, now, graph)
    }

    fn record_definition(
        &mut self,
        event: &Event,
        body: &[u8],
    ) -> Result<CurrencyId, ServiceError> {
        GatewayService::record_definition(self, event, body)
    }

    fn holder_balance(&self, currency: &[u8; 32], owner: &str) -> Option<u128> {
        GatewayService::holder_balance(self, currency, owner)
    }

    fn convert(
        &mut self,
        signed: &Signed,
        body: &[u8],
        now: u64,
        presented: &ConversionPresentation,
    ) -> Result<ConversionResponse, ServiceError> {
        self.handle_convert(signed, body, now, presented)
    }

    fn ledger_of(&self, currency: &[u8; 32]) -> Option<u32> {
        self.registry_record(currency)
            .map(|record| record.ledger_id)
    }

    fn stamped_transfers(&self, stamp: u128) -> Vec<LedgerTransfer> {
        self.backend().transfers_with_user_data_128(stamp)
    }

    fn issuer_of(&self, currency: &[u8; 32]) -> Option<String> {
        self.registry_record(currency)
            .map(|record| record.issuer_id)
    }

    fn account_totals(&self, account: u128) -> Option<AccountBalance> {
        self.backend().account_balance(account)
    }

    fn anchored_snapshot(
        &self,
        currency: &[u8; 32],
        named: &AccountMap,
        ledger_pos: u128,
    ) -> Result<TokenSnapshot, AnchoredRefusal> {
        GatewayService::anchored_snapshot(self, currency, named, ledger_pos)
    }
}

/// Why an anchored call failed.
#[derive(Debug, thiserror::Error)]
pub enum AnchoredError {
    /// The gateway refused the request; for a value op this is the ledger's
    /// verdict.
    #[error(transparent)]
    Service(#[from] ServiceError),
    /// The request envelope could not be built.
    #[error(transparent)]
    Gateway(#[from] GatewayError),
    /// A graph object could not be built or signed.
    #[error(transparent)]
    Token(#[from] TokenError),
    /// The idempotency ID was already used for a different request.
    #[error("idempotency id was already used for a different request")]
    IdempotencyConflict,
    /// The gateway's receipt does not verify against its key, or names
    /// another op or account.
    #[error("the gateway's receipt does not verify")]
    UnverifiedReceipt,
    /// The registration receipt names no ledger to bind the definition to.
    #[error("the registration receipt names no ledger")]
    MissingLedger,
    /// The account chain cannot take another event.
    #[error("the account chain is full")]
    ChainFull,
    /// A presented payment's graph object does not verify.
    #[error(transparent)]
    Chain(#[from] crate::chain::ChainError),
    /// The gateway built no anchored snapshot: the check could not run, or
    /// it found a disagreement between the graph side and the ledger.
    #[error("the gateway built no anchored snapshot: {0:?}")]
    Snapshot(AnchoredRefusal),
}

/// One mutating request and the graph object it presents, kept so a retry
/// resends exactly what the first attempt sent.
#[derive(Clone, Debug)]
pub struct AnchoredRecord {
    /// The caller's idempotency ID.
    pub id: Hash,
    /// The request, including its derived `client_request_id`.
    pub request: CurrencyRequest,
    /// The signed graph object and its body, once signed.
    pub graph: Option<(Event, Vec<u8>)>,
}

/// The outcome of a value op: the gateway's verified receipt and the graph
/// object recorded beside the ledger write.
#[derive(Clone, Debug)]
pub struct AnchoredResult {
    /// The gateway's receipt.
    pub receipt: Receipt,
    /// The graph object's event ID.
    pub graph_object: Hash,
}

/// A payment acknowledged by [`AnchoredCurrencyClient::accept_payment`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchoredPayment {
    /// Event ID of the acknowledged transfer.
    pub payment: Hash,
    /// Event ID of the receipt this client signed for it.
    pub receipt: Hash,
    /// The effect the receipt records.
    pub effect: String,
}

/// A currency's supply as the ledger records it (spec §4 `supply`, anchored
/// binding): what the issuer account has minted, what the burn account has
/// retired, and the difference still held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchoredSupply {
    /// Net units the issuer account has minted.
    pub issued: u128,
    /// Units the burn account has retired.
    pub burned: u128,
    /// `issued - burned`.
    pub supply: u128,
}

/// Why [`AnchoredCurrencyClient::accept_payment`] did not act on a payment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentRefusal {
    /// The object is not a transfer, or its body does not decode.
    NotATransfer,
    /// The transfer is in another currency, to another holder, under the
    /// minimum, or its memo does not match.
    NoMatch,
    /// No ledger transfer stamped with this object credits this holder with
    /// its amount from its author.
    NotOnLedger,
    /// This client already signed a receipt for the payment.
    AlreadyReceipted,
    /// The app declined to take an effect.
    Declined,
}

/// An app-facing client for ledger-anchored currencies over a gateway.
pub struct AnchoredCurrencyClient {
    device_key: ed25519_dalek::SigningKey,
    account_key: SigningKey,
    gateway_key: ed25519_dalek::VerifyingKey,
    chain: Vec<Event>,
    bodies: BTreeMap<Hash, Vec<u8>>,
    records: BTreeMap<Hash, AnchoredRecord>,
    attempts: u64,
}

impl AnchoredCurrencyClient {
    /// A client signing envelopes with `device_key` and graph objects with
    /// `account_key`, trusting receipts signed by `gateway_key`. The device
    /// must already be attached to the account at the gateway.
    #[must_use]
    pub fn new(
        device_key: ed25519_dalek::SigningKey,
        account_key: SigningKey,
        gateway_key: ed25519_dalek::VerifyingKey,
    ) -> Self {
        Self {
            device_key,
            account_key,
            gateway_key,
            chain: Vec::new(),
            bodies: BTreeMap::new(),
            records: BTreeMap::new(),
            attempts: 0,
        }
    }

    /// The account this client acts for, as the gateway names it.
    #[must_use]
    pub fn account(&self) -> String {
        hex_encode(&issuer_id(&self.account_key))
    }

    /// The account's own graph events, in chain order.
    #[must_use]
    pub fn chain(&self) -> &[Event] {
        &self.chain
    }

    /// Every record this client holds, to persist beside the chain.
    pub fn records(&self) -> impl Iterator<Item = &AnchoredRecord> {
        self.records.values()
    }

    /// Restore a persisted record, and the graph object it carries into the
    /// account chain.
    pub fn restore(&mut self, record: AnchoredRecord) {
        if let Some((event, body)) = &record.graph {
            self.restore_event(event.clone(), body.clone());
        }
        self.records.insert(record.id, record);
    }

    /// Restore one of the account's own chain events and its body, such as a
    /// payment receipt, which no request record carries.
    pub fn restore_event(&mut self, event: Event, body: Vec<u8>) {
        if !self.chain.iter().any(|held| held.id == event.id) {
            self.bodies.insert(event.id, body);
            self.chain.push(event);
            self.chain.sort_by_key(|event| event.header.seq_num);
        }
    }

    /// The body this client holds for one of its own chain events.
    #[must_use]
    pub fn body(&self, event: &Hash) -> Option<&[u8]> {
        self.bodies.get(event).map(Vec::as_slice)
    }

    /// Acknowledge a payment the payer presents (spec §4 `accept_payment`,
    /// anchored binding). The graph object must verify; it must be a transfer
    /// in `currency` to this account of at least `min_amount`, whose memo
    /// contains `memo_contains` when given; and a ledger transfer stamped with
    /// it must move exactly its amount from its author's holder account to
    /// this one. Then `effect` is offered the payment, and when it returns the
    /// effect it took, the client signs a `token.receipt` naming it. A payment
    /// this client already receipted is refused, so presenting it twice never
    /// fires an effect twice. Receipts move no funds.
    ///
    /// # Errors
    ///
    /// A presented object that does not verify, or a receipt that cannot be
    /// signed (an empty effect). A payment that verifies but does not qualify
    /// is `Ok(Err(refusal))`.
    #[allow(clippy::too_many_arguments)]
    pub fn accept_payment<F>(
        &mut self,
        gateway: &impl GatewayTransport,
        payment: (&Event, &[u8]),
        currency: &CurrencyId,
        min_amount: u128,
        memo_contains: Option<&str>,
        effect: F,
    ) -> Result<Result<AnchoredPayment, PaymentRefusal>, AnchoredError>
    where
        F: FnOnce(Hash, &TokenTransfer) -> Option<String>,
    {
        let (event, body) = payment;
        let event = crate::chain::decode(&event.bytes)?;
        if event.header.extensions.kind != TRANSFER_KIND
            || event.header.payload_hash != Some(Hash::digest(body))
        {
            return Ok(Err(PaymentRefusal::NotATransfer));
        }
        let Ok(transfer) = TokenTransfer::from_body(body) else {
            return Ok(Err(PaymentRefusal::NotATransfer));
        };
        let me = issuer_id(&self.account_key);
        let qualifies = transfer.currency == currency.compact_hash()
            && transfer.to == me
            && transfer.amount >= min_amount
            && memo_contains.is_none_or(|needle| {
                transfer
                    .memo
                    .as_deref()
                    .is_some_and(|memo| memo.contains(needle))
            });
        if !qualifies {
            return Ok(Err(PaymentRefusal::NoMatch));
        }
        if self.receipted(&event.id) {
            return Ok(Err(PaymentRefusal::AlreadyReceipted));
        }
        let Some(ledger) = gateway.ledger_of(currency.compact_hash().as_bytes()) else {
            return Ok(Err(PaymentRefusal::NotOnLedger));
        };
        let from = account_spec(
            ledger,
            AccountKind::Holder,
            &hex_encode(&author_id(&event)),
            "",
        )
        .id;
        let to = account_spec(ledger, AccountKind::Holder, &self.account(), "").id;
        let posted = gateway
            .stamped_transfers(GraphLog::stamp_of(&event))
            .iter()
            .any(|leg| {
                leg.ledger == ledger
                    && leg.debit_account_id == from
                    && leg.credit_account_id == to
                    && leg.amount == transfer.amount
            });
        if !posted {
            return Ok(Err(PaymentRefusal::NotOnLedger));
        }
        let Some(taken) = effect(event.id, &transfer) else {
            return Ok(Err(PaymentRefusal::Declined));
        };
        let receipt = TokenReceipt {
            payment: event.id,
            effect: taken,
            memo: None,
        };
        let receipt_body = receipt.body()?;
        let (seq, backlink) = self.next_position()?;
        let signed = sign_receipt(&self.account_key, seq, backlink, &receipt, vec![])?;
        let receipt_id = signed.id;
        self.bodies.insert(receipt_id, receipt_body);
        self.chain.push(signed);
        Ok(Ok(AnchoredPayment {
            payment: event.id,
            receipt: receipt_id,
            effect: receipt.effect,
        }))
    }

    /// A currency's supply read from the ledger (spec §4 `supply`, anchored
    /// binding). The issuer account's net debits are what it minted; the
    /// burn account's net credits are what was retired. Unlike the graph
    /// client's fold, this is the authoritative figure for an anchored
    /// currency. `None` when the gateway does not know the currency.
    #[must_use]
    pub fn supply(
        &self,
        gateway: &impl GatewayTransport,
        currency: &CurrencyId,
    ) -> Option<AnchoredSupply> {
        let key = currency.compact_hash();
        let ledger = gateway.ledger_of(key.as_bytes())?;
        let issuer = gateway.issuer_of(key.as_bytes())?;
        let net = |kind, owner: &str, minted: bool| {
            gateway
                .account_totals(account_spec(ledger, kind, owner, "").id)
                .map_or(0, |totals| {
                    if minted {
                        totals.debits_posted.saturating_sub(totals.credits_posted)
                    } else {
                        totals.credits_posted.saturating_sub(totals.debits_posted)
                    }
                })
        };
        let issued = net(AccountKind::Issuer, &issuer, true);
        let burned = net(
            AccountKind::Burn,
            id_currency_registry::PLATFORM_OWNER_ID,
            false,
        );
        Some(AnchoredSupply {
            issued,
            burned,
            supply: issued.saturating_sub(burned),
        })
    }

    /// Whether this client's chain holds a receipt for `payment`.
    fn receipted(&self, payment: &Hash) -> bool {
        self.chain
            .iter()
            .filter(|event| event.header.extensions.kind == RECEIPT_KIND)
            .filter_map(|event| TokenReceipt::from_body(self.bodies.get(&event.id)?).ok())
            .any(|receipt| receipt.payment == *payment)
    }

    /// Register a currency at the gateway and bind its signed definition to
    /// the ledger the registration allocated (spec §4 `define_currency`).
    ///
    /// # Errors
    ///
    /// The gateway's refusal, a receipt that does not verify or names no
    /// ledger, or an idempotency conflict.
    #[allow(clippy::too_many_arguments)]
    pub fn define_currency(
        &mut self,
        gateway: &mut impl GatewayTransport,
        id: Hash,
        name: &str,
        symbol: &str,
        scale: u8,
        cap: u128,
        now: u64,
    ) -> Result<CurrencyId, AnchoredError> {
        let op = CurrencyOp::RegisterCurrency(RegisterCurrency {
            name: name.to_owned(),
            symbol: symbol.to_owned(),
            scale,
            cap,
        });
        let record = self.record_for(id, op)?;
        let receipt = self.send(gateway, &record.request, None, now)?;
        let (event, body) = if let Some(graph) = record.graph {
            graph
        } else {
            let ledger = receipt.ledger_id.ok_or(AnchoredError::MissingLedger)?;
            let definition = CurrencyDefinition {
                name: name.to_owned(),
                symbol: symbol.to_owned(),
                scale,
                supply: SupplyCap { capped: cap },
                binding: CurrencyBinding::Ledger { ledger },
                memo: None,
            };
            let (seq, backlink) = self.next_position()?;
            let (_, event) =
                sign_definition(&self.account_key, seq, backlink, &definition, vec![])?;
            let body = definition.body()?;
            self.keep(id, event.clone(), body.clone());
            (event, body)
        };
        Ok(gateway.record_definition(&event, &body)?)
    }

    /// Mint `amount` of a currency this account issued to `to` (spec §4
    /// `issue`).
    ///
    /// # Errors
    ///
    /// The gateway's refusal (cap, inactive currency, not the issuer), a
    /// receipt that does not verify, or an idempotency conflict.
    #[allow(clippy::too_many_arguments)]
    pub fn issue(
        &mut self,
        gateway: &mut impl GatewayTransport,
        id: Hash,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: Option<String>,
        now: u64,
    ) -> Result<AnchoredResult, AnchoredError> {
        let op = CurrencyOp::Issue(Issue {
            currency: *currency.compact_hash().as_bytes(),
            amount,
            to: hex_encode(&to),
        });
        let record = self.record_for(id, op)?;
        let (event, body) = if let Some(graph) = record.graph.clone() {
            graph
        } else {
            let token = TokenIssue {
                currency: currency.compact_hash(),
                amount,
                to,
                memo,
            };
            let (seq, backlink) = self.next_position()?;
            let event = sign_issue(&self.account_key, seq, backlink, currency, &token, vec![])?;
            let body = token.body()?;
            self.keep(id, event.clone(), body.clone());
            (event, body)
        };
        let receipt = self.send(gateway, &record.request, Some((&event, &body)), now)?;
        Ok(AnchoredResult {
            receipt,
            graph_object: event.id,
        })
    }

    /// Move `amount` from this account to `to` (spec §4 `pay`). The ledger
    /// executes or refuses; a refusal is returned, not signed and left
    /// pending.
    ///
    /// # Errors
    ///
    /// The gateway's refusal (insufficient funds, inactive currency), a
    /// receipt that does not verify, or an idempotency conflict.
    #[allow(clippy::too_many_arguments)]
    pub fn pay(
        &mut self,
        gateway: &mut impl GatewayTransport,
        id: Hash,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: Option<String>,
        now: u64,
    ) -> Result<AnchoredResult, AnchoredError> {
        let op = CurrencyOp::Transfer(Transfer {
            currency: *currency.compact_hash().as_bytes(),
            from: self.account(),
            to: hex_encode(&to),
            amount,
        });
        let record = self.record_for(id, op)?;
        let (event, body) = if let Some(graph) = record.graph.clone() {
            graph
        } else {
            let (seq, backlink) = self.next_position()?;
            let token = TokenTransfer {
                currency: currency.compact_hash(),
                amount,
                to,
                seq_ref: u64::from(seq),
                memo,
                agreement: None,
            };
            let event = sign_transfer(&self.account_key, seq, backlink, &token, vec![])?;
            let body = token.body()?;
            self.keep(id, event.clone(), body.clone());
            (event, body)
        };
        let receipt = self.send(gateway, &record.request, Some((&event, &body)), now)?;
        Ok(AnchoredResult {
            receipt,
            graph_object: event.id,
        })
    }

    /// A prize-pool payment (spec §4 `award`): the same mechanics as
    /// [`Self::pay`], named for operator code.
    ///
    /// # Errors
    ///
    /// As [`Self::pay`].
    #[allow(clippy::too_many_arguments)]
    pub fn award(
        &mut self,
        gateway: &mut impl GatewayTransport,
        id: Hash,
        currency: &CurrencyId,
        to: IssuerId,
        amount: u128,
        memo: String,
        now: u64,
    ) -> Result<AnchoredResult, AnchoredError> {
        self.pay(gateway, id, currency, to, amount, Some(memo), now)
    }

    /// Convert `amount` of `source` held by this account into `dest` under
    /// the rate authorisation in `presented` (spec §4 `convert`, anchored:
    /// one linked ledger chain, all legs or none). A retry with the same ID
    /// is answered from the gateway's intent without moving value twice.
    ///
    /// # Errors
    ///
    /// The gateway's refusal (the authorisation's checks, its cap, short
    /// inventory), a receipt that does not verify, or an idempotency
    /// conflict.
    #[allow(clippy::too_many_arguments)]
    pub fn convert(
        &mut self,
        gateway: &mut impl GatewayTransport,
        id: Hash,
        source: &CurrencyId,
        dest: &CurrencyId,
        amount: u128,
        presented: &ConversionPresentation,
        now: u64,
    ) -> Result<ConversionResponse, AnchoredError> {
        let op = CurrencyOp::Convert(Convert {
            source: *source.compact_hash().as_bytes(),
            dest: *dest.compact_hash().as_bytes(),
            from: self.account(),
            amount,
        });
        let record = self.record_for(id, op)?;
        let (signed, body) = self.envelope(&record.request, now)?;
        let response = gateway.convert(&signed, &body, now, presented)?;
        self.check(&record.request, &response.signed_receipt)?;
        Ok(response)
    }

    /// Sign the anchored snapshot of `currency` as its issuer (spec §4
    /// `snapshot`, anchored binding; §1.7, §3). The gateway builds the body
    /// from its executed objects and the ledger read at `ledger_pos`, and
    /// refuses when the graph side and the ledger disagree, so a signed
    /// snapshot only ever asserts a clean join. The signed event joins this
    /// account's chain; publish it beside the currency's other objects.
    ///
    /// The issuer signs, as on the graph binding. Whether a central
    /// deployment signs with a service ID instead, and how often, stays an
    /// open question of the spec (§7). The ledger position is a caller input
    /// because the ledger seam has no position read yet.
    ///
    /// # Errors
    ///
    /// [`TokenError::IssuerMismatch`] (as [`AnchoredError::Token`]) when this
    /// account did not define the currency, [`AnchoredError::Snapshot`] when
    /// the gateway builds no snapshot, or a body or chain error.
    pub fn snapshot(
        &mut self,
        gateway: &impl GatewayTransport,
        currency: &CurrencyId,
        named: &AccountMap,
        ledger_pos: u128,
    ) -> Result<TokenSnapshot, AnchoredError> {
        if issuer_id(&self.account_key) != currency.issuer() {
            return Err(TokenError::IssuerMismatch.into());
        }
        let snapshot = gateway
            .anchored_snapshot(currency.compact_hash().as_bytes(), named, ledger_pos)
            .map_err(AnchoredError::Snapshot)?;
        let body = snapshot.body()?;
        let (seq, backlink) = self.next_position()?;
        let event = sign_snapshot(
            &self.account_key,
            seq,
            backlink,
            currency,
            &snapshot,
            vec![],
        )?;
        self.bodies.insert(event.id, body);
        self.chain.push(event);
        Ok(snapshot)
    }

    /// A holder's spendable ledger balance (spec §4 `balance`, anchored: a
    /// ledger read). `None` when the gateway knows no such currency or holder
    /// account.
    #[must_use]
    pub fn balance(
        &self,
        gateway: &impl GatewayTransport,
        currency: &CurrencyId,
        of: &IssuerId,
    ) -> Option<u128> {
        gateway.holder_balance(currency.compact_hash().as_bytes(), &hex_encode(of))
    }

    /// The record for `id`: the held one if its request matches `op`, or a
    /// new one with a request ID derived from `id`.
    fn record_for(&mut self, id: Hash, op: CurrencyOp) -> Result<AnchoredRecord, AnchoredError> {
        if let Some(held) = self.records.get(&id) {
            return if held.request.op == op {
                Ok(held.clone())
            } else {
                Err(AnchoredError::IdempotencyConflict)
            };
        }
        let mut prefix = [0u8; 16];
        prefix.copy_from_slice(&id.as_bytes()[..16]);
        let record = AnchoredRecord {
            id,
            request: CurrencyRequest {
                client_request_id: u128::from_be_bytes(prefix),
                op,
            },
            graph: None,
        };
        self.records.insert(id, record.clone());
        Ok(record)
    }

    /// Bind a freshly signed graph object to its record and the chain.
    fn keep(&mut self, id: Hash, event: Event, body: Vec<u8>) {
        self.bodies.insert(event.id, body.clone());
        self.chain.push(event.clone());
        if let Some(record) = self.records.get_mut(&id) {
            record.graph = Some((event, body));
        }
    }

    fn next_position(&self) -> Result<(SeqNum, Option<Hash>), AnchoredError> {
        let seq = SeqNum::try_from(self.chain.len()).map_err(|_| AnchoredError::ChainFull)?;
        Ok((seq, self.chain.last().map(|event| event.id)))
    }

    fn send(
        &mut self,
        gateway: &mut impl GatewayTransport,
        request: &CurrencyRequest,
        graph: Option<(&Event, &[u8])>,
        now: u64,
    ) -> Result<Receipt, AnchoredError> {
        let (signed, body) = self.envelope(request, now)?;
        let receipt = gateway.send(&signed, &body, now, graph)?;
        self.check(request, &receipt)?;
        Ok(receipt.receipt)
    }

    /// Sign the request envelope under a nonce fresh for this attempt.
    fn envelope(
        &mut self,
        request: &CurrencyRequest,
        now: u64,
    ) -> Result<(Signed, Vec<u8>), AnchoredError> {
        self.attempts += 1;
        let nonce = format!("{:032x}-{now}-{}", request.client_request_id, self.attempts);
        Ok(sign_request(&self.device_key, request, now, &nonce)?)
    }

    /// The receipt must verify against the gateway key and answer this op
    /// for this account.
    fn check(
        &self,
        request: &CurrencyRequest,
        receipt: &SignedReceipt,
    ) -> Result<(), AnchoredError> {
        if verify_receipt(&self.gateway_key, receipt)
            && receipt.receipt.op == request.op.name()
            && receipt.receipt.account == self.account()
        {
            Ok(())
        } else {
            Err(AnchoredError::UnverifiedReceipt)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::currency::gateway_service::InMemoryIntentStore;
    use crate::currency_poc::ledger::InMemoryLedger;

    const NOW: u64 = 10_000;

    type Service = GatewayService<InMemoryLedger, InMemoryIntentStore>;

    fn service() -> Service {
        let gateway_key = ed25519_dalek::SigningKey::from_bytes(&[250; 32]);
        GatewayService::open(
            InMemoryLedger::default(),
            gateway_key,
            InMemoryIntentStore::new(),
        )
        .expect("service opens")
    }

    /// A client whose device is attached to its account at the gateway.
    fn client(svc: &mut Service, device: u8, account: u8) -> AnchoredCurrencyClient {
        let device_key = ed25519_dalek::SigningKey::from_bytes(&[device; 32]);
        let account_key = SigningKey::from_bytes(&[account; 32]);
        let client =
            AnchoredCurrencyClient::new(device_key.clone(), account_key, svc.verifying_key());
        svc.attach_device(
            &hex_encode(&device_key.verifying_key().to_bytes()),
            &client.account(),
        );
        client
    }

    fn id(label: &str) -> Hash {
        Hash::digest(label.as_bytes())
    }

    fn account_id(seed: u8) -> IssuerId {
        issuer_id(&SigningKey::from_bytes(&[seed; 32]))
    }

    #[test]
    fn define_issue_and_pay_through_the_gateway() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let currency = issuer
            .define_currency(
                &mut svc,
                id("define"),
                "Alice Credits",
                "AC",
                2,
                10_000,
                NOW,
            )
            .unwrap();

        let issued = issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                100,
                None,
                NOW,
            )
            .unwrap();
        assert_eq!(issued.receipt.op, "issue");
        assert_eq!(issuer.chain().len(), 2);
        assert_eq!(issuer.balance(&svc, &currency, &account_id(22)), Some(100));

        let paid = alice
            .pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                40,
                None,
                NOW,
            )
            .unwrap();
        assert_eq!(paid.receipt.op, "transfer");
        assert_eq!(alice.balance(&svc, &currency, &account_id(22)), Some(60));
        assert_eq!(alice.balance(&svc, &currency, &account_id(33)), Some(40));

        // Retries resend the same request and graph object; nothing moves twice.
        let again = issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                100,
                None,
                NOW,
            )
            .unwrap();
        assert_eq!(again.graph_object, issued.graph_object);
        assert_eq!(again.receipt, issued.receipt);
        let again = alice
            .pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                40,
                None,
                NOW,
            )
            .unwrap();
        assert_eq!(again.receipt, paid.receipt);
        assert_eq!(alice.balance(&svc, &currency, &account_id(22)), Some(60));
        assert_eq!(issuer.chain().len(), 2);
        assert_eq!(alice.chain().len(), 1);

        assert!(matches!(
            alice.pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                41,
                None,
                NOW
            ),
            Err(AnchoredError::IdempotencyConflict)
        ));
    }

    /// The deployment config naming `currency`'s fee account, the one ledger
    /// account the gateway does not derive for the anchored check.
    fn fee_named(svc: &Service, currency: &CurrencyId) -> AccountMap {
        let ledger = svc
            .ledger_of(currency.compact_hash().as_bytes())
            .expect("the gateway knows the currency");
        let fee = account_spec(
            ledger,
            AccountKind::Fee,
            id_currency_registry::PLATFORM_OWNER_ID,
            "",
        )
        .id;
        AccountMap::from([(
            fee,
            crate::currency::anchored_root::LedgerIdentity::Named([0xfe; 32]),
        )])
    }

    #[test]
    fn the_issuer_signs_the_anchored_snapshot_the_gateway_builds() {
        // Oracle: spec §1.7 and §3 — after an issue of 100 to Alice and her
        // payment of 30 to Bob, the ledger and the executed graph objects
        // both hold Alice 70 and Bob 30, so the two roots are the same
        // balance root, and the snapshot carries the ledger position read.
        use crate::currency::snapshot::{SNAPSHOT_KIND, balance_root};

        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                100,
                None,
                NOW,
            )
            .unwrap();
        alice
            .pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                30,
                None,
                NOW,
            )
            .unwrap();
        let named = fee_named(&svc, &currency);

        let snapshot = issuer.snapshot(&svc, &currency, &named, 7).unwrap();
        let expected = balance_root(
            &currency.compact_hash(),
            &[(account_id(22), 70), (account_id(33), 30)],
        );
        assert_eq!(snapshot.currency, currency.compact_hash());
        assert_eq!((snapshot.issued, snapshot.burned), (100, 0));
        assert_eq!(snapshot.balance_root, expected);
        assert_eq!(snapshot.ledger_pos, Some(7));
        assert_eq!(snapshot.ledger_accounts_root, Some(expected));

        let signed = issuer.chain().last().expect("the snapshot is on the chain");
        assert_eq!(issuer.chain().len(), 3);
        assert_eq!(signed.header.extensions.kind, SNAPSHOT_KIND);
        assert_eq!(author_id(signed), account_id(11));
        let body = issuer.body(&signed.id).expect("the body is kept");
        assert_eq!(TokenSnapshot::from_body(body).unwrap(), snapshot);
    }

    #[test]
    fn only_the_issuer_signs_and_a_refused_check_signs_nothing() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                100,
                None,
                NOW,
            )
            .unwrap();
        let named = fee_named(&svc, &currency);

        assert!(matches!(
            alice.snapshot(&svc, &currency, &named, 7),
            Err(AnchoredError::Token(TokenError::IssuerMismatch))
        ));
        assert!(alice.chain().is_empty());

        // Without the fee account named, the root check finds an unmapped
        // account and the gateway builds no snapshot.
        assert!(matches!(
            issuer.snapshot(&svc, &currency, &AccountMap::new(), 7),
            Err(AnchoredError::Snapshot(AnchoredRefusal::Roots(_)))
        ));
        assert_eq!(issuer.chain().len(), 2);
    }

    #[test]
    fn worked_example_a_issues_one_hundred_self_tokens_to_another_id() {
        // Oracle: #2041 §8, anchored variant — Alice defines
        // "alice-credits" at scale 2 capped at 10000 and gives Bob 100.00.
        let mut svc = service();
        let mut alice = client(&mut svc, 1, 7);
        let bob = account_id(9);
        let currency = alice
            .define_currency(
                &mut svc,
                id("define"),
                "alice-credits",
                "AC",
                2,
                10_000,
                NOW,
            )
            .unwrap();
        assert_eq!(currency.issuer(), account_id(7));
        alice
            .issue(
                &mut svc,
                id("welcome"),
                &currency,
                bob,
                10_000,
                Some("welcome".to_owned()),
                NOW,
            )
            .unwrap();

        assert_eq!(alice.balance(&svc, &currency, &bob), Some(10_000));
        assert_eq!(
            alice.supply(&svc, &currency),
            Some(AnchoredSupply {
                issued: 10_000,
                burned: 0,
                supply: 10_000,
            })
        );
        let named = fee_named(&svc, &currency);
        let snapshot = alice.snapshot(&svc, &currency, &named, 1).unwrap();
        assert_eq!((snapshot.issued, snapshot.burned), (10_000, 0));
        assert_ne!(snapshot.frontier.len(), 0);
    }

    #[test]
    fn game_prize_pool_awards_and_the_winner_accepts_the_award() {
        // Oracle: #2041 §9, anchored variant — issue once to the pool,
        // award the winner with match provenance, and the winner finds the
        // award on the ledger as a payment matching the match ID.
        let mut svc = service();
        let mut game = client(&mut svc, 1, 7);
        let mut winner = client(&mut svc, 2, 9);
        let pool = account_id(7);
        let currency = game
            .define_currency(
                &mut svc,
                id("define"),
                "season-coins",
                "SC",
                0,
                1_000_000,
                NOW,
            )
            .unwrap();
        game.issue(
            &mut svc,
            id("pool"),
            &currency,
            pool,
            1_000_000,
            Some("season pool".to_owned()),
            NOW,
        )
        .unwrap();
        let award = game
            .award(
                &mut svc,
                id("match:example-42"),
                &currency,
                account_id(9),
                250,
                "match:example-42".to_owned(),
                NOW,
            )
            .unwrap();

        assert_eq!(game.balance(&svc, &currency, &pool), Some(999_750));
        assert_eq!(game.balance(&svc, &currency, &account_id(9)), Some(250));
        assert_eq!(
            game.supply(&svc, &currency),
            Some(AnchoredSupply {
                issued: 1_000_000,
                burned: 0,
                supply: 1_000_000,
            })
        );
        let (event, body) = presented(&game, award.graph_object);
        let accepted = winner
            .accept_payment(
                &svc,
                (&event, &body),
                &currency,
                250,
                Some("example-42"),
                |_, _| Some("prize recorded".to_owned()),
            )
            .unwrap()
            .expect("the award is on the ledger");
        assert_eq!(accepted.payment, award.graph_object);
    }

    /// The payment event and body Alice's chain holds for `paid`.
    fn presented(payer: &AnchoredCurrencyClient, paid: Hash) -> (Event, Vec<u8>) {
        let event = payer
            .chain()
            .iter()
            .find(|event| event.id == paid)
            .cloned()
            .expect("payer holds the event");
        let body = payer.body(&paid).expect("payer holds the body").to_vec();
        (event, body)
    }

    #[test]
    fn a_posted_payment_is_receipted_once_and_others_are_refused() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let mut bob = client(&mut svc, 3, 33);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        let other = issuer
            .define_currency(&mut svc, id("define other"), "Other", "O", 0, 1_000, NOW)
            .unwrap();
        issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                100,
                None,
                NOW,
            )
            .unwrap();
        let paid = alice
            .pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                30,
                Some("order 7".into()),
                NOW,
            )
            .unwrap()
            .graph_object;
        let (event, body) = presented(&alice, paid);

        // The wrong currency, too small an amount or a missing memo never match.
        let mut fired = 0;
        for (want, min, memo) in [
            (&other, 30, None),
            (&currency, 31, None),
            (&currency, 30, Some("order 8")),
        ] {
            let refused = bob
                .accept_payment(&svc, (&event, &body), want, min, memo, |_, _| {
                    fired += 1;
                    Some("shipped".into())
                })
                .unwrap();
            assert_eq!(refused.unwrap_err(), PaymentRefusal::NoMatch);
        }
        // A payment to someone else is not this client's to acknowledge.
        let refused = issuer
            .accept_payment(&svc, (&event, &body), &currency, 1, None, |_, _| {
                Some("shipped".into())
            })
            .unwrap();
        assert_eq!(refused.unwrap_err(), PaymentRefusal::NoMatch);
        // The payee may decline; nothing is signed then.
        let declined = bob
            .accept_payment(&svc, (&event, &body), &currency, 30, None, |_, _| None)
            .unwrap();
        assert_eq!(declined.unwrap_err(), PaymentRefusal::Declined);
        assert_eq!(bob.chain().len(), 0);

        let accepted = bob
            .accept_payment(
                &svc,
                (&event, &body),
                &currency,
                30,
                Some("order 7"),
                |payment, transfer| {
                    fired += 1;
                    assert_eq!(payment, paid);
                    assert_eq!(transfer.amount, 30);
                    Some("shipped order 7".into())
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(accepted.payment, paid);
        assert_eq!(accepted.effect, "shipped order 7");
        assert_eq!(bob.chain().len(), 1);
        assert_eq!(bob.chain()[0].id, accepted.receipt);
        assert_eq!(fired, 1);

        // Presenting it again fires nothing.
        let again = bob
            .accept_payment(&svc, (&event, &body), &currency, 30, None, |_, _| {
                fired += 1;
                Some("shipped twice".into())
            })
            .unwrap();
        assert_eq!(again.unwrap_err(), PaymentRefusal::AlreadyReceipted);
        assert_eq!(fired, 1);
        assert_eq!(bob.chain().len(), 1);
    }

    #[test]
    fn a_payment_the_ledger_refused_is_not_acknowledged() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let mut bob = client(&mut svc, 3, 33);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                10,
                None,
                NOW,
            )
            .unwrap();
        // Alice signs a payment the ledger refuses as an overdraft.
        assert!(
            alice
                .pay(
                    &mut svc,
                    id("too much"),
                    &currency,
                    account_id(33),
                    50,
                    None,
                    NOW
                )
                .is_err()
        );
        let unposted = alice.chain()[0].id;
        let (event, body) = presented(&alice, unposted);
        let refused = bob
            .accept_payment(&svc, (&event, &body), &currency, 50, None, |_, _| {
                Some("shipped".into())
            })
            .unwrap();
        assert_eq!(refused.unwrap_err(), PaymentRefusal::NotOnLedger);
        assert_eq!(bob.chain().len(), 0);
    }

    #[test]
    fn supply_is_read_from_the_ledger_and_unmoved_by_transfers() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        let none = AnchoredSupply {
            issued: 0,
            burned: 0,
            supply: 0,
        };
        assert_eq!(issuer.supply(&svc, &currency), Some(none));
        for (label, to, amount) in [("one", 22, 100), ("two", 33, 25)] {
            issuer
                .issue(
                    &mut svc,
                    id(label),
                    &currency,
                    account_id(to),
                    amount,
                    None,
                    NOW,
                )
                .unwrap();
        }
        alice
            .pay(
                &mut svc,
                id("pay"),
                &currency,
                account_id(33),
                40,
                None,
                NOW,
            )
            .unwrap();
        let expected = AnchoredSupply {
            issued: 125,
            burned: 0,
            supply: 125,
        };
        assert_eq!(issuer.supply(&svc, &currency), Some(expected));
        assert_eq!(alice.supply(&svc, &currency), Some(expected));

        // A currency defined at another gateway is unknown here.
        let mut elsewhere = service();
        let mut other = client(&mut elsewhere, 4, 44);
        let unknown = other
            .define_currency(&mut elsewhere, id("elsewhere"), "Other", "O", 0, 10, NOW)
            .unwrap();
        assert_eq!(alice.supply(&svc, &unknown), None);
    }

    #[test]
    fn a_ledger_refusal_is_returned_and_replayed_on_retry() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let mut alice = client(&mut svc, 2, 22);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                10,
                None,
                NOW,
            )
            .unwrap();

        assert!(matches!(
            alice.pay(
                &mut svc,
                id("too much"),
                &currency,
                account_id(33),
                50,
                None,
                NOW
            ),
            Err(AnchoredError::Service(ServiceError::Cluster(_)))
        ));
        assert!(matches!(
            alice.pay(
                &mut svc,
                id("too much"),
                &currency,
                account_id(33),
                50,
                None,
                NOW
            ),
            Err(AnchoredError::Service(ServiceError::StoredVerdict(_)))
        ));
        alice
            .pay(
                &mut svc,
                id("fits"),
                &currency,
                account_id(33),
                10,
                None,
                NOW,
            )
            .unwrap();
        assert_eq!(alice.balance(&svc, &currency, &account_id(33)), Some(10));
    }

    #[test]
    fn convert_runs_one_chain_and_answers_a_retry_from_the_intent() {
        use crate::currency::conversion::PresentedObject;
        use crate::currency::gateway_service::ConversionOutcome;
        use crate::currency::{AuthorisedCallers, RateAuthorisation, sign_authorisation};

        let mut svc = service();
        let mut dollar_issuer = client(&mut svc, 1, 11);
        let mut euro_issuer = client(&mut svc, 5, 55);
        let mut alice = client(&mut svc, 2, 22);
        let dollar = dollar_issuer
            .define_currency(&mut svc, id("dollar"), "Dollar", "DOLR", 2, 1_000_000, NOW)
            .unwrap();
        let euro = euro_issuer
            .define_currency(&mut svc, id("euro"), "Euro", "EURO", 2, 1_000_000, NOW)
            .unwrap();
        dollar_issuer
            .issue(
                &mut svc,
                id("to alice"),
                &dollar,
                account_id(22),
                10_000,
                None,
                NOW,
            )
            .unwrap();
        euro_issuer
            .issue(
                &mut svc,
                id("inventory"),
                &euro,
                account_id(55),
                5_000,
                None,
                NOW,
            )
            .unwrap();

        // The EURO issuer offers 0.9 EURO per DOLR with a 1% fee.
        let auth = RateAuthorisation {
            authorisation_id: 7,
            version: 1,
            issuer_id: account_id(55),
            source_ledger: hex_encode(dollar.compact_hash().as_bytes()),
            dest_ledger: hex_encode(euro.compact_hash().as_bytes()),
            rate_num: 9,
            rate_den: 10,
            min_amount: 10,
            max_amount: 5_000,
            total_cap: 3_000,
            authorised_callers: AuthorisedCallers::Any,
            not_before: 0,
            expires_at: 4_102_444_800,
            reversal_window_secs: None,
            fee_bps: Some(100),
        };
        let lp_chain = euro_issuer.chain();
        let event = sign_authorisation(
            &SigningKey::from_bytes(&[55; 32]),
            u32::try_from(lp_chain.len()).unwrap(),
            lp_chain.last().map(|event| event.id),
            &auth,
            vec![],
        )
        .unwrap();
        let presented = ConversionPresentation {
            issuer: auth.issuer_id,
            authorisation_id: auth.authorisation_id,
            authorisations: vec![PresentedObject {
                event,
                body: auth.body().unwrap(),
            }],
            revokes: Vec::new(),
            quote_id: None,
            reversal_of: None,
        };

        let response = alice
            .convert(
                &mut svc,
                id("convert"),
                &dollar,
                &euro,
                1_000,
                &presented,
                NOW,
            )
            .unwrap();
        assert_eq!(
            response.conversion_receipt.outcome,
            ConversionOutcome::Posted
        );
        assert_eq!(response.conversion_receipt.amount_out, 900);
        assert_eq!(alice.balance(&svc, &dollar, &account_id(22)), Some(8_990));
        assert_eq!(alice.balance(&svc, &euro, &account_id(22)), Some(900));

        let retried = alice
            .convert(
                &mut svc,
                id("convert"),
                &dollar,
                &euro,
                1_000,
                &presented,
                NOW + 1,
            )
            .unwrap();
        assert_eq!(
            retried.conversion_receipt.conversion_id,
            response.conversion_receipt.conversion_id
        );
        assert_eq!(alice.balance(&svc, &euro, &account_id(22)), Some(900));
    }

    #[test]
    fn restored_records_keep_retries_idempotent_after_a_restart() {
        let mut svc = service();
        let mut issuer = client(&mut svc, 1, 11);
        let currency = issuer
            .define_currency(&mut svc, id("define"), "Coins", "C", 0, 1_000, NOW)
            .unwrap();
        let first = issuer
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                10,
                None,
                NOW,
            )
            .unwrap();
        let saved: Vec<AnchoredRecord> = issuer.records().cloned().collect();

        let mut restarted = client(&mut svc, 1, 11);
        for record in saved {
            restarted.restore(record);
        }
        assert_eq!(restarted.chain().len(), 2);
        let retried = restarted
            .issue(
                &mut svc,
                id("issue"),
                &currency,
                account_id(22),
                10,
                None,
                NOW + 1,
            )
            .unwrap();
        assert_eq!(retried.graph_object, first.graph_object);
        assert_eq!(
            restarted.balance(&svc, &currency, &account_id(22)),
            Some(10)
        );

        let next = restarted
            .issue(
                &mut svc,
                id("issue 2"),
                &currency,
                account_id(22),
                5,
                None,
                NOW + 1,
            )
            .unwrap();
        let last = restarted.chain().last().unwrap();
        assert_eq!(last.id, next.graph_object);
        assert_eq!(last.header.seq_num, 2);
        assert_eq!(
            restarted.balance(&svc, &currency, &account_id(22)),
            Some(15)
        );
    }
}
