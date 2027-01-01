//! Integration tests for `id_caps::fuel_budget` covering root grant issuance,
//! narrowing child splits, ancestor revocation cascades, idempotent reserve &
//! settle, trap/not-started billing semantics, and zero-mutation refusal paths.
//!
//! Refs #22100.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn effects(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn root_grant(id: &str, payer: &str, executor: Option<&str>, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effects(&["net.fetch", "store.read", "store.write"]),
        expires_at_ms,
        revoked: false,
    }
}

fn quote(
    quote_id: &str,
    payer: &str,
    executor: &str,
    effect_classes: &[&str],
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "blake3:app-v1".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: effects(effect_classes),
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

#[test]
fn issue_reserve_settle_lifecycle_and_idempotence() -> TestResult {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.grant_count(), 0);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 0);

    ledger.issue(root_grant("g-root", "alice", None, 10_000), 1_000)?;
    assert_eq!(ledger.grant_count(), 1);
    let bal0 = ledger.balance("g-root").ok_or("missing root balance")?;
    assert_eq!(
        bal0,
        GrantBalance {
            available: 1_000,
            reserved: 0,
            consumed: 0,
        }
    );
    assert_eq!(bal0.total(), 1_000);
    assert!(!bal0.is_exhausted());

    // Duplicate root grant ID is refused without altering balance.
    assert_eq!(
        ledger.issue(root_grant("g-root", "alice", None, 10_000), 500),
        Err(BudgetRefusal::DuplicateGrant("g-root".to_owned()))
    );

    let q = quote(
        "q-1",
        "alice",
        "exec-a",
        &["store.read"],
        300,
        100,
        50,
        9_000,
    );
    ledger.reserve("inv-1", "g-root", &q, 1_000)?;
    // Repeating identical reserve is an idempotent no-op.
    ledger.reserve("inv-1", "g-root", &q, 1_000)?;
    assert_eq!(ledger.open_reservation_count(), 1);
    assert!(ledger.has_open_reservation("inv-1"));

    let bal_res = ledger.balance("g-root").ok_or("missing reserved balance")?;
    assert_eq!(bal_res.available, 600);
    assert_eq!(bal_res.reserved, 400);
    assert_eq!(bal_res.consumed, 0);
    assert_eq!(bal_res.total(), 1_000);

    // Reusing inv-1 with a different quote is a Conflict.
    let q_other = quote(
        "q-2",
        "alice",
        "exec-a",
        &["store.read"],
        200,
        100,
        50,
        9_000,
    );
    assert_eq!(
        ledger.reserve("inv-1", "g-root", &q_other, 1_000),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    let m = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 120,
        host_units: 30,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    let receipt = ledger.settle("inv-1", &m)?;
    assert_eq!(receipt.reserved_total(), 400);
    assert_eq!(receipt.debited_total(), 150);
    assert_eq!(receipt.released, 250);
    assert_eq!(receipt.outcome, ExecutionOutcome::Succeeded);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert!(!ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.settled_count(), 1);
    assert_eq!(ledger.receipt("inv-1"), Some(&receipt));

    // Idempotent re-settle returns identical receipt; differing measurement conflicts.
    assert_eq!(ledger.settle("inv-1", &m)?, receipt);
    let m_diff = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 121,
        host_units: 30,
        effect_receipts: vec!["rcpt-1".to_owned()],
    };
    assert_eq!(
        ledger.settle("inv-1", &m_diff),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    let bal_after = ledger.balance("g-root").ok_or("missing settled balance")?;
    assert_eq!(bal_after.available, 850);
    assert_eq!(bal_after.reserved, 0);
    assert_eq!(bal_after.consumed, 150);
    assert_eq!(bal_after.total(), 1_000);
    Ok(())
}

#[test]
fn trapped_and_not_started_outcomes_bill_correctly_and_reject_over_reserve() -> TestResult {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g1", "bob", Some("exec-1"), 20_000), 500)?;

    // Trapped invocation bills trap_guest_charge (40), ignoring measured guest_units (999).
    let q_trap = quote("qt", "bob", "exec-1", &["store.read"], 200, 100, 40, 15_000);
    ledger.reserve("inv-trap", "g1", &q_trap, 1_000)?;
    let r_trap = ledger.settle(
        "inv-trap",
        &Measurement {
            outcome: ExecutionOutcome::Trapped,
            guest_units: 999,
            host_units: 25,
            effect_receipts: Vec::new(),
        },
    )?;
    assert_eq!(r_trap.debited_guest, 40);
    assert_eq!(r_trap.debited_host, 25);
    assert_eq!(r_trap.released, 235);

    // NotStarted releases 100% of reserved units.
    let q_ns = quote("qns", "bob", "exec-1", &["store.read"], 100, 50, 10, 15_000);
    ledger.reserve("inv-ns", "g1", &q_ns, 1_000)?;
    let r_ns = ledger.settle(
        "inv-ns",
        &Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: 99,
            host_units: 49,
            effect_receipts: Vec::new(),
        },
    )?;
    assert_eq!(r_ns.debited_total(), 0);
    assert_eq!(r_ns.released, 150);

    // OverReserve refuses without closing reservation.
    let q_over = quote("qo", "bob", "exec-1", &["store.read"], 50, 50, 10, 15_000);
    ledger.reserve("inv-over", "g1", &q_over, 1_000)?;
    assert_eq!(
        ledger.settle(
            "inv-over",
            &Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: 51,
                host_units: 0,
                effect_receipts: Vec::new(),
            },
        ),
        Err(BudgetRefusal::OverReserve)
    );
    assert!(ledger.has_open_reservation("inv-over"));
    Ok(())
}

#[test]
fn split_narrowing_rules_and_ancestor_revocation_cascade() -> TestResult {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("parent", "carol", None, 10_000), 600)?;

    // Narrowing child succeeds and debits parent.
    let child = BudgetGrant {
        grant_id: "child".to_owned(),
        parent: Some("parent".to_owned()),
        payer: "carol".to_owned(),
        executor: Some("exec-x".to_owned()),
        effect_classes: effects(&["store.read"]),
        expires_at_ms: 8_000,
        revoked: false,
    };
    ledger.split(child, 250, 1_000)?;
    assert_eq!(ledger.balance("parent").ok_or("parent")?.available, 350);
    assert_eq!(ledger.balance("child").ok_or("child")?.available, 250);

    // Widening expiry is refused.
    let wider_expiry = BudgetGrant {
        grant_id: "bad-exp".to_owned(),
        parent: Some("child".to_owned()),
        payer: "carol".to_owned(),
        executor: Some("exec-x".to_owned()),
        effect_classes: effects(&["store.read"]),
        expires_at_ms: 9_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(wider_expiry, 50, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Widening executor from Some("exec-x") to None is refused.
    let wider_exec = BudgetGrant {
        grant_id: "bad-exec".to_owned(),
        parent: Some("child".to_owned()),
        payer: "carol".to_owned(),
        executor: None,
        effect_classes: effects(&["store.read"]),
        expires_at_ms: 7_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(wider_exec, 50, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Requesting disallowed effect class is refused.
    let bad_eff = BudgetGrant {
        grant_id: "bad-eff".to_owned(),
        parent: Some("child".to_owned()),
        payer: "carol".to_owned(),
        executor: Some("exec-x".to_owned()),
        effect_classes: effects(&["store.write"]),
        expires_at_ms: 7_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(bad_eff, 50, 1_000),
        Err(BudgetRefusal::EffectNotAllowed("store.write".to_owned()))
    );

    // Revoking parent blocks reservations against child.
    ledger.revoke("parent")?;
    let q = quote(
        "q-rev",
        "carol",
        "exec-x",
        &["store.read"],
        50,
        10,
        5,
        7_000,
    );
    assert_eq!(
        ledger.reserve("inv-rev", "child", &q, 1_000),
        Err(BudgetRefusal::Revoked("parent".to_owned()))
    );
    assert_eq!(ledger.open_reservation_count(), 0);
    Ok(())
}

#[test]
fn quote_and_grant_guard_refusals_and_display_messages() -> TestResult {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g", "dana", Some("exec-1"), 5_000), 100)?;

    // trap_guest_charge > max_guest_units -> InvalidQuote.
    let bad_trap = quote(
        "q-bad",
        "dana",
        "exec-1",
        &["store.read"],
        20,
        10,
        25,
        4_000,
    );
    assert_eq!(
        ledger.reserve("i1", "g", &bad_trap, 1_000),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Expired quote -> Expired.
    let expired_q = quote("q-exp", "dana", "exec-1", &["store.read"], 20, 10, 5, 1_000);
    assert_eq!(
        ledger.reserve("i2", "g", &expired_q, 1_000),
        Err(BudgetRefusal::Expired)
    );

    // Wrong payer -> WrongPayer.
    let wrong_payer = quote("q-wp", "eve", "exec-1", &["store.read"], 20, 10, 5, 4_000);
    assert_eq!(
        ledger.reserve("i3", "g", &wrong_payer, 1_000),
        Err(BudgetRefusal::WrongPayer)
    );

    // Wrong executor -> WrongExecutor.
    let wrong_exec = quote("q-we", "dana", "exec-2", &["store.read"], 20, 10, 5, 4_000);
    assert_eq!(
        ledger.reserve("i4", "g", &wrong_exec, 1_000),
        Err(BudgetRefusal::WrongExecutor)
    );

    // Insufficient funds -> Insufficient { needed: 150, available: 100 }.
    let too_big = quote(
        "q-big",
        "dana",
        "exec-1",
        &["store.read"],
        100,
        50,
        10,
        4_000,
    );
    assert_eq!(
        ledger.reserve("i5", "g", &too_big, 1_000),
        Err(BudgetRefusal::Insufficient {
            needed: 150,
            available: 100,
        })
    );

    // Display formatting is non-empty for refusal variants.
    assert!(!BudgetRefusal::OverReserve.to_string().is_empty());
    assert!(
        !BudgetRefusal::UnknownInvocation("x".to_owned())
            .to_string()
            .is_empty()
    );
    assert!(GrantBalance::default().is_exhausted());
    Ok(())
}
