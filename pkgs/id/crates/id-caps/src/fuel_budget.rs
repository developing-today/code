//! Metered fuel budget lifecycle: quote, reserve, execute, settle
//! (#22100, IDEA-0046; design: `pkgs/id/book/research/tokens.md`,
//! "Proposed fuel budget").
//!
//! [`crate::account_quota`] meters a *rate*: how much fuel an account
//! may burn per second. It grants no withdrawal authority. This module
//! is the other half the research note asks for: spendable units bound
//! to an explicitly issued grant, moved through four phases.
//!
//! - **Quote.** A [`FuelQuote`] names the app digest, executor, payer,
//!   allowed effect classes, the guest and host unit maxima, the trap
//!   charge, the schedule version and an expiry.
//! - **Reserve.** [`FuelLedger::reserve`] checks the grant (expiry,
//!   revocation of it or any ancestor, executor, payer, effect classes)
//!   and moves the quote's maxima from available to reserved before any
//!   effect is admitted. A grant can be [split](FuelLedger::split) into
//!   child grants that only narrow, and the split debits the parent.
//! - **Execute.** Happens outside this module; the caller measures.
//! - **Settle.** [`FuelLedger::settle`] debits at most the reservation
//!   per resource, releases the remainder and returns a
//!   [`SettlementReceipt`] committing reserved versus actual debits and
//!   the effect receipt hashes.
//!
//! Every operation is keyed by an invocation ID and is idempotent: the
//! same request returns the recorded result, and a conflicting reuse of
//! the ID is refused. A refused operation changes nothing, so it makes
//! zero debits. On a trap the guest debit is the quote's trap charge,
//! never a measured instruction count, because Wasmtime accounting on
//! trap may be inexact.
//!
//! Like the other ledgers in this crate, nothing reads a clock: every
//! operation takes `now_ms` from the caller. No transport, signature
//! or persistence is attached yet; this is the pure contract a host
//! and a durable store build on.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// A priced execution quote, bound to one payer and one executor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FuelQuote {
    /// Stable identity of this quote.
    pub quote_id: String,
    /// Digest of the app the quote prices.
    pub app_digest: String,
    /// Executor that will run the call.
    pub executor: String,
    /// Account that pays.
    pub payer: String,
    /// Host effect classes the call may use.
    pub effect_classes: BTreeSet<String>,
    /// Maximum guest (Wasm fuel) units.
    pub max_guest_units: u64,
    /// Maximum priced host-effect units.
    pub max_host_units: u64,
    /// Guest units charged if the guest traps; at most `max_guest_units`.
    pub trap_guest_charge: u64,
    /// Price schedule version the quote was made under.
    pub schedule_version: u32,
    /// Quote expiry, in milliseconds since the Unix epoch.
    pub expires_at_ms: u64,
}

impl FuelQuote {
    /// Total units the quote reserves.
    const fn reserve_total(&self) -> Option<u64> {
        self.max_guest_units.checked_add(self.max_host_units)
    }
}

/// How the executed call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionOutcome {
    /// The guest returned normally; measured units are billed.
    Succeeded,
    /// The guest trapped; the quote's trap charge is billed for guest units.
    Trapped,
    /// The call was never started; nothing is billed.
    NotStarted,
}

/// What the executor measured for one invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    /// How the call ended.
    pub outcome: ExecutionOutcome,
    /// Measured guest units. Ignored unless the outcome is `Succeeded`.
    pub guest_units: u64,
    /// Priced host-effect units actually incurred.
    pub host_units: u64,
    /// Hashes of the effect receipts the call produced.
    pub effect_receipts: Vec<String>,
}

/// The committed record of one settled invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettlementReceipt {
    /// Invocation the receipt settles.
    pub invocation_id: String,
    /// Grant the units were reserved against.
    pub grant_id: String,
    /// Paying account.
    pub payer: String,
    /// Quote the reservation used.
    pub quote_id: String,
    /// App digest from the quote.
    pub app_digest: String,
    /// Schedule version from the quote.
    pub schedule_version: u32,
    /// Reserved guest units.
    pub reserved_guest: u64,
    /// Reserved host units.
    pub reserved_host: u64,
    /// Debited guest units.
    pub debited_guest: u64,
    /// Debited host units.
    pub debited_host: u64,
    /// Units returned to the grant.
    pub released: u64,
    /// How the call ended.
    pub outcome: ExecutionOutcome,
    /// Effect receipt hashes committed with the debit.
    pub effect_receipts: Vec<String>,
}

impl SettlementReceipt {
    /// Total units reserved across guest and host budgets.
    #[must_use]
    pub const fn reserved_total(&self) -> u128 {
        self.reserved_guest as u128 + self.reserved_host as u128
    }

    /// Total units debited across guest and host budgets.
    #[must_use]
    pub const fn debited_total(&self) -> u128 {
        self.debited_guest as u128 + self.debited_host as u128
    }
}

/// A spendable grant. A child grant only narrows its parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetGrant {
    /// Stable identity of the grant.
    pub grant_id: String,
    /// Parent grant, for a split child.
    pub parent: Option<String>,
    /// Account the units belong to.
    pub payer: String,
    /// Executor the grant may be spent at; `None` means any executor.
    pub executor: Option<String>,
    /// Effect classes the grant may pay for.
    pub effect_classes: BTreeSet<String>,
    /// Expiry, in milliseconds since the Unix epoch.
    pub expires_at_ms: u64,
    /// Whether this grant itself was revoked.
    pub revoked: bool,
}

/// Balances of one grant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantBalance {
    /// Units that may still be reserved or split.
    pub available: u64,
    /// Units held by open reservations.
    pub reserved: u64,
    /// Units debited by settled invocations.
    pub consumed: u64,
}

impl GrantBalance {
    /// Total units accounted across available, reserved, and consumed buckets.
    #[must_use]
    pub const fn total(&self) -> u128 {
        self.available as u128 + self.reserved as u128 + self.consumed as u128
    }

    /// Whether no units remain available to reserve or split.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        self.available == 0
    }
}

/// A refused operation. A refusal changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetRefusal {
    /// No grant has this ID.
    UnknownGrant(String),
    /// A grant with this ID already exists.
    DuplicateGrant(String),
    /// The grant, or one of its ancestors, is revoked.
    Revoked(String),
    /// The grant or the quote has expired.
    Expired,
    /// The quote is for another executor than the grant allows.
    WrongExecutor,
    /// The quote's payer does not own the grant.
    WrongPayer,
    /// The quote or child asks for an effect class the grant lacks.
    EffectNotAllowed(String),
    /// A child would widen its parent (executor or expiry).
    Widening,
    /// The grant does not have enough available units.
    Insufficient {
        /// Units needed.
        needed: u64,
        /// Units available.
        available: u64,
    },
    /// The quote is malformed (trap charge above the guest maximum, or overflow).
    InvalidQuote,
    /// No open or settled invocation has this ID.
    UnknownInvocation(String),
    /// The invocation ID was reused with different contents.
    Conflict(String),
    /// A measured debit exceeds what was reserved.
    OverReserve,
}

impl std::fmt::Display for BudgetRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownGrant(id) => write!(f, "unknown grant {id}"),
            Self::DuplicateGrant(id) => write!(f, "grant {id} already exists"),
            Self::Revoked(id) => write!(f, "grant {id} is revoked"),
            Self::Expired => write!(f, "grant or quote has expired"),
            Self::WrongExecutor => write!(f, "quote is for an executor the grant does not allow"),
            Self::WrongPayer => write!(f, "quote payer does not own the grant"),
            Self::EffectNotAllowed(class) => write!(f, "effect class {class} is not allowed"),
            Self::Widening => write!(f, "a child grant may only narrow its parent"),
            Self::Insufficient { needed, available } => {
                write!(f, "needs {needed} units, {available} available")
            }
            Self::InvalidQuote => write!(f, "quote is malformed"),
            Self::UnknownInvocation(id) => write!(f, "unknown invocation {id}"),
            Self::Conflict(id) => write!(f, "invocation {id} was reused with different contents"),
            Self::OverReserve => write!(f, "debit exceeds the reservation"),
        }
    }
}

impl std::error::Error for BudgetRefusal {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reservation {
    grant_id: String,
    quote: FuelQuote,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settled {
    measurement: Measurement,
    receipt: SettlementReceipt,
}

/// The ledger of grants, open reservations and settlement receipts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FuelLedger {
    grants: BTreeMap<String, (BudgetGrant, GrantBalance)>,
    open: BTreeMap<String, Reservation>,
    settled: BTreeMap<String, Settled>,
}

impl FuelLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Current balances of a grant.
    #[must_use]
    pub fn balance(&self, grant_id: &str) -> Option<GrantBalance> {
        self.grants.get(grant_id).map(|(_, balance)| *balance)
    }

    /// Number of grants tracked in the ledger.
    #[must_use]
    pub fn grant_count(&self) -> usize {
        self.grants.len()
    }

    /// Number of currently open reservations.
    #[must_use]
    pub fn open_reservation_count(&self) -> usize {
        self.open.len()
    }

    /// Number of settled invocations recorded in the ledger.
    #[must_use]
    pub fn settled_count(&self) -> usize {
        self.settled.len()
    }

    /// Whether `invocation_id` currently holds an open reservation.
    #[must_use]
    pub fn has_open_reservation(&self, invocation_id: &str) -> bool {
        self.open.contains_key(invocation_id)
    }

    /// Look up the committed receipt for a settled invocation.
    #[must_use]
    pub fn receipt(&self, invocation_id: &str) -> Option<&SettlementReceipt> {
        self.settled.get(invocation_id).map(|done| &done.receipt)
    }

    /// Issue a root grant with `amount` available units.
    pub fn issue(&mut self, grant: BudgetGrant, amount: u64) -> Result<(), BudgetRefusal> {
        if self.grants.contains_key(&grant.grant_id) {
            return Err(BudgetRefusal::DuplicateGrant(grant.grant_id));
        }
        if grant.parent.is_some() {
            return Err(BudgetRefusal::Widening);
        }
        let balance = GrantBalance {
            available: amount,
            ..GrantBalance::default()
        };
        self.grants.insert(grant.grant_id.clone(), (grant, balance));
        Ok(())
    }

    /// Split `amount` units from `child.parent` into a new, narrower child grant.
    ///
    /// The child must have the parent's payer, the same or a narrower
    /// executor, a subset of its effect classes and an expiry no later
    /// than the parent's. The parent's available units are debited.
    pub fn split(
        &mut self,
        child: BudgetGrant,
        amount: u64,
        now_ms: u64,
    ) -> Result<(), BudgetRefusal> {
        if self.grants.contains_key(&child.grant_id) {
            return Err(BudgetRefusal::DuplicateGrant(child.grant_id));
        }
        let parent_id = child.parent.clone().ok_or(BudgetRefusal::Widening)?;
        self.check_live(&parent_id, now_ms)?;
        let (parent, parent_balance) = self
            .grants
            .get(&parent_id)
            .ok_or_else(|| BudgetRefusal::UnknownGrant(parent_id.clone()))?;
        if child.payer != parent.payer {
            return Err(BudgetRefusal::WrongPayer);
        }
        if let Some(class) = child
            .effect_classes
            .difference(&parent.effect_classes)
            .next()
        {
            return Err(BudgetRefusal::EffectNotAllowed(class.clone()));
        }
        let executor_narrows = match (&parent.executor, &child.executor) {
            (None, _) => true,
            (Some(parent), Some(child)) => parent == child,
            (Some(_), None) => false,
        };
        if !executor_narrows || child.expires_at_ms > parent.expires_at_ms {
            return Err(BudgetRefusal::Widening);
        }
        if amount > parent_balance.available {
            return Err(BudgetRefusal::Insufficient {
                needed: amount,
                available: parent_balance.available,
            });
        }
        if let Some((_, balance)) = self.grants.get_mut(&parent_id) {
            balance.available -= amount;
        }
        let balance = GrantBalance {
            available: amount,
            ..GrantBalance::default()
        };
        self.grants.insert(child.grant_id.clone(), (child, balance));
        Ok(())
    }

    /// Revoke a grant. Its descendants can no longer reserve or split.
    pub fn revoke(&mut self, grant_id: &str) -> Result<(), BudgetRefusal> {
        let (grant, _) = self
            .grants
            .get_mut(grant_id)
            .ok_or_else(|| BudgetRefusal::UnknownGrant(grant_id.to_owned()))?;
        grant.revoked = true;
        Ok(())
    }

    /// Reserve the quote's maxima against a grant before admitting the call.
    ///
    /// Repeating the same `(invocation_id, grant_id, quote)` is a no-op;
    /// reusing the invocation ID with anything else is a conflict.
    pub fn reserve(
        &mut self,
        invocation_id: &str,
        grant_id: &str,
        quote: &FuelQuote,
        now_ms: u64,
    ) -> Result<(), BudgetRefusal> {
        let request = Reservation {
            grant_id: grant_id.to_owned(),
            quote: quote.clone(),
        };
        if let Some(existing) = self.open.get(invocation_id) {
            return if *existing == request {
                Ok(())
            } else {
                Err(BudgetRefusal::Conflict(invocation_id.to_owned()))
            };
        }
        if self.settled.contains_key(invocation_id) {
            return Err(BudgetRefusal::Conflict(invocation_id.to_owned()));
        }
        let total = quote.reserve_total().ok_or(BudgetRefusal::InvalidQuote)?;
        if quote.trap_guest_charge > quote.max_guest_units {
            return Err(BudgetRefusal::InvalidQuote);
        }
        if quote.expires_at_ms <= now_ms {
            return Err(BudgetRefusal::Expired);
        }
        self.check_live(grant_id, now_ms)?;
        let (grant, balance) = self
            .grants
            .get(grant_id)
            .ok_or_else(|| BudgetRefusal::UnknownGrant(grant_id.to_owned()))?;
        if quote.payer != grant.payer {
            return Err(BudgetRefusal::WrongPayer);
        }
        if grant
            .executor
            .as_ref()
            .is_some_and(|executor| *executor != quote.executor)
        {
            return Err(BudgetRefusal::WrongExecutor);
        }
        if let Some(class) = quote
            .effect_classes
            .difference(&grant.effect_classes)
            .next()
        {
            return Err(BudgetRefusal::EffectNotAllowed(class.clone()));
        }
        if total > balance.available {
            return Err(BudgetRefusal::Insufficient {
                needed: total,
                available: balance.available,
            });
        }
        let new_reserved = balance
            .reserved
            .checked_add(total)
            .ok_or(BudgetRefusal::InvalidQuote)?;
        if let Some((_, balance)) = self.grants.get_mut(grant_id) {
            balance.available -= total;
            balance.reserved = new_reserved;
        }
        self.open.insert(invocation_id.to_owned(), request);
        Ok(())
    }

    /// Settle an invocation: debit at most its reservation and release the rest.
    ///
    /// Settling again with the same measurement returns the same receipt;
    /// a different measurement for a settled invocation is a conflict.
    pub fn settle(
        &mut self,
        invocation_id: &str,
        measurement: &Measurement,
    ) -> Result<SettlementReceipt, BudgetRefusal> {
        if let Some(done) = self.settled.get(invocation_id) {
            return if done.measurement == *measurement {
                Ok(done.receipt.clone())
            } else {
                Err(BudgetRefusal::Conflict(invocation_id.to_owned()))
            };
        }
        let reservation = self
            .open
            .get(invocation_id)
            .ok_or_else(|| BudgetRefusal::UnknownInvocation(invocation_id.to_owned()))?;
        let quote = &reservation.quote;
        let (debited_guest, debited_host) = match measurement.outcome {
            ExecutionOutcome::Succeeded => (measurement.guest_units, measurement.host_units),
            ExecutionOutcome::Trapped => (quote.trap_guest_charge, measurement.host_units),
            ExecutionOutcome::NotStarted => (0, 0),
        };
        if debited_guest > quote.max_guest_units || debited_host > quote.max_host_units {
            return Err(BudgetRefusal::OverReserve);
        }
        // Both debits are bounded by their maxima, whose sum did not overflow.
        let total = quote.max_guest_units + quote.max_host_units;
        let debit = debited_guest + debited_host;
        let released = total - debit;
        let grant_id = reservation.grant_id.clone();
        let (grant, balance) = self
            .grants
            .get_mut(&grant_id)
            .ok_or_else(|| BudgetRefusal::UnknownGrant(grant_id.clone()))?;
        let consumed = balance
            .consumed
            .checked_add(debit)
            .ok_or(BudgetRefusal::OverReserve)?;
        balance.reserved -= total;
        balance.available += released;
        balance.consumed = consumed;
        let receipt = SettlementReceipt {
            invocation_id: invocation_id.to_owned(),
            grant_id,
            payer: grant.payer.clone(),
            quote_id: quote.quote_id.clone(),
            app_digest: quote.app_digest.clone(),
            schedule_version: quote.schedule_version,
            reserved_guest: quote.max_guest_units,
            reserved_host: quote.max_host_units,
            debited_guest,
            debited_host,
            released,
            outcome: measurement.outcome,
            effect_receipts: measurement.effect_receipts.clone(),
        };
        self.open.remove(invocation_id);
        self.settled.insert(
            invocation_id.to_owned(),
            Settled {
                measurement: measurement.clone(),
                receipt: receipt.clone(),
            },
        );
        Ok(receipt)
    }

    /// Check that a grant and every ancestor are unrevoked and unexpired.
    fn check_live(&self, grant_id: &str, now_ms: u64) -> Result<(), BudgetRefusal> {
        let mut cursor = Some(grant_id);
        let mut seen = BTreeSet::new();
        while let Some(id) = cursor {
            if !seen.insert(id) {
                return Err(BudgetRefusal::Revoked(id.to_owned()));
            }
            let (grant, _) = self
                .grants
                .get(id)
                .ok_or_else(|| BudgetRefusal::UnknownGrant(id.to_owned()))?;
            if grant.revoked {
                return Err(BudgetRefusal::Revoked(id.to_owned()));
            }
            if grant.expires_at_ms <= now_ms {
                return Err(BudgetRefusal::Expired);
            }
            cursor = grant.parent.as_deref();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use std::collections::BTreeSet;

    use super::{
        BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance,
        Measurement,
    };

    const NOW: u64 = 1_000;

    fn classes(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn root(id: &str) -> BudgetGrant {
        BudgetGrant {
            grant_id: id.to_owned(),
            parent: None,
            payer: "alice".to_owned(),
            executor: None,
            effect_classes: classes(&["net", "store"]),
            expires_at_ms: 10_000,
            revoked: false,
        }
    }

    fn child(id: &str, parent: &str) -> BudgetGrant {
        BudgetGrant {
            parent: Some(parent.to_owned()),
            executor: Some("hub-1".to_owned()),
            effect_classes: classes(&["store"]),
            expires_at_ms: 5_000,
            ..root(id)
        }
    }

    fn quote(id: &str, guest: u64, host: u64) -> FuelQuote {
        FuelQuote {
            quote_id: id.to_owned(),
            app_digest: "app-digest".to_owned(),
            executor: "hub-1".to_owned(),
            payer: "alice".to_owned(),
            effect_classes: classes(&["store"]),
            max_guest_units: guest,
            max_host_units: host,
            trap_guest_charge: guest / 2,
            schedule_version: 3,
            expires_at_ms: 2_000,
        }
    }

    fn ran(guest: u64, host: u64) -> Measurement {
        Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: guest,
            host_units: host,
            effect_receipts: vec!["effect-1".to_owned()],
        }
    }

    fn bal(available: u64, reserved: u64, consumed: u64) -> GrantBalance {
        GrantBalance {
            available,
            reserved,
            consumed,
        }
    }

    /// The "entitlement buckets" oracle from tokens.md.
    #[test]
    fn entitlement_buckets_reserve_consume_and_close_twice() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger.reserve("i1", "g", &quote("q1", 40, 0), NOW).unwrap();
        ledger.reserve("i2", "g", &quote("q2", 60, 0), NOW).unwrap();
        assert_eq!(ledger.balance("g"), Some(bal(0, 100, 0)));

        let first = ledger.settle("i1", &ran(10, 0)).unwrap();
        assert_eq!(ledger.balance("g"), Some(bal(30, 60, 10)));
        assert_eq!((first.debited_guest, first.released), (10, 30));

        let second = ledger.settle("i2", &ran(0, 0)).unwrap();
        let again = ledger.settle("i2", &ran(0, 0)).unwrap();
        assert_eq!(second, again);
        assert_eq!(ledger.balance("g"), Some(bal(90, 0, 10)));
    }

    #[test]
    fn receipt_commits_reserved_versus_actual_debits() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger
            .reserve("i1", "g", &quote("q1", 30, 20), NOW)
            .unwrap();
        let receipt = ledger.settle("i1", &ran(25, 5)).unwrap();
        assert_eq!(
            (
                receipt.reserved_guest,
                receipt.reserved_host,
                receipt.debited_guest,
                receipt.debited_host,
                receipt.released,
            ),
            (30, 20, 25, 5, 20)
        );
        assert_eq!(receipt.payer, "alice");
        assert_eq!(receipt.quote_id, "q1");
        assert_eq!(receipt.schedule_version, 3);
        assert_eq!(receipt.effect_receipts, vec!["effect-1".to_owned()]);
        assert_eq!(ledger.balance("g"), Some(bal(70, 0, 30)));
    }

    #[test]
    fn refused_grant_operations_make_zero_debits() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        let before = ledger.clone();

        // Split beyond remaining budget.
        assert_eq!(
            ledger.split(child("c", "g"), 101, NOW),
            Err(BudgetRefusal::Insufficient {
                needed: 101,
                available: 100,
            })
        );
        // Widen child permissions.
        let mut wide = child("c", "g");
        wide.effect_classes = classes(&["store", "payments"]);
        assert_eq!(
            ledger.split(wide, 10, NOW),
            Err(BudgetRefusal::EffectNotAllowed("payments".to_owned()))
        );
        let mut late = child("c", "g");
        late.expires_at_ms = 20_000;
        assert_eq!(ledger.split(late, 10, NOW), Err(BudgetRefusal::Widening));
        // Route to the wrong executor.
        let mut elsewhere = quote("q", 10, 0);
        elsewhere.executor = "hub-2".to_owned();
        ledger.split(child("c", "g"), 50, NOW).unwrap();
        let after_split = ledger.clone();
        assert_eq!(
            ledger.reserve("i1", "c", &elsewhere, NOW),
            Err(BudgetRefusal::WrongExecutor)
        );
        // Another payer's quote.
        let mut bob = quote("q", 10, 0);
        bob.payer = "bob".to_owned();
        assert_eq!(
            ledger.reserve("i1", "c", &bob, NOW),
            Err(BudgetRefusal::WrongPayer)
        );
        assert_eq!(ledger, after_split);
        assert_eq!(before.balance("g"), Some(bal(100, 0, 0)));
        assert_eq!(ledger.balance("g"), Some(bal(50, 0, 0)));
        assert_eq!(ledger.balance("c"), Some(bal(50, 0, 0)));
    }

    #[test]
    fn revoked_parent_blocks_child_reserve_but_keeps_earlier_receipts() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger.split(child("c", "g"), 50, NOW).unwrap();
        ledger.reserve("i1", "c", &quote("q1", 10, 0), NOW).unwrap();
        let receipt = ledger.settle("i1", &ran(10, 0)).unwrap();
        ledger.revoke("g").unwrap();
        let frozen = ledger.clone();
        assert_eq!(
            ledger.reserve("i2", "c", &quote("q2", 10, 0), NOW),
            Err(BudgetRefusal::Revoked("g".to_owned()))
        );
        assert_eq!(ledger, frozen);
        assert_eq!(ledger.settle("i1", &ran(10, 0)), Ok(receipt));
    }

    #[test]
    fn revoking_an_ancestor_does_not_lose_an_admitted_hold() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger.split(child("c", "g"), 50, NOW).unwrap();
        ledger.reserve("i1", "c", &quote("q1", 10, 5), NOW).unwrap();
        ledger.revoke("g").unwrap();
        assert_eq!(ledger.balance("c"), Some(bal(35, 15, 0)));

        let before_refusal = ledger.clone();
        assert_eq!(
            ledger.reserve("i2", "c", &quote("q2", 1, 0), NOW),
            Err(BudgetRefusal::Revoked("g".to_owned()))
        );
        assert_eq!(ledger, before_refusal);

        let measured = ran(7, 2);
        let receipt = ledger.settle("i1", &measured).unwrap();
        assert_eq!((receipt.debited_guest, receipt.debited_host), (7, 2));
        assert_eq!(receipt.released, 6);
        assert_eq!(ledger.balance("g"), Some(bal(50, 0, 0)));
        assert_eq!(ledger.balance("c"), Some(bal(41, 0, 9)));
        let settled = ledger.clone();
        assert_eq!(ledger.settle("i1", &measured), Ok(receipt));
        assert_eq!(ledger, settled);
    }

    #[test]
    fn expired_quote_or_grant_is_refused() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        assert_eq!(
            ledger.reserve("i1", "g", &quote("q1", 10, 0), 2_000),
            Err(BudgetRefusal::Expired)
        );
        let mut long = quote("q1", 10, 0);
        long.expires_at_ms = 50_000;
        assert_eq!(
            ledger.reserve("i1", "g", &long, 10_000),
            Err(BudgetRefusal::Expired)
        );
        assert_eq!(ledger.balance("g"), Some(bal(100, 0, 0)));
    }

    #[test]
    fn trap_bills_the_quoted_charge_not_a_measured_count() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger
            .reserve("i1", "g", &quote("q1", 40, 10), NOW)
            .unwrap();
        let trapped = Measurement {
            outcome: ExecutionOutcome::Trapped,
            guest_units: 39,
            host_units: 4,
            effect_receipts: Vec::new(),
        };
        let receipt = ledger.settle("i1", &trapped).unwrap();
        assert_eq!((receipt.debited_guest, receipt.debited_host), (20, 4));
        assert_eq!(ledger.balance("g"), Some(bal(76, 0, 24)));
    }

    #[test]
    fn debit_above_reservation_is_refused_and_leaves_the_hold() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger.reserve("i1", "g", &quote("q1", 10, 5), NOW).unwrap();
        let held = ledger.clone();
        assert_eq!(
            ledger.settle("i1", &ran(11, 0)),
            Err(BudgetRefusal::OverReserve)
        );
        assert_eq!(
            ledger.settle("i1", &ran(0, 6)),
            Err(BudgetRefusal::OverReserve)
        );
        assert_eq!(ledger, held);
        let not_started = Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: 99,
            host_units: 0,
            effect_receipts: Vec::new(),
        };
        let receipt = ledger.settle("i1", &not_started).unwrap();
        assert_eq!(receipt.released, 15);
        assert_eq!(ledger.balance("g"), Some(bal(100, 0, 0)));
    }

    #[test]
    fn invocation_ids_are_idempotent_and_conflicts_are_refused() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), 100).unwrap();
        ledger.reserve("i1", "g", &quote("q1", 10, 0), NOW).unwrap();
        ledger.reserve("i1", "g", &quote("q1", 10, 0), NOW).unwrap();
        assert_eq!(ledger.balance("g"), Some(bal(90, 10, 0)));
        assert_eq!(
            ledger.reserve("i1", "g", &quote("q1", 20, 0), NOW),
            Err(BudgetRefusal::Conflict("i1".to_owned()))
        );
        ledger.settle("i1", &ran(5, 0)).unwrap();
        assert_eq!(
            ledger.settle("i1", &ran(6, 0)),
            Err(BudgetRefusal::Conflict("i1".to_owned()))
        );
        assert_eq!(
            ledger.reserve("i1", "g", &quote("q1", 10, 0), NOW),
            Err(BudgetRefusal::Conflict("i1".to_owned()))
        );
        assert_eq!(
            ledger.settle("missing", &ran(0, 0)),
            Err(BudgetRefusal::UnknownInvocation("missing".to_owned()))
        );
        assert_eq!(ledger.balance("g"), Some(bal(95, 0, 5)));
    }

    #[test]
    fn parent_and_child_conserve_the_largest_issued_balance() {
        fn total(ledger: &FuelLedger) -> u128 {
            ["parent", "child"]
                .iter()
                .filter_map(|id| ledger.balance(id))
                .map(|b| u128::from(b.available) + u128::from(b.reserved) + u128::from(b.consumed))
                .sum()
        }

        let maximum = u64::MAX;
        let mut ledger = FuelLedger::new();
        ledger.issue(root("parent"), maximum).unwrap();
        ledger.split(child("child", "parent"), 2, NOW).unwrap();
        assert_eq!(total(&ledger), u128::from(maximum));

        let parent_quote = quote("parent-quote", maximum - 2, 0);
        let child_quote = quote("child-quote", 1, 1);
        ledger
            .reserve("parent-call", "parent", &parent_quote, NOW)
            .unwrap();
        ledger
            .reserve("child-cancelled", "child", &child_quote, NOW)
            .unwrap();
        assert_eq!(ledger.balance("parent"), Some(bal(0, maximum - 2, 0)));
        assert_eq!(ledger.balance("child"), Some(bal(0, 2, 0)));
        assert_eq!(total(&ledger), u128::from(maximum));

        let cancelled = Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: 0,
            host_units: 0,
            effect_receipts: Vec::new(),
        };
        let receipt = ledger.settle("child-cancelled", &cancelled).unwrap();
        assert_eq!(
            (
                receipt.debited_guest,
                receipt.debited_host,
                receipt.released
            ),
            (0, 0, 2)
        );
        assert_eq!(ledger.settle("child-cancelled", &cancelled), Ok(receipt));
        assert_eq!(ledger.balance("child"), Some(bal(2, 0, 0)));
        assert_eq!(total(&ledger), u128::from(maximum));

        ledger
            .reserve("child-retry", "child", &child_quote, NOW)
            .unwrap();
        ledger.settle("parent-call", &ran(maximum - 2, 0)).unwrap();
        ledger.settle("child-retry", &ran(1, 1)).unwrap();
        assert_eq!(ledger.balance("parent"), Some(bal(0, 0, maximum - 2)));
        assert_eq!(ledger.balance("child"), Some(bal(0, 0, 2)));
        assert_eq!(total(&ledger), u128::from(maximum));
    }

    #[test]
    fn malformed_quotes_are_refused() {
        let mut ledger = FuelLedger::new();
        ledger.issue(root("g"), u64::MAX).unwrap();
        assert_eq!(
            ledger.reserve("i1", "g", &quote("q1", u64::MAX, 1), NOW),
            Err(BudgetRefusal::InvalidQuote)
        );
        let mut bad_trap = quote("q2", 10, 0);
        bad_trap.trap_guest_charge = 11;
        assert_eq!(
            ledger.reserve("i2", "g", &bad_trap, NOW),
            Err(BudgetRefusal::InvalidQuote)
        );
        let mut extra_effect = quote("q3", 10, 0);
        extra_effect.effect_classes = classes(&["store", "payments"]);
        assert_eq!(
            ledger.reserve("i3", "g", &extra_effect, NOW),
            Err(BudgetRefusal::EffectNotAllowed("payments".to_owned()))
        );
    }

    #[test]
    fn observability_helpers_track_counts_balances_and_receipts() {
        let mut ledger = FuelLedger::new();
        assert_eq!(
            (
                ledger.grant_count(),
                ledger.open_reservation_count(),
                ledger.settled_count(),
            ),
            (0, 0, 0)
        );
        ledger.issue(root("g"), 50).unwrap();
        assert_eq!(ledger.grant_count(), 1);
        assert!(!ledger.balance("g").unwrap().is_exhausted());

        ledger
            .reserve("i1", "g", &quote("q1", 30, 20), NOW)
            .unwrap();
        assert_eq!(ledger.open_reservation_count(), 1);
        assert!(ledger.has_open_reservation("i1"));
        assert!(ledger.receipt("i1").is_none());
        let held = ledger.balance("g").unwrap();
        assert!(held.is_exhausted());
        assert_eq!(held.total(), 50);

        let receipt = ledger.settle("i1", &ran(12, 8)).unwrap();
        assert_eq!(receipt.reserved_total(), 50);
        assert_eq!(receipt.debited_total(), 20);
        assert_eq!(ledger.open_reservation_count(), 0);
        assert_eq!(ledger.settled_count(), 1);
        assert!(!ledger.has_open_reservation("i1"));
        assert_eq!(ledger.receipt("i1"), Some(&receipt));
        assert_eq!(ledger.balance("g").unwrap().total(), 50);
    }

    #[test]
    fn fuel_budget_ledger_and_balance_reject_unknown_fields() {
        let balance = GrantBalance {
            available: 10,
            reserved: 5,
            consumed: 2,
        };
        let mut bal_val = serde_json::to_value(balance).unwrap();
        assert_eq!(
            serde_json::from_value::<GrantBalance>(bal_val.clone()).unwrap(),
            balance
        );
        bal_val
            .as_object_mut()
            .unwrap()
            .insert("unlimited".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<GrantBalance>(bal_val).is_err());

        let ledger = FuelLedger::new();
        let mut ledger_val = serde_json::to_value(&ledger).unwrap();
        assert_eq!(
            serde_json::from_value::<FuelLedger>(ledger_val.clone()).unwrap(),
            ledger
        );
        ledger_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_quota".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<FuelLedger>(ledger_val).is_err());
    }
}
