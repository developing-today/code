//! Lifecycle, delegation narrowing, idempotency, and settlement invariants for
//! [`id_caps::fuel_budget`].

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};

fn effect_set(classes: &[&str]) -> BTreeSet<String> {
    classes.iter().map(|c| (*c).to_owned()).collect()
}

fn root_grant(id: &str, executor: Option<&str>, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: "acct-alpha".to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effect_set(&["kv.read", "kv.write", "http.get"]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(
    quote_id: &str,
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "sha256:app-01".to_owned(),
        executor: "exec-us-central".to_owned(),
        payer: "acct-alpha".to_owned(),
        effect_classes: effect_set(&["kv.read"]),
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 3,
        expires_at_ms,
    }
}

#[test]
fn issue_duplicate_and_split_narrowing_preserve_balance_conservation() {
    let mut ledger = FuelLedger::new();
    let root = root_grant("g-root", None, 10_000);
    assert_eq!(ledger.issue(root.clone(), 1_000), Ok(()));
    assert_eq!(
        ledger.issue(root, 500),
        Err(BudgetRefusal::DuplicateGrant("g-root".to_owned()))
    );
    assert_eq!(ledger.grant_count(), 1);

    // Reject splitting without a parent or with widening payer/effect/executor/expiry.
    let orphan = BudgetGrant {
        grant_id: "g-orphan".to_owned(),
        parent: None,
        payer: "acct-alpha".to_owned(),
        executor: None,
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 5_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(orphan, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );

    let wrong_payer = BudgetGrant {
        grant_id: "g-wrong-payer".to_owned(),
        parent: Some("g-root".to_owned()),
        payer: "acct-beta".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 5_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(wrong_payer, 100, 1_000),
        Err(BudgetRefusal::WrongPayer)
    );

    let extra_effect = BudgetGrant {
        grant_id: "g-extra-effect".to_owned(),
        parent: Some("g-root".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read", "net.raw"]),
        expires_at_ms: 5_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(extra_effect, 100, 1_000),
        Err(BudgetRefusal::EffectNotAllowed("net.raw".to_owned()))
    );

    let later_expiry = BudgetGrant {
        grant_id: "g-late".to_owned(),
        parent: Some("g-root".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 10_001,
        revoked: false,
    };
    assert_eq!(
        ledger.split(later_expiry, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Valid narrowing split: None executor -> pinned executor, subset effects, earlier expiry.
    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-root".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read", "kv.write"]),
        expires_at_ms: 8_000,
        revoked: false,
    };
    assert_eq!(ledger.split(child, 400, 1_000), Ok(()));

    // Grandchild cannot widen executor back to None.
    let widen_exec = BudgetGrant {
        grant_id: "g-grand-wide".to_owned(),
        parent: Some("g-child".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: None,
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 7_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(widen_exec, 50, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Over-splitting fails with Insufficient and leaves balances unchanged.
    let too_much = BudgetGrant {
        grant_id: "g-too-much".to_owned(),
        parent: Some("g-child".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 7_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(too_much, 401, 1_000),
        Err(BudgetRefusal::Insufficient {
            needed: 401,
            available: 400,
        })
    );

    let root_bal = ledger.balance("g-root");
    let child_bal = ledger.balance("g-child");
    assert!(root_bal.is_some());
    assert!(child_bal.is_some());
    if let (Some(rb), Some(cb)) = (root_bal, child_bal) {
        assert_eq!(rb.available, 600);
        assert_eq!(cb.available, 400);
        assert_eq!(rb.total() + cb.total(), 1_000);
        assert!(!rb.is_exhausted());
    }
}

#[test]
fn ancestor_revocation_cascades_to_descendant_splits_and_reservations() {
    let mut ledger = FuelLedger::new();
    assert_eq!(
        ledger.issue(root_grant("g-root", None, 20_000), 1_000),
        Ok(())
    );

    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-root".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 15_000,
        revoked: false,
    };
    assert_eq!(ledger.split(child, 500, 1_000), Ok(()));

    let quote = sample_quote("q-open", 100, 50, 25, 12_000);
    assert_eq!(
        ledger.reserve("inv-before-revoke", "g-child", &quote, 1_500),
        Ok(())
    );
    assert!(ledger.has_open_reservation("inv-before-revoke"));

    // Revoking root blocks new reservations and splits on child, while unknown grant fails cleanly.
    assert_eq!(
        ledger.revoke("g-missing"),
        Err(BudgetRefusal::UnknownGrant("g-missing".to_owned()))
    );
    assert_eq!(ledger.revoke("g-root"), Ok(()));

    let next_quote = sample_quote("q-after", 40, 10, 10, 12_000);
    assert_eq!(
        ledger.reserve("inv-after-revoke", "g-child", &next_quote, 2_000),
        Err(BudgetRefusal::Revoked("g-root".to_owned()))
    );

    let grandchild = BudgetGrant {
        grant_id: "g-grand".to_owned(),
        parent: Some("g-child".to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-us-central".to_owned()),
        effect_classes: effect_set(&["kv.read"]),
        expires_at_ms: 14_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(grandchild, 100, 2_000),
        Err(BudgetRefusal::Revoked("g-root".to_owned()))
    );

    // Already-open reservation can still settle cleanly.
    let measurement = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 60,
        host_units: 20,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    let receipt = ledger.settle("inv-before-revoke", &measurement);
    assert!(receipt.is_ok());
    if let Ok(r) = receipt {
        assert_eq!(r.reserved_total(), 150);
        assert_eq!(r.debited_total(), 80);
        assert_eq!(r.released, 70);
    }
}

#[test]
fn reserve_validation_idempotency_and_conflict_boundaries() {
    let mut ledger = FuelLedger::new();
    assert_eq!(
        ledger.issue(root_grant("g-pinned", Some("exec-us-central"), 5_000), 300),
        Ok(())
    );

    // Invalid quote: trap_guest_charge > max_guest_units.
    let bad_trap = sample_quote("q-bad-trap", 50, 20, 51, 4_000);
    assert_eq!(
        ledger.reserve("inv-1", "g-pinned", &bad_trap, 1_000),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Invalid quote: guest + host overflows u64.
    let overflow_quote = sample_quote("q-overflow", u64::MAX, 1, 0, 4_000);
    assert_eq!(
        ledger.reserve("inv-2", "g-pinned", &overflow_quote, 1_000),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Boundary expiry: expires_at_ms <= now_ms is expired.
    let expired_quote = sample_quote("q-exp", 50, 20, 10, 1_000);
    assert_eq!(
        ledger.reserve("inv-3", "g-pinned", &expired_quote, 1_000),
        Err(BudgetRefusal::Expired)
    );

    // Wrong executor and disallowed effect class.
    let mut wrong_exec = sample_quote("q-exec", 50, 20, 10, 4_000);
    wrong_exec.executor = "exec-eu-west".to_owned();
    assert_eq!(
        ledger.reserve("inv-4", "g-pinned", &wrong_exec, 1_000),
        Err(BudgetRefusal::WrongExecutor)
    );

    let mut bad_effect = sample_quote("q-eff", 50, 20, 10, 4_000);
    bad_effect.effect_classes = effect_set(&["kv.read", "fs.write"]);
    assert_eq!(
        ledger.reserve("inv-5", "g-pinned", &bad_effect, 1_000),
        Err(BudgetRefusal::EffectNotAllowed("fs.write".to_owned()))
    );

    // Idempotent reserve repeat succeeds without double-reserving; changed quote conflicts.
    let valid = sample_quote("q-ok", 100, 50, 30, 4_000);
    assert_eq!(ledger.reserve("inv-ok", "g-pinned", &valid, 1_000), Ok(()));
    assert_eq!(ledger.reserve("inv-ok", "g-pinned", &valid, 1_000), Ok(()));
    assert_eq!(ledger.open_reservation_count(), 1);
    if let Some(bal) = ledger.balance("g-pinned") {
        assert_eq!(bal.available, 150);
        assert_eq!(bal.reserved, 150);
    }

    let altered = sample_quote("q-ok-2", 90, 50, 30, 4_000);
    assert_eq!(
        ledger.reserve("inv-ok", "g-pinned", &altered, 1_000),
        Err(BudgetRefusal::Conflict("inv-ok".to_owned()))
    );
}

#[test]
fn settle_covers_succeeded_trapped_not_started_idempotency_and_over_reserve() {
    let mut ledger = FuelLedger::new();
    assert_eq!(
        ledger.issue(root_grant("g-main", None, 10_000), 500),
        Ok(())
    );

    let q_succ = sample_quote("q-succ", 100, 50, 40, 9_000);
    let q_trap = sample_quote("q-trap", 100, 50, 35, 9_000);
    let q_skip = sample_quote("q-skip", 100, 50, 20, 9_000);

    assert_eq!(ledger.reserve("inv-succ", "g-main", &q_succ, 1_000), Ok(()));
    assert_eq!(ledger.reserve("inv-trap", "g-main", &q_trap, 1_000), Ok(()));
    assert_eq!(ledger.reserve("inv-skip", "g-main", &q_skip, 1_000), Ok(()));
    assert_eq!(ledger.open_reservation_count(), 3);

    // Over-reserve check rejects without closing the open reservation.
    let over = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 101,
        host_units: 0,
        effect_receipts: Vec::new(),
    };
    assert_eq!(
        ledger.settle("inv-succ", &over),
        Err(BudgetRefusal::OverReserve)
    );
    assert!(ledger.has_open_reservation("inv-succ"));

    // 1. Succeeded: bills measured guest + host, releases remainder, idempotent on replay.
    let m_succ = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 70,
        host_units: 30,
        effect_receipts: vec!["h-a".to_owned()],
    };
    let r_succ = ledger.settle("inv-succ", &m_succ);
    assert_eq!(ledger.settle("inv-succ", &m_succ), r_succ);
    if let Ok(ref r) = r_succ {
        assert_eq!(r.debited_guest, 70);
        assert_eq!(r.debited_host, 30);
        assert_eq!(r.released, 50);
        assert_eq!(r.outcome, ExecutionOutcome::Succeeded);
    }

    // Re-settling with a different measurement or re-reserving a settled invocation conflicts.
    let m_diff = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 65,
        host_units: 30,
        effect_receipts: vec!["h-a".to_owned()],
    };
    assert_eq!(
        ledger.settle("inv-succ", &m_diff),
        Err(BudgetRefusal::Conflict("inv-succ".to_owned()))
    );
    assert_eq!(
        ledger.reserve("inv-succ", "g-main", &q_succ, 1_000),
        Err(BudgetRefusal::Conflict("inv-succ".to_owned()))
    );

    // 2. Trapped: ignores measured guest_units and bills quote.trap_guest_charge + host_units.
    let m_trap = Measurement {
        outcome: ExecutionOutcome::Trapped,
        guest_units: 999,
        host_units: 15,
        effect_receipts: vec!["h-b".to_owned()],
    };
    let r_trap = ledger.settle("inv-trap", &m_trap);
    assert!(r_trap.is_ok());
    if let Ok(r) = r_trap {
        assert_eq!(r.debited_guest, 35);
        assert_eq!(r.debited_host, 15);
        assert_eq!(r.released, 100);
        assert_eq!(r.outcome, ExecutionOutcome::Trapped);
    }

    // 3. NotStarted: bills zero and releases entire reservation.
    let m_skip = Measurement {
        outcome: ExecutionOutcome::NotStarted,
        guest_units: 80,
        host_units: 40,
        effect_receipts: Vec::new(),
    };
    let r_skip = ledger.settle("inv-skip", &m_skip);
    assert!(r_skip.is_ok());
    if let Ok(r) = r_skip {
        assert_eq!(r.debited_total(), 0);
        assert_eq!(r.released, 150);
        assert_eq!(r.outcome, ExecutionOutcome::NotStarted);
    }

    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 3);
    assert!(ledger.receipt("inv-trap").is_some());
    assert_eq!(
        ledger.settle("inv-unknown", &m_skip),
        Err(BudgetRefusal::UnknownInvocation("inv-unknown".to_owned()))
    );

    // Total conservation: 500 issued = 150 consumed (100 + 50 + 0) + 350 available + 0 reserved.
    if let Some(bal) = ledger.balance("g-main") {
        assert_eq!(bal.consumed, 150);
        assert_eq!(bal.reserved, 0);
        assert_eq!(bal.available, 350);
        assert_eq!(bal.total(), 500);
        assert!(!bal.is_exhausted());
    }
}
