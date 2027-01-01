//! Integration tests for `id_caps::fuel_budget` (#22100).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

fn effect_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn root_grant(id: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: "payer-alpha".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effect_set(&["kv.read", "net.fetch"]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(id: &str, max_guest: u64, max_host: u64, trap_charge: u64) -> FuelQuote {
    FuelQuote {
        quote_id: id.to_owned(),
        app_digest: "sha256:app-001".to_owned(),
        executor: "exec-1".to_owned(),
        payer: "payer-alpha".to_owned(),
        effect_classes: effect_set(&["kv.read"]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_charge,
        schedule_version: 1,
        expires_at_ms: 10_000,
    }
}

#[test]
fn issue_reserve_settle_succeeded_and_idempotency() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.grant_count(), 0);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 0);

    assert_eq!(ledger.issue(root_grant("g-root", 20_000), 1_000), Ok(()));
    assert_eq!(ledger.grant_count(), 1);
    assert_eq!(
        ledger.issue(root_grant("g-root", 20_000), 1_000),
        Err(BudgetRefusal::DuplicateGrant("g-root".to_owned()))
    );

    let quote = sample_quote("q-1", 300, 200, 150);
    assert_eq!(ledger.reserve("inv-1", "g-root", &quote, 1_000), Ok(()));
    // Identical repeat reserve is idempotent.
    assert_eq!(ledger.reserve("inv-1", "g-root", &quote, 1_000), Ok(()));
    assert!(ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.open_reservation_count(), 1);

    // Reusing the same invocation ID with a different quote conflicts.
    let other_quote = sample_quote("q-2", 100, 100, 50);
    assert_eq!(
        ledger.reserve("inv-1", "g-root", &other_quote, 1_000),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    assert_eq!(
        ledger.balance("g-root"),
        Some(GrantBalance {
            available: 500,
            reserved: 500,
            consumed: 0,
        })
    );

    let measurement = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 120,
        host_units: 80,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    let settled = ledger.settle("inv-1", &measurement);
    assert!(settled.is_ok());
    if let Ok(receipt) = settled {
        assert_eq!(receipt.reserved_total(), 500);
        assert_eq!(receipt.debited_total(), 200);
        assert_eq!(receipt.released, 300);
        assert_eq!(receipt.outcome, ExecutionOutcome::Succeeded);
        assert_eq!(ledger.receipt("inv-1"), Some(&receipt));
        // Idempotent settle returns the identical receipt.
        assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));
    }

    assert!(!ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 1);

    let bal = ledger.balance("g-root");
    assert_eq!(
        bal,
        Some(GrantBalance {
            available: 800,
            reserved: 0,
            consumed: 200,
        })
    );
    if let Some(b) = bal {
        assert_eq!(b.total(), 1_000);
        assert!(!b.is_exhausted());
    }

    // Conflicting settle on an already-settled invocation returns Conflict.
    let conflicting = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 121,
        host_units: 80,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    assert_eq!(
        ledger.settle("inv-1", &conflicting),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );
}

#[test]
fn trapped_bills_trap_charge_and_not_started_bills_zero() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("g-1", 20_000), 1_000), Ok(()));

    let q_trap = sample_quote("q-trap", 300, 100, 90);
    assert_eq!(ledger.reserve("inv-trap", "g-1", &q_trap, 1_000), Ok(()));
    let trap_m = Measurement {
        outcome: ExecutionOutcome::Trapped,
        guest_units: 299,
        host_units: 25,
        effect_receipts: Vec::new(),
    };
    if let Ok(r) = ledger.settle("inv-trap", &trap_m) {
        assert_eq!(r.debited_guest, 90);
        assert_eq!(r.debited_host, 25);
        assert_eq!(r.released, 285);
    } else {
        assert!(false, "trapped settlement should succeed");
    }

    let q_ns = sample_quote("q-ns", 200, 100, 50);
    assert_eq!(ledger.reserve("inv-ns", "g-1", &q_ns, 1_000), Ok(()));
    let ns_m = Measurement {
        outcome: ExecutionOutcome::NotStarted,
        guest_units: 100,
        host_units: 50,
        effect_receipts: Vec::new(),
    };
    if let Ok(r) = ledger.settle("inv-ns", &ns_m) {
        assert_eq!(r.debited_guest, 0);
        assert_eq!(r.debited_host, 0);
        assert_eq!(r.released, 300);
    } else {
        assert!(false, "not-started settlement should succeed");
    }
}

#[test]
fn split_narrows_parent_rejects_widening_and_revocation_propagates() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("g-parent", 20_000), 500), Ok(()));

    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "payer-alpha".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 15_000,
        revoked: false,
    };
    assert_eq!(ledger.split(child, 300, 1_000), Ok(()));
    assert_eq!(
        ledger.balance("g-parent"),
        Some(GrantBalance {
            available: 200,
            reserved: 0,
            consumed: 0,
        })
    );
    assert_eq!(
        ledger.balance("g-child"),
        Some(GrantBalance {
            available: 300,
            reserved: 0,
            consumed: 0,
        })
    );

    // Widening expiry beyond parent is refused.
    let wide_child = BudgetGrant {
        grant_id: "g-wide".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "payer-alpha".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 25_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(wide_child, 50, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Overdrafting parent is refused.
    let big_child = BudgetGrant {
        grant_id: "g-big".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "payer-alpha".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 12_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(big_child, 250, 1_000),
        Err(BudgetRefusal::Insufficient {
            needed: 250,
            available: 200,
        })
    );

    // Revoking parent blocks descendant reservations.
    assert_eq!(ledger.revoke("g-parent"), Ok(()));
    let quote = sample_quote("q-after-revoke", 50, 50, 10);
    assert_eq!(
        ledger.reserve("inv-revoked", "g-child", &quote, 1_000),
        Err(BudgetRefusal::Revoked("g-parent".to_owned()))
    );
}
