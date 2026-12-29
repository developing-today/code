//! ABI boundary note: this host-side Rust integration test exercises
//! `id_caps::fuel_budget` (`FuelLedger`, `BudgetGrant`, `FuelQuote`, `Measurement`)
//! strictly above the Plaza guest ABI v1 boundary (`pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`); it declares no FFI exports or Roc shims.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

fn effect_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_grant(id: &str, payer: &str, executor: Option<&str>, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effect_set(&["kv.read", "kv.write", "net.fetch"]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(
    quote_id: &str,
    payer: &str,
    executor: &str,
    max_guest: u64,
    max_host: u64,
    trap_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "blake3:0123456789abcdef".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: effect_set(&["kv.read"]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

#[test]
fn issue_reserve_settle_succeeded_releases_unused_budget_and_is_idempotent() {
    let mut ledger = FuelLedger::new();
    let grant = sample_grant("g-root", "acct-1", Some("exec-a"), 10_000);
    ledger.issue(grant, 1_000).unwrap();
    assert_eq!(ledger.grant_count(), 1);
    assert_eq!(
        ledger.balance("g-root"),
        Some(GrantBalance {
            available: 1_000,
            reserved: 0,
            consumed: 0,
        })
    );

    let quote = sample_quote("q-1", "acct-1", "exec-a", 300, 100, 50, 9_000);
    ledger.reserve("inv-1", "g-root", &quote, 1_000).unwrap();
    // Idempotent retry of the exact same reservation succeeds without double-reserving.
    ledger.reserve("inv-1", "g-root", &quote, 1_000).unwrap();
    assert!(ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.open_reservation_count(), 1);
    assert_eq!(
        ledger.balance("g-root"),
        Some(GrantBalance {
            available: 600,
            reserved: 400,
            consumed: 0,
        })
    );

    let measurement = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 120,
        host_units: 30,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    let receipt = ledger.settle("inv-1", &measurement).unwrap();
    assert_eq!(receipt.reserved_total(), 400);
    assert_eq!(receipt.debited_total(), 150);
    assert_eq!(receipt.released, 250);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 1);
    assert_eq!(ledger.receipt("inv-1"), Some(&receipt));
    assert_eq!(
        ledger.balance("g-root"),
        Some(GrantBalance {
            available: 850,
            reserved: 0,
            consumed: 150,
        })
    );

    // Repeating the identical settlement returns the recorded receipt; conflicting reuse fails.
    assert_eq!(ledger.settle("inv-1", &measurement).unwrap(), receipt);
    let conflicting = Measurement {
        guest_units: 121,
        ..measurement
    };
    assert!(matches!(
        ledger.settle("inv-1", &conflicting),
        Err(BudgetRefusal::Conflict(_))
    ));
}

#[test]
fn trap_bills_trap_charge_and_not_started_bills_zero() {
    let mut ledger = FuelLedger::new();
    ledger
        .issue(sample_grant("g-1", "acct-1", None, 20_000), 1_000)
        .unwrap();

    let q_trap = sample_quote("q-trap", "acct-1", "exec-x", 200, 100, 40, 15_000);
    ledger.reserve("inv-trap", "g-1", &q_trap, 1_000).unwrap();
    let trap_receipt = ledger
        .settle(
            "inv-trap",
            &Measurement {
                outcome: ExecutionOutcome::Trapped,
                guest_units: 199, // Ignored on trap; trap_guest_charge applies.
                host_units: 10,
                effect_receipts: Vec::new(),
            },
        )
        .unwrap();
    assert_eq!(trap_receipt.debited_guest, 40);
    assert_eq!(trap_receipt.debited_host, 10);
    assert_eq!(trap_receipt.released, 250);

    let q_skip = sample_quote("q-skip", "acct-1", "exec-x", 100, 50, 20, 15_000);
    ledger.reserve("inv-skip", "g-1", &q_skip, 1_000).unwrap();
    let skip_receipt = ledger
        .settle(
            "inv-skip",
            &Measurement {
                outcome: ExecutionOutcome::NotStarted,
                guest_units: 99,
                host_units: 49,
                effect_receipts: Vec::new(),
            },
        )
        .unwrap();
    assert_eq!(skip_receipt.debited_total(), 0);
    assert_eq!(skip_receipt.released, 150);
}

#[test]
fn split_enforces_narrowing_and_ancestor_revocation_blocks_child_reservations() {
    let mut ledger = FuelLedger::new();
    ledger
        .issue(sample_grant("g-parent", "acct-1", None, 10_000), 500)
        .unwrap();

    // Widening expiry must be refused without mutating parent balance.
    let too_long = BudgetGrant {
        grant_id: "g-bad-exp".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "acct-1".to_owned(),
        executor: Some("exec-a".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 10_001,
        revoked: false,
    };
    assert_eq!(
        ledger.split(too_long, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );
    assert_eq!(ledger.balance("g-parent").unwrap().available, 500);

    // Valid narrower child debits parent immediately.
    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "acct-1".to_owned(),
        executor: Some("exec-a".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 8_000,
        revoked: false,
    };
    ledger.split(child, 200, 1_000).unwrap();
    assert_eq!(ledger.balance("g-parent").unwrap().available, 300);
    assert_eq!(ledger.balance("g-child").unwrap().available, 200);

    // Revoking parent blocks new reservations on the child grant.
    ledger.revoke("g-parent").unwrap();
    let quote = sample_quote("q-child", "acct-1", "exec-a", 50, 25, 10, 7_000);
    assert!(matches!(
        ledger.reserve("inv-after-revoke", "g-child", &quote, 1_500),
        Err(BudgetRefusal::Revoked(_))
    ));
}
