//! The anchored snapshot from the gateway service (#10070 item 2; design
//! `doc/2026-10-30T13-25-00Z_design_graph_token_formats_snapshot_anchoring.md`
//! §1.7 and §3).
//!
//! [`crate::currency::anchored_root`] holds the pure check: it takes the
//! executed graph holders, the executed figures, the ledger's accounts and
//! an account map, and builds the anchored `token.snapshot` body from a
//! clean report. This module gathers those inputs from the gateway's own
//! state, so the single writer can compute the snapshot it would publish.
//!
//! **The account map.** The gateway derives every entry it can:
//!
//! - the currency's issuer account and burn account map to
//!   [`LedgerIdentity::MintSource`], as the factory chart requires;
//! - each holder account maps to [`LedgerIdentity::Holder`] under the key
//!   the gateway's graph objects name for it. A holder account's owner is
//!   the holder key in hex (the gateway checks that against the graph
//!   object on every issue and transfer), so the entry is the same one
//!   the account was opened under.
//!
//! Any other account, such as the fee account, is deployment
//! configuration the caller passes in (`named`). A derived entry wins
//! over a configured one for the same account, so configuration cannot
//! move an issuer or holder account out of its root. An account neither
//! side names is the root check's `UnmappedAccount` finding.
//!
//! **The graph side.** The executed objects are the graph objects of the
//! gateway's posted issue and transfer intents for the currency. An issue
//! credits its recipient (the issuer's mint source is outside both roots),
//! and a transfer debits its signer and credits its recipient. The
//! executed `issued` is the posted issuance; the gateway serves no burn op,
//! so `burned` is zero. The frontier is, per author, the highest executed
//! object.
//!
//! **Findings, never repairs.** These refuse a snapshot, beside the root
//! check's own findings:
//!
//! - a posted intent whose graph object the gateway does not hold. The
//!   intent store persists every graph object the gateway records and
//!   [`GatewayService::open`] rebuilds the log from it, so this is a store
//!   that lost the object, not a restart;
//! - a graph object that is not the op's body for this currency at the
//!   intent's amount;
//! - a posted conversion with a leg on the currency's ledger: the
//!   conversion fold over receipts is not built, so the graph side cannot
//!   account for it;
//! - a holder whose executed graph net is negative or does not fit a
//!   `u128`, and an issued total that does not fit one.
//!
//! **Not here.** The ledger position stays a caller input: the ledger seam
//! has no position read yet. Which key signs the snapshot, and when, stay
//! with #2043.

use std::collections::BTreeMap;

use id_currency_registry::{AccountKind, PLATFORM_OWNER_ID, Store, account_spec};
use num_bigint::BigInt;
use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

use super::{GatewayService, IntentState, IntentStore, ServiceError};
use crate::chain::Event;
use crate::currency::IssuerId;
use crate::currency::anchored_root::{
    AccountMap, AnchoredRootReport, AnchoredSnapshotError, LedgerIdentity, anchored_snapshot,
    check_anchored_roots, read_ledger_accounts,
};
use crate::currency::graph::{ISSUE_KIND, TRANSFER_KIND, TokenIssue, TokenTransfer};
use crate::currency::snapshot::{FrontierEntry, TokenSnapshot};
use crate::currency_poc::ledger::LedgerBackend;
use crate::hosted_binding::hex_encode;

/// A graph-side disagreement the gateway found before the root check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GatewayAnchoredFinding {
    /// A posted intent whose graph object this gateway does not hold.
    MissingGraphObject {
        /// The intent's idempotency id.
        idempotency: u128,
    },
    /// A posted intent whose graph object is not the op's body for this
    /// currency at the intent's amount.
    GraphObjectMismatch {
        /// The intent's idempotency id.
        idempotency: u128,
    },
    /// A posted conversion with a leg on this currency's ledger.
    ConversionNotFolded {
        /// The intent's idempotency id.
        idempotency: u128,
    },
    /// A holder whose executed graph net is negative or does not fit a
    /// `u128`. It contributes no leaf.
    GraphBalanceInvalid {
        /// The holder's key.
        holder: IssuerId,
        /// The summed net, in decimal.
        net: String,
    },
    /// The executed issuance does not fit a `u128`.
    IssuedOutOfRange {
        /// The summed issuance, in decimal.
        issued: String,
    },
}

/// The gateway's anchored check for one currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatewayAnchoredReport {
    /// The compact currency id.
    pub currency: Hash,
    /// Per author, the highest executed object, ascending by author.
    pub frontier: Vec<FrontierEntry>,
    /// The graph-side findings, in intent order.
    pub findings: Vec<GatewayAnchoredFinding>,
    /// The root check over the executed holders and the ledger.
    pub roots: AnchoredRootReport,
}

impl GatewayAnchoredReport {
    /// Whether neither the graph side nor the root check found anything.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.findings.is_empty() && self.roots.is_clean()
    }
}

/// Why the gateway built no anchored snapshot.
#[derive(Debug)]
pub enum AnchoredRefusal {
    /// The check could not run: an unknown currency, or a store or ledger
    /// read failed.
    Service(ServiceError),
    /// The graph side found disagreements.
    Gateway(Vec<GatewayAnchoredFinding>),
    /// The root check refused, or the body is not a valid snapshot.
    Roots(AnchoredSnapshotError),
}

/// The executed graph side of one currency.
struct GraphSide {
    holders: BTreeMap<IssuerId, BigInt>,
    issued: BigInt,
    frontier: BTreeMap<IssuerId, (u64, Hash)>,
    findings: Vec<GatewayAnchoredFinding>,
}

/// The value an executed graph object moves.
enum Movement {
    Issue {
        to: IssuerId,
        amount: u128,
    },
    Transfer {
        from: IssuerId,
        to: IssuerId,
        amount: u128,
    },
}

/// Decode `event` as the `op` body for `currency`.
fn movement(op: &str, event: &Event, body: &[u8], currency: &[u8; 32]) -> Option<Movement> {
    let kind = event.header.extensions.kind.as_str();
    if event.header.payload_hash != Some(Hash::digest(body)) {
        return None;
    }
    match op {
        "issue" if kind == ISSUE_KIND => {
            let token = TokenIssue::from_body(body).ok()?;
            (token.currency.as_bytes() == currency).then_some(Movement::Issue {
                to: token.to,
                amount: token.amount,
            })
        }
        "transfer" if kind == TRANSFER_KIND => {
            let token = TokenTransfer::from_body(body).ok()?;
            (token.currency.as_bytes() == currency).then_some(Movement::Transfer {
                from: *event.header.verifying_key.as_bytes(),
                to: token.to,
                amount: token.amount,
            })
        }
        _ => None,
    }
}

impl<B: LedgerBackend, I: IntentStore, R: Store> GatewayService<B, I, R> {
    /// The account map the gateway derives for a currency: the issuer and
    /// burn accounts as the mint source, and each holder account the
    /// gateway's graph objects name under that holder's key.
    ///
    /// # Errors
    ///
    /// [`ServiceError::UnknownCurrencyKey`] for a key with no registry
    /// record, and [`ServiceError::IntentStore`] when the intents cannot
    /// be read.
    pub fn anchored_account_map(&self, key: &[u8; 32]) -> Result<AccountMap, ServiceError> {
        let record = self
            .registry_record(key)
            .ok_or(ServiceError::UnknownCurrencyKey)?;
        let ledger = record.ledger_id;
        let mut map = AccountMap::new();
        for (kind, owner) in [
            (AccountKind::Issuer, record.issuer_id.as_str()),
            (AccountKind::Burn, PLATFORM_OWNER_ID),
        ] {
            map.insert(
                account_spec(ledger, kind, owner, "").id,
                LedgerIdentity::MintSource,
            );
        }
        let currency_key = hex_encode(key);
        for intent in self.intents.all().map_err(ServiceError::IntentStore)? {
            if intent.currency_key.as_deref() != Some(currency_key.as_str()) {
                continue;
            }
            let Some((event, body)) = intent
                .graph_stamp
                .and_then(|stamp| self.graph.resolve(stamp))
            else {
                continue;
            };
            let holders = match movement(&intent.op, event, body, key) {
                Some(Movement::Issue { to, .. }) => vec![to],
                Some(Movement::Transfer { from, to, .. }) => vec![from, to],
                None => continue,
            };
            for holder in holders {
                map.insert(
                    account_spec(ledger, AccountKind::Holder, &hex_encode(&holder), "").id,
                    LedgerIdentity::Holder(holder),
                );
            }
        }
        Ok(map)
    }

    /// The executed graph side of the currency at `key` on `ledger`.
    fn anchored_graph_side(&self, key: &[u8; 32], ledger: u32) -> Result<GraphSide, ServiceError> {
        let currency_key = hex_encode(key);
        let mut side = GraphSide {
            holders: BTreeMap::new(),
            issued: BigInt::from(0),
            frontier: BTreeMap::new(),
            findings: Vec::new(),
        };
        for intent in self.intents.all().map_err(ServiceError::IntentStore)? {
            if intent.state != IntentState::Posted {
                continue;
            }
            if intent.op == "convert" {
                if intent.legs.iter().any(|leg| leg.ledger == ledger) {
                    side.findings
                        .push(GatewayAnchoredFinding::ConversionNotFolded {
                            idempotency: intent.idempotency,
                        });
                }
                continue;
            }
            if !matches!(intent.op.as_str(), "issue" | "transfer")
                || intent.currency_key.as_deref() != Some(currency_key.as_str())
            {
                continue;
            }
            let Some((event, body)) = intent
                .graph_stamp
                .and_then(|stamp| self.graph.resolve(stamp))
            else {
                side.findings
                    .push(GatewayAnchoredFinding::MissingGraphObject {
                        idempotency: intent.idempotency,
                    });
                continue;
            };
            let amount = intent.transfer.as_ref().map(|transfer| transfer.amount);
            match movement(&intent.op, event, body, key) {
                Some(Movement::Issue { to, amount: moved }) if Some(moved) == amount => {
                    side.issued += moved;
                    *side.holders.entry(to).or_default() += moved;
                }
                Some(Movement::Transfer {
                    from,
                    to,
                    amount: moved,
                }) if Some(moved) == amount => {
                    *side.holders.entry(from).or_default() -= moved;
                    *side.holders.entry(to).or_default() += moved;
                }
                _ => {
                    side.findings
                        .push(GatewayAnchoredFinding::GraphObjectMismatch {
                            idempotency: intent.idempotency,
                        });
                    continue;
                }
            }
            let author = *event.header.verifying_key.as_bytes();
            let seq = u64::from(event.header.seq_num);
            let entry = side.frontier.entry(author).or_insert((seq, event.id));
            if seq > entry.0 {
                *entry = (seq, event.id);
            }
        }
        Ok(side)
    }

    /// Run the anchored check for the currency at `key`: the executed
    /// graph side against the ledger's accounts, read through the derived
    /// account map with `named` filling the accounts the gateway does not
    /// derive.
    ///
    /// # Errors
    ///
    /// [`ServiceError::UnknownCurrencyKey`] for a key with no registry
    /// record, [`ServiceError::IntentStore`] when the intents cannot be
    /// read, and [`ServiceError::Backend`] when the ledger cannot be read.
    pub fn anchored_report(
        &self,
        key: &[u8; 32],
        named: &AccountMap,
    ) -> Result<GatewayAnchoredReport, ServiceError> {
        let record = self
            .registry_record(key)
            .ok_or(ServiceError::UnknownCurrencyKey)?;
        let currency = Hash::from_bytes(*key);
        let mut map = self.anchored_account_map(key)?;
        for (account, identity) in named {
            map.entry(*account).or_insert(*identity);
        }
        let side = self.anchored_graph_side(key, record.ledger_id)?;
        let mut findings = side.findings;
        let mut holders = Vec::with_capacity(side.holders.len());
        for (holder, net) in side.holders {
            match u128::try_from(&net) {
                Ok(0) => {}
                Ok(balance) => holders.push((holder, balance)),
                Err(_) => findings.push(GatewayAnchoredFinding::GraphBalanceInvalid {
                    holder,
                    net: net.to_string(),
                }),
            }
        }
        let issued = u128::try_from(&side.issued).unwrap_or_else(|_| {
            findings.push(GatewayAnchoredFinding::IssuedOutOfRange {
                issued: side.issued.to_string(),
            });
            0
        });
        let accounts = read_ledger_accounts(&self.backend, record.ledger_id).map_err(|error| {
            ServiceError::Backend(format!(
                "anchored read of ledger {}: {error}",
                record.ledger_id
            ))
        })?;
        let roots = check_anchored_roots(&currency, &holders, issued, 0, &accounts, &map);
        Ok(GatewayAnchoredReport {
            currency,
            frontier: side
                .frontier
                .into_iter()
                .map(|(author, (seq, head))| FrontierEntry { author, seq, head })
                .collect(),
            findings,
            roots,
        })
    }

    /// Build the anchored `token.snapshot` body for the currency at
    /// `key`, read at `ledger_pos`, from a clean [`Self::anchored_report`].
    /// The body is unsigned: the caller signs it.
    ///
    /// # Errors
    ///
    /// [`AnchoredRefusal::Service`] when the check cannot run,
    /// [`AnchoredRefusal::Gateway`] for graph-side findings, and
    /// [`AnchoredRefusal::Roots`] when the root check refuses or the body
    /// is not a valid snapshot.
    pub fn anchored_snapshot(
        &self,
        key: &[u8; 32],
        named: &AccountMap,
        ledger_pos: u128,
    ) -> Result<TokenSnapshot, AnchoredRefusal> {
        let report = self
            .anchored_report(key, named)
            .map_err(AnchoredRefusal::Service)?;
        if !report.findings.is_empty() {
            return Err(AnchoredRefusal::Gateway(report.findings));
        }
        anchored_snapshot(&report.currency, report.frontier, ledger_pos, &report.roots)
            .map_err(AnchoredRefusal::Roots)
    }
}
