//! Integration tests for metered fuel budget quote/reserve/split/revoke/settle lifecycle (Refs #22100).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

fn effects(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn root_grant(grant_id: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: None,
        payer: "alice".to_owned(),
        executor: None,
        effect_classes: effects(&["kv.read", "kv.write"]),
        expires_at_ms,
        revoked: false,
    }
}

fn sample_quote(quote_id: &str, max_guest: u64, max_host: u64, trap_charge: u64) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "sha256:app-1".to_owned(),
        executor: "exec-1".to_owned(),
        payer: "alice".to_owned(),
        effect_classes: effects(&["kv.read"]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_charge,
        schedule_version: 1,
        expires_at_ms: 10_000,
    }
}

#[test]
fn issue_reserve_settle_idempotency_and_conservation_of_units() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g-root", 20_000), 1_000)?;
    assert_eq!(ledger.grant_count(), 1);
    assert_eq!(
        ledger.issue(root_grant("g-root", 20_000), 500),
        Err(BudgetRefusal::DuplicateGrant("g-root".to_owned()))
    );

    let quote = sample_quote("q-1", 300, 100, 50);
    ledger.reserve("inv-1", "g-root", &quote, 1_000)?;
    // Idempotent repeat of identical reservation succeeds with no double-debit.
    ledger.reserve("inv-1", "g-root", &quote, 1_000)?;
    assert!(ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.open_reservation_count(), 1);

    // Conflicting reuse of invocation ID is refused.
    let other_quote = sample_quote("q-2", 200, 100, 50);
    assert_eq!(
        ledger.reserve("inv-1", "g-root", &other_quote, 1_000),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    let during = ledger.balance("g-root");
    assert_eq!(
        during,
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
    let receipt = ledger.settle("inv-1", &measurement)?;
    assert_eq!(receipt.reserved_total(), 400);
    assert_eq!(receipt.debited_total(), 150);
    assert_eq!(receipt.released, 250);
    assert_eq!(ledger.settled_count(), 1);
    assert!(!ledger.has_open_reservation("inv-1"));

    // Idempotent re-settlement returns identical receipt; conflicting measurement fails.
    assert_eq!(ledger.settle("inv-1", &measurement)?, receipt);
    let conflicting = Measurement {
        guest_units: 121,
        ..measurement
    };
    assert_eq!(
        ledger.settle("inv-1", &conflicting),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    let after = ledger.balance("g-root");
    assert_eq!(
        after,
        Some(GrantBalance {
            available: 850,
            reserved: 0,
            consumed: 150,
        })
    );
    assert_eq!(after.map(|b| b.total()), Some(1_000));
    assert!(ledger.receipt("inv-1").is_some());
    Ok(())
}

#[test]
fn trapped_and_not_started_settlements_bill_trap_charge_or_zero() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g-root", 20_000), 500)?;

    let quote = sample_quote("q-trap", 200, 50, 40);
    ledger.reserve("inv-trap", "g-root", &quote, 1_000)?;
    let trap_receipt = ledger.settle(
        "inv-trap",
        &Measurement {
            outcome: ExecutionOutcome::Trapped,
            guest_units: 199,
            host_units: 10,
            effect_receipts: Vec::new(),
        },
    )?;
    assert_eq!(trap_receipt.debited_guest, 40);
    assert_eq!(trap_receipt.debited_host, 10);
    assert_eq!(trap_receipt.released, 200);

    let not_started_quote = sample_quote("q-noop", 100, 50, 20);
    ledger.reserve("inv-noop", "g-root", &not_started_quote, 1_000)?;
    let noop_receipt = ledger.settle(
        "inv-noop",
        &Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: 99,
            host_units: 49,
            effect_receipts: Vec::new(),
        },
    )?;
    assert_eq!(noop_receipt.debited_total(), 0);
    assert_eq!(noop_receipt.released, 150);
    Ok(())
}

#[test]
fn split_enforces_narrowing_and_ancestor_revocation_blocks_descendants() -> Result<(), BudgetRefusal>
{
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g-parent", 20_000), 500)?;

    // Widening expiry is refused without mutating parent balance.
    let too_late = BudgetGrant {
        grant_id: "g-bad-exp".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "alice".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effects(&["kv.read"]),
        expires_at_ms: 25_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(too_late, 100, 1_000),
        Err(BudgetRefusal::Widening)
    );

    // Extra effect class is refused.
    let extra_effect = BudgetGrant {
        grant_id: "g-bad-eff".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "alice".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effects(&["kv.read", "net.http"]),
        expires_at_ms: 15_000,
        revoked: false,
    };
    assert_eq!(
        ledger.split(extra_effect, 100, 1_000),
        Err(BudgetRefusal::EffectNotAllowed("net.http".to_owned()))
    );

    // Valid narrow split debits parent and funds child.
    let child = BudgetGrant {
        grant_id: "g-child".to_owned(),
        parent: Some("g-parent".to_owned()),
        payer: "alice".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effects(&["kv.read"]),
        expires_at_ms: 15_000,
        revoked: false,
    };
    ledger.split(child, 200, 1_000)?;
    assert_eq!(ledger.balance("g-parent").map(|b| b.available), Some(300));
    assert_eq!(ledger.balance("g-child").map(|b| b.available), Some(200));

    // Revoking parent blocks reservation on child.
    ledger.revoke("g-parent")?;
    let quote = sample_quote("q-child", 50, 10, 5);
    assert_eq!(
        ledger.reserve("inv-child", "g-child", &quote, 1_000),
        Err(BudgetRefusal::Revoked("g-parent".to_owned()))
    );
    Ok(())
}

#[test]
fn invalid_quotes_and_over_reserve_are_refused_atomically() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("g-root", 20_000), 100)?;

    let bad_trap = sample_quote("q-bad-trap", 50, 10, 51);
    assert_eq!(
        ledger.reserve("inv-bad", "g-root", &bad_trap, 1_000),
        Err(BudgetRefusal::InvalidQuote)
    );

    let expired = sample_quote("q-exp", 50, 10, 10);
    assert_eq!(
        ledger.reserve("inv-exp", "g-root", &expired, 10_000),
        Err(BudgetRefusal::Expired)
    );

    let too_big = sample_quote("q-big", 80, 30, 10);
    assert_eq!(
        ledger.reserve("inv-big", "g-root", &too_big, 1_000),
        Err(BudgetRefusal::Insufficient {
            needed: 110,
            available: 100,
        })
    );

    let ok_quote = sample_quote("q-ok", 60, 40, 10);
    ledger.reserve("inv-ok", "g-root", &ok_quote, 1_000)?;
    assert_eq!(
        ledger.balance("g-root").map(|b| b.is_exhausted()),
        Some(true)
    );
    assert_eq!(
        ledger.settle(
            "inv-ok",
            &Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: 61,
                host_units: 0,
                effect_receipts: Vec::new(),
            }
        ),
        Err(BudgetRefusal::OverReserve)
    );
    Ok(())
}
