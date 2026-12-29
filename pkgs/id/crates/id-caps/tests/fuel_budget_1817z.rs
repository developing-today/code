#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

const NOW_MS: u64 = 10_000;

fn effects(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn root_grant(id: &str) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: "acct-alpha".to_owned(),
        executor: None,
        effect_classes: effects(&["store", "net"]),
        expires_at_ms: 50_000,
        revoked: false,
    }
}

fn child_grant(id: &str, parent: &str) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: Some(parent.to_owned()),
        payer: "acct-alpha".to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: effects(&["store"]),
        expires_at_ms: 30_000,
        revoked: false,
    }
}

fn sample_quote(id: &str, guest: u64, host: u64, trap: u64) -> FuelQuote {
    FuelQuote {
        quote_id: id.to_owned(),
        app_digest: "sha256:app".to_owned(),
        executor: "exec-1".to_owned(),
        payer: "acct-alpha".to_owned(),
        effect_classes: effects(&["store"]),
        max_guest_units: guest,
        max_host_units: host,
        trap_guest_charge: trap,
        schedule_version: 2,
        expires_at_ms: 20_000,
    }
}

#[test]
fn lifecycle_reserve_idempotency_conflict_and_settlement_accounting() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("root"), 200)?;
    assert_eq!(ledger.grant_count(), 1);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.settled_count(), 0);

    let quote = sample_quote("q1", 60, 40, 25);
    ledger.reserve("inv-1", "root", &quote, NOW_MS)?;
    // Idempotent retry succeeds without double-reserving.
    ledger.reserve("inv-1", "root", &quote, NOW_MS)?;
    assert!(ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.open_reservation_count(), 1);
    assert_eq!(
        ledger.balance("root"),
        Some(GrantBalance {
            available: 100,
            reserved: 100,
            consumed: 0,
        })
    );

    // Conflicting reuse of an open invocation ID is refused cleanly.
    let other_quote = sample_quote("q2", 10, 0, 5);
    assert_eq!(
        ledger.reserve("inv-1", "root", &other_quote, NOW_MS),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    let measured = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 45,
        host_units: 15,
        effect_receipts: vec!["rcpt-a".to_owned()],
    };
    let receipt = ledger.settle("inv-1", &measured)?;
    assert_eq!(receipt.reserved_total(), 100);
    assert_eq!(receipt.debited_total(), 60);
    assert_eq!(receipt.released, 40);
    assert_eq!(ledger.receipt("inv-1"), Some(&receipt));
    assert!(!ledger.has_open_reservation("inv-1"));
    assert_eq!(ledger.settled_count(), 1);
    assert_eq!(
        ledger.balance("root"),
        Some(GrantBalance {
            available: 140,
            reserved: 0,
            consumed: 60,
        })
    );

    // Re-settling with identical measurement is idempotent; differing measurement conflicts.
    assert_eq!(ledger.settle("inv-1", &measured), Ok(receipt));
    let altered = Measurement {
        guest_units: 46,
        ..measured
    };
    assert_eq!(
        ledger.settle("inv-1", &altered),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );
    Ok(())
}

#[test]
fn trapped_and_not_started_outcomes_and_over_reserve_refusal() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("root"), 100)?;
    ledger.reserve(
        "inv-trap",
        "root",
        &sample_quote("q-trap", 40, 20, 15),
        NOW_MS,
    )?;
    ledger.reserve(
        "inv-skip",
        "root",
        &sample_quote("q-skip", 30, 10, 5),
        NOW_MS,
    )?;
    assert!(ledger.balance("root").is_some_and(|bal| bal.is_exhausted()));

    // Over-reserve debit is refused without mutating state.
    let over = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 41,
        host_units: 0,
        effect_receipts: Vec::new(),
    };
    assert_eq!(
        ledger.settle("inv-trap", &over),
        Err(BudgetRefusal::OverReserve)
    );

    // Trap bills quoted trap_guest_charge (15), ignoring measured guest_units (39).
    let trapped = Measurement {
        outcome: ExecutionOutcome::Trapped,
        guest_units: 39,
        host_units: 5,
        effect_receipts: Vec::new(),
    };
    let trap_rcpt = ledger.settle("inv-trap", &trapped)?;
    assert_eq!(trap_rcpt.debited_guest, 15);
    assert_eq!(trap_rcpt.debited_host, 5);
    assert_eq!(trap_rcpt.released, 40);

    // NotStarted releases entire reservation and bills zero.
    let skipped = Measurement {
        outcome: ExecutionOutcome::NotStarted,
        guest_units: 10,
        host_units: 10,
        effect_receipts: Vec::new(),
    };
    let skip_rcpt = ledger.settle("inv-skip", &skipped)?;
    assert_eq!(skip_rcpt.debited_total(), 0);
    assert_eq!(skip_rcpt.released, 40);
    assert_eq!(ledger.balance("root").map(|bal| bal.total()), Some(100));
    Ok(())
}

#[test]
fn hierarchical_split_narrowing_revocation_and_invalid_quotes() -> Result<(), BudgetRefusal> {
    let mut ledger = FuelLedger::new();
    ledger.issue(root_grant("root"), 150)?;
    assert_eq!(
        ledger.issue(root_grant("root"), 10),
        Err(BudgetRefusal::DuplicateGrant("root".to_owned()))
    );

    // Malformed quote: trap charge > max_guest_units.
    let bad_trap = sample_quote("q-bad", 10, 5, 11);
    assert_eq!(
        ledger.reserve("inv-bad", "root", &bad_trap, NOW_MS),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Split child narrowing executor, expiry, and effect classes.
    ledger.split(child_grant("child", "root"), 60, NOW_MS)?;
    assert_eq!(ledger.balance("root").map(|b| b.available), Some(90));
    assert_eq!(ledger.balance("child").map(|b| b.available), Some(60));

    // Grandchild cannot widen executor back to None.
    let mut widen_exec = child_grant("grand", "child");
    widen_exec.executor = None;
    assert_eq!(
        ledger.split(widen_exec, 10, NOW_MS),
        Err(BudgetRefusal::Widening)
    );

    // Revoking root blocks child reservations and splits.
    ledger.revoke("root")?;
    assert_eq!(
        ledger.reserve("inv-child", "child", &sample_quote("q-c", 10, 0, 5), NOW_MS),
        Err(BudgetRefusal::Revoked("root".to_owned()))
    );
    Ok(())
}
