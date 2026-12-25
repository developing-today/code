//! The anchored half of snapshot reconciliation (#10070 item 2; design
//! `doc/2026-10-30T13-25-00Z_design_graph_token_formats_snapshot_anchoring.md`
//! §1.7 and §3): `ledger_accounts_root`, identity normalization, the
//! mint-offset equation and the root check.
//!
//! An anchored currency's balances live on the ledger, so its snapshot
//! carries a second root computed from the ledger's account counters. The
//! two roots are only comparable if their leaves hash the same preimages,
//! so ledger accounts are first mapped back to the holder identities the
//! graph uses ([`AccountMap`]). The map is deployment configuration
//! recorded when each account is opened: this module reads it and never
//! invents an entry.
//!
//! **Identities.**
//!
//! - [`LedgerIdentity::Holder`]: an account opened for a holder. Its leaf
//!   hashes the holder's key, exactly as `balance_root` does.
//! - [`LedgerIdentity::Named`]: any other ledger-only account (fee
//!   collection, service float) under its own stable identity, folded under
//!   that identity on both sides.
//! - [`LedgerIdentity::MintSource`]: excluded from both roots and checked
//!   beside them by the exact equation `mint_source_net == -(issued -
//!   burned)` over the executed figures. Several accounts may carry it, and
//!   their nets add. In the account factory's chart a burn moves units into
//!   the per-currency burn account instead of back into the issuer account,
//!   so a deployment maps both the issuer account and the burn account to
//!   the mint source: their summed net is then exactly `-(issued -
//!   burned)`.
//!
//! Several accounts may map to one holder; their balances add into one
//! leaf, as the graph fold has one balance per holder.
//!
//! **Findings, never repairs.** An account with no mapping is a finding,
//! not a dropped row (a dropped account is where value would hide). An
//! identity whose summed net is negative, or too large for a `u128` leaf,
//! is a finding and contributes no leaf. A mint offset or root that
//! disagrees is a finding. The functions here only read.
//!
//! **The anchored snapshot.** [`anchored_snapshot`] turns a clean report
//! into a `token.snapshot` body carrying `ledger_pos` and
//! `ledger_accounts_root` (spec §1.7). It refuses a report with any
//! finding: a snapshot asserts the two sides agree, so one is never
//! published over a disagreement. Which key signs it, and when, are the
//! caller's (open questions routed to #2043).
//!
//! **From the gateway.** `GatewayService::anchored_snapshot` (in
//! `gateway_service/anchored.rs`) gathers these inputs from the gateway's
//! own state and calls this module.

use std::collections::BTreeMap;

use num_bigint::BigInt;
use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

use crate::currency::IssuerId;
use crate::currency::snapshot::{FrontierEntry, TokenSnapshot, balance_root};
use crate::currency_poc::ledger::{AccountBalance, AccountId, LedgerBackend};

/// The canonical identity a ledger account folds under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LedgerIdentity {
    /// An account opened for a holder: the holder's key.
    Holder(IssuerId),
    /// A ledger-only account under its own stable identity.
    Named(IssuerId),
    /// The issuer's mint source (and, in the factory chart, the burn
    /// account): outside both roots, checked by the mint-offset equation.
    MintSource,
}

/// Ledger account id to identity, recorded when each account is opened.
pub type AccountMap = BTreeMap<AccountId, LedgerIdentity>;

/// A disagreement the anchored check found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchoredFinding {
    /// A ledger account the map does not name.
    UnmappedAccount {
        /// The ledger account.
        account: AccountId,
    },
    /// An identity whose accounts sum to a negative net balance. It
    /// contributes no leaf.
    NegativeBalance {
        /// The identity's key.
        identity: IssuerId,
        /// The summed net, in decimal.
        net: String,
    },
    /// An identity whose summed net does not fit a `u128` leaf. It
    /// contributes no leaf.
    BalanceOutOfRange {
        /// The identity's key.
        identity: IssuerId,
        /// The summed net, in decimal.
        net: String,
    },
    /// The mint source's net is not `-(issued - burned)`.
    MintOffsetMismatch {
        /// `-(issued - burned)`, in decimal.
        expected: String,
        /// The mint source's summed net, in decimal.
        actual: String,
    },
    /// The graph's executed balance root is not the ledger's.
    RootMismatch {
        /// `balance_root` over the executed graph holders.
        balance_root: Hash,
        /// `ledger_accounts_root` over the normalized ledger accounts.
        ledger_accounts_root: Hash,
    },
}

/// The ledger side of an anchored snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerSide {
    /// Non-zero leaves after normalization, ascending by key.
    pub leaves: Vec<(IssuerId, u128)>,
    /// The root over [`LedgerSide::leaves`], built as `balance_root` is.
    pub ledger_accounts_root: Hash,
    /// The mint source accounts' summed net (credits minus debits).
    pub mint_source_net: BigInt,
    /// Unmapped accounts and unusable identity balances.
    pub findings: Vec<AnchoredFinding>,
}

fn net(balance: AccountBalance) -> BigInt {
    BigInt::from(balance.credits_posted) - BigInt::from(balance.debits_posted)
}

/// Normalize `accounts` through `map` and build `ledger_accounts_root`.
///
/// `accounts` is every account of the currency's ledger with its posted
/// counters, read at one ledger position. A repeated account id keeps its
/// last balance.
#[must_use]
pub fn ledger_side(
    currency: &Hash,
    accounts: &[(AccountId, AccountBalance)],
    map: &AccountMap,
) -> LedgerSide {
    let accounts: BTreeMap<AccountId, AccountBalance> = accounts.iter().copied().collect();
    let mut findings = Vec::new();
    let mut by_identity: BTreeMap<IssuerId, BigInt> = BTreeMap::new();
    let mut mint_source_net = BigInt::from(0);
    for (account, balance) in &accounts {
        match map.get(account) {
            None => findings.push(AnchoredFinding::UnmappedAccount { account: *account }),
            Some(LedgerIdentity::MintSource) => mint_source_net += net(*balance),
            Some(LedgerIdentity::Holder(key) | LedgerIdentity::Named(key)) => {
                *by_identity.entry(*key).or_default() += net(*balance);
            }
        }
    }
    let zero = BigInt::from(0);
    let mut leaves = Vec::with_capacity(by_identity.len());
    for (identity, total) in by_identity {
        if total < zero {
            findings.push(AnchoredFinding::NegativeBalance {
                identity,
                net: total.to_string(),
            });
        } else if let Ok(balance) = u128::try_from(&total) {
            if balance > 0 {
                leaves.push((identity, balance));
            }
        } else {
            findings.push(AnchoredFinding::BalanceOutOfRange {
                identity,
                net: total.to_string(),
            });
        }
    }
    let ledger_accounts_root = balance_root(currency, &leaves);
    LedgerSide {
        leaves,
        ledger_accounts_root,
        mint_source_net,
        findings,
    }
}

/// The mint-offset equation: the mint source's net must be exactly
/// `-(executed_issued - executed_burned)`.
#[must_use]
pub fn check_mint_offset(
    side: &LedgerSide,
    executed_issued: u128,
    executed_burned: u128,
) -> Option<AnchoredFinding> {
    let expected = BigInt::from(executed_burned) - BigInt::from(executed_issued);
    (side.mint_source_net != expected).then(|| AnchoredFinding::MintOffsetMismatch {
        expected: expected.to_string(),
        actual: side.mint_source_net.to_string(),
    })
}

/// The full anchored check at one snapshot: both roots and every finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchoredRootReport {
    /// The executed issuance the mint offset was checked against.
    pub executed_issued: u128,
    /// The executed burns the mint offset was checked against.
    pub executed_burned: u128,
    /// `balance_root` over the executed graph holders.
    pub balance_root: Hash,
    /// The ledger side the roots were compared against.
    pub ledger: LedgerSide,
    /// Every finding: the ledger side's own, then the mint offset, then
    /// the root.
    pub findings: Vec<AnchoredFinding>,
}

impl AnchoredRootReport {
    /// Whether the check found nothing.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

/// Check 3 of the reconciliation join, with the mint offset beside it.
///
/// `graph_holders` are the holder balances the graph fold gives over the
/// executed objects only (unexecuted intents are check 1's business);
/// `executed_issued` and `executed_burned` are the executed figures.
#[must_use]
pub fn check_anchored_roots(
    currency: &Hash,
    graph_holders: &[(IssuerId, u128)],
    executed_issued: u128,
    executed_burned: u128,
    accounts: &[(AccountId, AccountBalance)],
    map: &AccountMap,
) -> AnchoredRootReport {
    let ledger = ledger_side(currency, accounts, map);
    let balance_root = balance_root(currency, graph_holders);
    let mut findings = ledger.findings.clone();
    if let Some(finding) = check_mint_offset(&ledger, executed_issued, executed_burned) {
        findings.push(finding);
    }
    if balance_root != ledger.ledger_accounts_root {
        findings.push(AnchoredFinding::RootMismatch {
            balance_root,
            ledger_accounts_root: ledger.ledger_accounts_root,
        });
    }
    AnchoredRootReport {
        executed_issued,
        executed_burned,
        balance_root,
        ledger,
        findings,
    }
}

/// Why an anchored snapshot was not built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnchoredSnapshotError {
    /// The report found disagreements; they are carried here.
    Findings(Vec<AnchoredFinding>),
    /// The body is not a valid snapshot (an empty or unsorted frontier, or
    /// burns above issuance).
    Body(String),
}

/// Build the anchored `token.snapshot` body for `currency` from a clean
/// report, read at `ledger_pos`, covering `frontier`.
///
/// # Errors
///
/// [`AnchoredSnapshotError::Findings`] when the report is not clean, and
/// [`AnchoredSnapshotError::Body`] when the result is not a valid body.
pub fn anchored_snapshot(
    currency: &Hash,
    frontier: Vec<FrontierEntry>,
    ledger_pos: u128,
    report: &AnchoredRootReport,
) -> Result<TokenSnapshot, AnchoredSnapshotError> {
    if !report.is_clean() {
        return Err(AnchoredSnapshotError::Findings(report.findings.clone()));
    }
    let snapshot = TokenSnapshot {
        currency: *currency,
        frontier,
        issued: report.executed_issued,
        burned: report.executed_burned,
        balance_root: report.balance_root,
        ledger_pos: Some(ledger_pos),
        ledger_accounts_root: Some(report.ledger.ledger_accounts_root),
    };
    snapshot
        .body()
        .map_err(|error| AnchoredSnapshotError::Body(error.to_string()))?;
    Ok(snapshot)
}

/// Read every account on `ledger` with its posted counters. An account
/// the backend lists but has no counters for reads as zero.
///
/// # Errors
///
/// The backend cannot list the ledger's accounts or read a balance.
pub fn read_ledger_accounts<B: LedgerBackend>(
    backend: &B,
    ledger: u32,
) -> anyhow::Result<Vec<(AccountId, AccountBalance)>> {
    backend
        .try_accounts_on_ledger(ledger)?
        .into_iter()
        .map(|account| {
            let balance = backend.try_account_balance(account.id)?.unwrap_or_default();
            Ok::<_, anyhow::Error>((account.id, balance))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::currency_poc::ledger::{Account, AccountFlags, InMemoryLedger, Transfer};

    const LEDGER: u32 = 7;
    const ISSUER: AccountId = 1;
    const BURN: AccountId = 2;
    const FEE: AccountId = 3;
    const ALICE_A: AccountId = 10;
    const ALICE_B: AccountId = 11;
    const BOB: AccountId = 12;

    const fn key(n: u8) -> IssuerId {
        [n; 32]
    }

    fn currency() -> Hash {
        Hash::digest(b"anchored-root-test-currency")
    }

    fn map() -> AccountMap {
        AccountMap::from([
            (ISSUER, LedgerIdentity::MintSource),
            (BURN, LedgerIdentity::MintSource),
            (FEE, LedgerIdentity::Named(key(0xfe))),
            (ALICE_A, LedgerIdentity::Holder(key(1))),
            (ALICE_B, LedgerIdentity::Holder(key(1))),
            (BOB, LedgerIdentity::Holder(key(2))),
        ])
    }

    fn bal(credits: u128, debits: u128) -> AccountBalance {
        AccountBalance {
            credits_posted: credits,
            debits_posted: debits,
        }
    }

    /// Issue 100 to Alice's first account, she moves 40 to her second and
    /// 25 to Bob, Bob burns 5, and the fee account takes 2 from Alice.
    fn ledger() -> InMemoryLedger {
        let mut ledger = InMemoryLedger::new();
        let accounts: Vec<Account> = [ISSUER, BURN, FEE, ALICE_A, ALICE_B, BOB]
            .into_iter()
            .map(|id| Account {
                id,
                ledger: LEDGER,
                code: 1,
                flags: AccountFlags::default(),
            })
            .collect();
        assert!(ledger.create_accounts(&accounts).iter().all(Result::is_ok));
        let transfers = [
            (ISSUER, ALICE_A, 100),
            (ALICE_A, ALICE_B, 40),
            (ALICE_A, BOB, 25),
            (BOB, BURN, 5),
            (ALICE_A, FEE, 2),
        ];
        for (n, (debit, credit, amount)) in transfers.into_iter().enumerate() {
            let transfer = Transfer {
                id: 1000 + n as u128,
                debit_account_id: debit,
                credit_account_id: credit,
                amount,
                ledger: LEDGER,
                user_data_128: 0,
                code: 1,
                linked: false,
            };
            assert!(
                ledger
                    .create_transfers(&[transfer])
                    .iter()
                    .all(Result::is_ok)
            );
        }
        ledger
    }

    // Alice holds 33 + 40, Bob 20, the fee identity 2.
    fn graph_holders() -> Vec<(IssuerId, u128)> {
        vec![(key(1), 73), (key(2), 20), (key(0xfe), 2)]
    }

    #[test]
    fn a_correct_ledger_matches_the_graph_root() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 5, &accounts, &map());
        assert!(report.is_clean(), "{:?}", report.findings);
        assert_eq!(report.balance_root, report.ledger.ledger_accounts_root);
        assert_eq!(
            report.ledger.leaves,
            vec![(key(1), 73), (key(2), 20), (key(0xfe), 2)]
        );
        assert_eq!(report.ledger.mint_source_net, BigInt::from(-95));
    }

    #[test]
    fn the_root_is_balance_root_over_the_normalized_leaves() {
        let side = ledger_side(
            &currency(),
            &[
                (ALICE_A, bal(10, 0)),
                (ALICE_B, bal(5, 0)),
                (BOB, bal(3, 3)),
            ],
            &map(),
        );
        // Alice's two accounts make one leaf; Bob's zero net makes none.
        assert_eq!(side.leaves, vec![(key(1), 15)]);
        assert_eq!(
            side.ledger_accounts_root,
            balance_root(&currency(), &[(key(1), 15)])
        );
        assert!(side.findings.is_empty());
    }

    #[test]
    fn the_mint_source_stays_out_of_the_root() {
        let side = ledger_side(
            &currency(),
            &[(ISSUER, bal(0, 50)), (BOB, bal(50, 0))],
            &map(),
        );
        assert_eq!(side.leaves, vec![(key(2), 50)]);
        assert_eq!(side.mint_source_net, BigInt::from(-50));
        assert_eq!(check_mint_offset(&side, 50, 0), None);
    }

    #[test]
    fn an_unmapped_account_is_reported_not_dropped() {
        let mut accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        accounts.push((99, bal(7, 0)));
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 5, &accounts, &map());
        assert_eq!(
            report.findings,
            vec![AnchoredFinding::UnmappedAccount { account: 99 }]
        );
    }

    #[test]
    fn a_negative_identity_is_reported_and_has_no_leaf() {
        let side = ledger_side(
            &currency(),
            &[(BOB, bal(1, 4)), (ALICE_A, bal(2, 0))],
            &map(),
        );
        assert_eq!(side.leaves, vec![(key(1), 2)]);
        assert_eq!(
            side.findings,
            vec![AnchoredFinding::NegativeBalance {
                identity: key(2),
                net: "-3".to_owned(),
            }]
        );
    }

    #[test]
    fn a_balance_too_large_for_a_leaf_is_reported() {
        let side = ledger_side(
            &currency(),
            &[(ALICE_A, bal(u128::MAX, 0)), (ALICE_B, bal(1, 0))],
            &map(),
        );
        assert!(side.leaves.is_empty());
        assert_eq!(
            side.findings,
            vec![AnchoredFinding::BalanceOutOfRange {
                identity: key(1),
                net: (BigInt::from(u128::MAX) + BigInt::from(1)).to_string(),
            }]
        );
    }

    #[test]
    fn a_wrong_mint_offset_is_a_finding() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        // The graph says 6 were burned, the ledger's mint source says 5.
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 6, &accounts, &map());
        assert_eq!(
            report.findings,
            vec![AnchoredFinding::MintOffsetMismatch {
                expected: "-94".to_owned(),
                actual: "-95".to_owned(),
            }]
        );
    }

    #[test]
    fn a_ledger_balance_the_graph_lacks_is_a_root_mismatch() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        // The graph never folded the fee identity's 2 units.
        let graph = vec![(key(1), 73), (key(2), 20)];
        let report = check_anchored_roots(&currency(), &graph, 100, 5, &accounts, &map());
        assert_eq!(
            report.findings,
            vec![AnchoredFinding::RootMismatch {
                balance_root: balance_root(&currency(), &graph),
                ledger_accounts_root: report.ledger.ledger_accounts_root,
            }]
        );
    }

    #[test]
    fn roots_are_bound_to_their_currency() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        let other = Hash::digest(b"another currency");
        let ours = ledger_side(&currency(), &accounts, &map());
        let theirs = ledger_side(&other, &accounts, &map());
        assert_ne!(ours.ledger_accounts_root, theirs.ledger_accounts_root);
    }
    fn frontier() -> Vec<FrontierEntry> {
        vec![FrontierEntry {
            author: key(7),
            seq: 4,
            head: Hash::digest(b"head"),
        }]
    }

    #[test]
    fn a_clean_report_makes_an_anchored_snapshot() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 5, &accounts, &map());
        let snapshot = anchored_snapshot(&currency(), frontier(), 9, &report).unwrap();
        assert!(snapshot.is_anchored());
        assert_eq!(snapshot.ledger_pos, Some(9));
        assert_eq!(
            snapshot.ledger_accounts_root,
            Some(report.ledger.ledger_accounts_root)
        );
        assert_eq!(snapshot.balance_root, report.balance_root);
        assert_eq!((snapshot.issued, snapshot.burned), (100, 5));
        let body = snapshot.body().unwrap();
        assert_eq!(TokenSnapshot::from_body(&body).unwrap(), snapshot);
    }

    #[test]
    fn a_report_with_findings_makes_no_snapshot() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 6, &accounts, &map());
        assert_eq!(
            anchored_snapshot(&currency(), frontier(), 9, &report),
            Err(AnchoredSnapshotError::Findings(report.findings.clone()))
        );
    }

    #[test]
    fn an_invalid_body_is_refused() {
        let accounts = read_ledger_accounts(&ledger(), LEDGER).unwrap();
        let report = check_anchored_roots(&currency(), &graph_holders(), 100, 5, &accounts, &map());
        assert!(matches!(
            anchored_snapshot(&currency(), Vec::new(), 9, &report),
            Err(AnchoredSnapshotError::Body(_))
        ));
    }
}
