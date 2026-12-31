//! Integration regression tests for `id_caps::fuel_budget` (#22100).
//!
//! Exercises `FuelLedger` end-to-end: grant issuance, child narrowing splits,
//! ancestor revocation propagation, idempotent reserve/settle and conflict
//! refusal, trap-charge billing vs. succeeded billing, and balance
//! conservation (`available + reserved + consumed == initial`).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};

fn effect_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| String::from(*s)).collect()
}

fn root_grant(id: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: String::from(id),
        parent: None,
        payer: String::from("acct-1"),
        executor: Some(String::from("exec-us-west")),
        effect_classes: effect_set(&["net", "kv"]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(
    id: &str,
    max_guest: u64,
    max_host: u64,
    trap: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: String::from(id),
        app_digest: String::from("blake3:deadbeef"),
        executor: String::from("exec-us-west"),
        payer: String::from("acct-1"),
        effect_classes: effect_set(&["kv"]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap,
        schedule_version: 1,
        expires_at_ms,
    }
}

#[test]
fn reserve_and_settle_conserve_balance_and_enforce_idempotency() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("g1", 10_000), 1_000), Ok(()));
    assert_eq!(ledger.grant_count(), 1);

    let quote = sample_quote("q1", 300, 100, 50, 5_000);
    assert_eq!(ledger.reserve("inv-1", "g1", &quote, 1_000), Ok(()));
    // Identical replay is idempotent.
    assert_eq!(ledger.reserve("inv-1", "g1", &quote, 1_000), Ok(()));
    assert_eq!(ledger.open_reservation_count(), 1);
    assert!(ledger.has_open_reservation("inv-1"));

    // Conflicting quote under same invocation ID is refused.
    let other_quote = sample_quote("q2", 200, 100, 50, 5_000);
    assert_eq!(
        ledger.reserve("inv-1", "g1", &other_quote, 1_000),
        Err(BudgetRefusal::Conflict(String::from("inv-1")))
    );

    if let Some(bal) = ledger.balance("g1") {
        assert_eq!(bal.available, 600);
        assert_eq!(bal.reserved, 400);
        assert_eq!(bal.consumed, 0);
        assert_eq!(bal.total(), 1_000);
    } else {
        assert!(false, "expected grant g1 balance");
    }

    let meas = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 120,
        host_units: 30,
        effect_receipts: vec![String::from("rcpt-1")],
    };
    let receipt = ledger.settle("inv-1", &meas);
    assert!(receipt.is_ok());
    if let Ok(r) = receipt {
        assert_eq!(r.reserved_total(), 400);
        assert_eq!(r.debited_total(), 150);
        assert_eq!(r.released, 250);
        assert_eq!(ledger.receipt("inv-1"), Some(&r));
        // Idempotent settle replay returns identical receipt.
        assert_eq!(ledger.settle("inv-1", &meas), Ok(r));
    }

    // Conflicting settle measurement under same invocation ID is refused.
    let other_meas = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 121,
        host_units: 30,
        effect_receipts: vec![String::from("rcpt-1")],
    };
    assert_eq!(
        ledger.settle("inv-1", &other_meas),
        Err(BudgetRefusal::Conflict(String::from("inv-1")))
    );

    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 1);
    if let Some(bal) = ledger.balance("g1") {
        assert_eq!(bal.available, 850);
        assert_eq!(bal.reserved, 0);
        assert_eq!(bal.consumed, 150);
        assert_eq!(bal.total(), 1_000);
    }
}

#[test]
fn trap_and_not_started_outcomes_apply_exact_billing_rules() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("g1", 10_000), 1_000), Ok(()));

    // Trapped invocation bills trap_guest_charge (50) + host_units (20), ignoring measured guest_units (299).
    let quote_trap = sample_quote("q-trap", 300, 100, 50, 5_000);
    assert_eq!(ledger.reserve("inv-trap", "g1", &quote_trap, 1_000), Ok(()));
    let trap_res = ledger.settle(
        "inv-trap",
        &Measurement {
            outcome: ExecutionOutcome::Trapped,
            guest_units: 299,
            host_units: 20,
            effect_receipts: Vec::new(),
        },
    );
    assert!(trap_res.is_ok());
    if let Ok(r) = trap_res {
        assert_eq!(r.debited_guest, 50);
        assert_eq!(r.debited_host, 20);
        assert_eq!(r.released, 330);
    }

    // NotStarted releases the full reservation with zero debits.
    let quote_ns = sample_quote("q-ns", 200, 50, 25, 5_000);
    assert_eq!(ledger.reserve("inv-ns", "g1", &quote_ns, 1_000), Ok(()));
    let ns_res = ledger.settle(
        "inv-ns",
        &Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: 0,
            host_units: 0,
            effect_receipts: Vec::new(),
        },
    );
    assert!(ns_res.is_ok());
    if let Ok(r) = ns_res {
        assert_eq!(r.debited_total(), 0);
        assert_eq!(r.released, 250);
    }

    if let Some(bal) = ledger.balance("g1") {
        assert_eq!(bal.available, 930);
        assert_eq!(bal.consumed, 70);
        assert_eq!(bal.total(), 1_000);
    }
}

#[test]
fn split_enforces_narrowing_and_parent_revocation_blocks_child_reserves() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("root", 10_000), 500), Ok(()));

    // Widening expiry past parent (10_001 > 10_000) is refused.
    let widening_child = BudgetGrant {
        grant_id: String::from("child-wide"),
        parent: Some(String::from("root")),
        payer: String::from("acct-1"),
        executor: Some(String::from("exec-us-west")),
        effect_classes: effect_set(&["kv"]),
        expires_at_ms: 10_001,
        revoked: false,
    };
    assert_eq!(
        ledger.split(widening_child, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Valid narrowing split debits parent and credits child.
    let valid_child = BudgetGrant {
        grant_id: String::from("child-ok"),
        parent: Some(String::from("root")),
        payer: String::from("acct-1"),
        executor: Some(String::from("exec-us-west")),
        effect_classes: effect_set(&["kv"]),
        expires_at_ms: 8_000,
        revoked: false,
    };
    assert_eq!(ledger.split(valid_child, 200, 1_000), Ok(()));
    if let (Some(parent_bal), Some(child_bal)) =
        (ledger.balance("root"), ledger.balance("child-ok"))
    {
        assert_eq!(parent_bal.available, 300);
        assert_eq!(child_bal.available, 200);
    }

    // Revoking parent blocks reservations on child grant.
    assert_eq!(ledger.revoke("root"), Ok(()));
    let quote = sample_quote("q-child", 50, 50, 10, 5_000);
    assert_eq!(
        ledger.reserve("inv-child", "child-ok", &quote, 1_000),
        Err(BudgetRefusal::Revoked(String::from("root")))
    );
}
