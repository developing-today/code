//! Integration tests for `id_caps::fuel_budget` quote, reserve, settle, split, and revocation.
//!
//! Refs #4403, #22100.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};

fn root_grant(id: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: "acct-payer".to_owned(),
        executor: None,
        effect_classes: BTreeSet::from(["kv.read".to_owned(), "kv.write".to_owned()]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(quote_id: &str, max_guest: u64, max_host: u64, trap_charge: u64) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "sha256:app-v1".to_owned(),
        executor: "exec-us-west".to_owned(),
        payer: "acct-payer".to_owned(),
        effect_classes: BTreeSet::from(["kv.read".to_owned()]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_charge,
        schedule_version: 1,
        expires_at_ms: 10_000,
    }
}

#[test]
fn reserve_and_settle_conserve_units_across_succeeded_trapped_and_not_started() {
    let mut ledger = FuelLedger::new();
    assert!(ledger.issue(root_grant("g-root", 20_000), 1_000).is_ok());
    assert_eq!(ledger.grant_count(), 1);

    // 1. Succeeded invocation: reserve 300 (200 guest + 100 host), debit 150, release 150.
    let q1 = sample_quote("q-1", 200, 100, 50);
    assert!(ledger.reserve("inv-1", "g-root", &q1, 1_000).is_ok());
    // Idempotent reserve replay is a no-op.
    assert!(ledger.reserve("inv-1", "g-root", &q1, 1_000).is_ok());
    assert_eq!(ledger.open_reservation_count(), 1);
    assert!(ledger.has_open_reservation("inv-1"));

    let m1 = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 120,
        host_units: 30,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    let r1 = ledger.settle("inv-1", &m1);
    assert!(r1.is_ok());
    if let Ok(rcpt) = r1 {
        assert_eq!(rcpt.reserved_total(), 300);
        assert_eq!(rcpt.debited_total(), 150);
        assert_eq!(rcpt.released, 150);
        // Idempotent settle replay returns the exact same receipt.
        assert_eq!(ledger.settle("inv-1", &m1), Ok(rcpt.clone()));
        assert_eq!(ledger.receipt("inv-1"), Some(&rcpt));
    }
    // Conflicting measurement for already-settled invocation is refused.
    let conflict_m1 = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 121,
        host_units: 30,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    assert_eq!(
        ledger.settle("inv-1", &conflict_m1),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    // 2. Trapped invocation: bills trap_guest_charge (50) regardless of measured guest_units.
    let q2 = sample_quote("q-2", 200, 100, 50);
    assert!(ledger.reserve("inv-2", "g-root", &q2, 1_000).is_ok());
    let m2 = Measurement {
        outcome: ExecutionOutcome::Trapped,
        guest_units: 999_999,
        host_units: 20,
        effect_receipts: vec![],
    };
    let r2 = ledger.settle("inv-2", &m2);
    assert!(r2.is_ok());
    if let Ok(rcpt) = r2 {
        assert_eq!(rcpt.debited_guest, 50);
        assert_eq!(rcpt.debited_host, 20);
        assert_eq!(rcpt.released, 230);
    }

    // 3. NotStarted invocation: bills 0 and releases entire reservation.
    let q3 = sample_quote("q-3", 100, 50, 25);
    assert!(ledger.reserve("inv-3", "g-root", &q3, 1_000).is_ok());
    let m3 = Measurement {
        outcome: ExecutionOutcome::NotStarted,
        guest_units: 100,
        host_units: 50,
        effect_receipts: vec![],
    };
    let r3 = ledger.settle("inv-3", &m3);
    assert!(r3.is_ok());
    if let Ok(rcpt) = r3 {
        assert_eq!(rcpt.debited_total(), 0);
        assert_eq!(rcpt.released, 150);
    }

    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 3);
    let bal = ledger.balance("g-root");
    assert!(bal.is_some());
    if let Some(b) = bal {
        assert_eq!(b.consumed, 220);
        assert_eq!(b.reserved, 0);
        assert_eq!(b.available, 780);
        assert_eq!(b.total(), 1_000);
        assert!(!b.is_exhausted());
    }
}

#[test]
fn split_narrowing_revocation_cascade_and_guard_refusals_leave_balances_intact() {
    let mut ledger = FuelLedger::new();
    assert!(ledger.issue(root_grant("g-parent", 20_000), 500).is_ok());

    // Widening expiry on child split is refused.
    let wide_child = BudgetGrant {
        grant_id: "g-wide".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "acct-payer".to_owned(),
        executor: Some("exec-us-west".to_owned()),
        effect_classes: BTreeSet::from(["kv.read".to_owned()]),
        expires_at_ms: 25_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(wide_child, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Valid narrowed child split debits parent and credits child.
    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "acct-payer".to_owned(),
        executor: Some("exec-us-west".to_owned()),
        effect_classes: BTreeSet::from(["kv.read".to_owned()]),
        expires_at_ms: 15_000,
        revoked: false,
    };
    assert!(ledger.split(child, 200, 1_000).is_ok());
    assert_eq!(ledger.balance("g-parent").map(|b| b.available), Some(300));
    assert_eq!(ledger.balance("g-child").map(|b| b.available), Some(200));

    // InvalidQuote (trap_guest_charge > max_guest_units) is refused.
    let bad_quote = sample_quote("q-bad", 50, 50, 60);
    assert_eq!(
        ledger.reserve("inv-bad", "g-child", &bad_quote, 1_000),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Reserve valid quote then attempt OverReserve settlement.
    let ok_quote = sample_quote("q-ok", 80, 20, 10);
    assert!(
        ledger
            .reserve("inv-ok", "g-child", &ok_quote, 1_000)
            .is_ok()
    );
    let over = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 81,
        host_units: 20,
        effect_receipts: vec![],
    };
    assert_eq!(
        ledger.settle("inv-ok", &over),
        Err(BudgetRefusal::OverReserve)
    );

    // Revoking parent cascades and blocks new reservations on child.
    assert!(ledger.revoke("g-parent").is_ok());
    assert_eq!(
        ledger.reserve("inv-after-revoke", "g-child", &ok_quote, 1_000),
        Err(BudgetRefusal::Revoked("g-parent".to_owned()))
    );
}
