//! Integration contract tests for `id_caps::fuel_budget` (#22100).
//!
//! Covers multi-level grant narrowing, grandparent revocation propagation,
//! malformed quote refusal, and `Succeeded` / `Trapped` / `NotStarted`
//! settlement accounting without using panicking assertions.

use std::collections::BTreeSet;
use std::fmt::Debug;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};

fn effects(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn ensure(cond: bool, msg: &str) -> Result<(), String> {
    if cond { Ok(()) } else { Err(msg.to_owned()) }
}

fn ensure_eq<T: PartialEq + Debug>(left: &T, right: &T, label: &str) -> Result<(), String> {
    if left == right {
        Ok(())
    } else {
        Err(format!("{label}: expected {right:?}, got {left:?}"))
    }
}

fn sample_quote(
    quote_id: &str,
    executor: &str,
    payer: &str,
    effect_classes: &[&str],
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "sha256:app-lane-a".to_owned(),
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
fn three_level_split_conservation_and_grandparent_revocation() -> Result<(), String> {
    let mut ledger = FuelLedger::new();
    let now_ms = 1_000;

    ledger
        .issue(
            BudgetGrant {
                grant_id: "root".to_owned(),
                parent: None,
                payer: "acct:alice".to_owned(),
                executor: None,
                effect_classes: effects(&["kv.read", "kv.write", "http.out"]),
                expires_at_ms: 10_000,
                revoked: false,
            },
            1_000,
        )
        .map_err(|err| format!("issue root failed: {err}"))?;

    ledger
        .split(
            BudgetGrant {
                grant_id: "team".to_owned(),
                parent: Some("root".to_owned()),
                payer: "acct:alice".to_owned(),
                executor: Some("exec:west".to_owned()),
                effect_classes: effects(&["kv.read", "kv.write"]),
                expires_at_ms: 8_000,
                revoked: false,
            },
            400,
            now_ms,
        )
        .map_err(|err| format!("split team failed: {err}"))?;

    ledger
        .split(
            BudgetGrant {
                grant_id: "worker".to_owned(),
                parent: Some("team".to_owned()),
                payer: "acct:alice".to_owned(),
                executor: Some("exec:west".to_owned()),
                effect_classes: effects(&["kv.read"]),
                expires_at_ms: 5_000,
                revoked: false,
            },
            150,
            now_ms,
        )
        .map_err(|err| format!("split worker failed: {err}"))?;

    // Conserved across all three tiers: 600 + 250 + 150 == 1_000.
    ensure_eq(
        &ledger.balance("root"),
        &Some(GrantBalance {
            available: 600,
            reserved: 0,
            consumed: 0,
        }),
        "root balance after splits",
    )?;
    ensure_eq(
        &ledger.balance("team"),
        &Some(GrantBalance {
            available: 250,
            reserved: 0,
            consumed: 0,
        }),
        "team balance after splits",
    )?;
    ensure_eq(
        &ledger.balance("worker"),
        &Some(GrantBalance {
            available: 150,
            reserved: 0,
            consumed: 0,
        }),
        "worker balance after splits",
    )?;

    // Open one reservation on the grandchild before revoking the grandparent.
    let quote = sample_quote(
        "q-1",
        "exec:west",
        "acct:alice",
        &["kv.read"],
        60,
        40,
        25,
        4_000,
    );
    ledger
        .reserve("inv-1", "worker", &quote, now_ms)
        .map_err(|err| format!("reserve inv-1 failed: {err}"))?;

    ledger
        .revoke("root")
        .map_err(|err| format!("revoke root failed: {err}"))?;

    // New reservation on grandchild must be refused due to ancestor revocation.
    let next_quote = sample_quote(
        "q-2",
        "exec:west",
        "acct:alice",
        &["kv.read"],
        10,
        10,
        5,
        4_000,
    );
    let refused = ledger.reserve("inv-2", "worker", &next_quote, now_ms);
    ensure_eq(
        &refused,
        &Err(BudgetRefusal::Revoked("root".to_owned())),
        "grandchild reserve after grandparent revoke",
    )?;

    // Existing open reservation still settles cleanly and idempotently.
    let measurement = Measurement {
        outcome: ExecutionOutcome::Succeeded,
        guest_units: 45,
        host_units: 15,
        effect_receipts: vec!["rcpt:1".to_owned()],
    };
    let receipt_a = ledger
        .settle("inv-1", &measurement)
        .map_err(|err| format!("first settle failed: {err}"))?;
    let receipt_b = ledger
        .settle("inv-1", &measurement)
        .map_err(|err| format!("idempotent settle failed: {err}"))?;
    ensure_eq(&receipt_a, &receipt_b, "idempotent settlement receipt")?;
    ensure_eq(&receipt_a.debited_guest, &45, "debited guest")?;
    ensure_eq(&receipt_a.debited_host, &15, "debited host")?;
    ensure_eq(&receipt_a.released, &40, "released units")?;

    ensure_eq(
        &ledger.balance("worker"),
        &Some(GrantBalance {
            available: 90,
            reserved: 0,
            consumed: 60,
        }),
        "worker balance after settle",
    )?;

    Ok(())
}

#[test]
fn malformed_quotes_and_trapped_vs_not_started_settlement() -> Result<(), String> {
    let mut ledger = FuelLedger::new();
    let now_ms = 2_000;

    ledger
        .issue(
            BudgetGrant {
                grant_id: "g-main".to_owned(),
                parent: None,
                payer: "acct:bob".to_owned(),
                executor: Some("exec:east".to_owned()),
                effect_classes: effects(&["kv.read"]),
                expires_at_ms: 9_000,
                revoked: false,
            },
            500,
        )
        .map_err(|err| format!("issue g-main failed: {err}"))?;

    // Trap charge exceeding max_guest_units is malformed and leaves balance untouched.
    let bad_trap = sample_quote(
        "q-bad-trap",
        "exec:east",
        "acct:bob",
        &["kv.read"],
        50,
        20,
        51,
        8_000,
    );
    ensure_eq(
        &ledger.reserve("inv-bad-trap", "g-main", &bad_trap, now_ms),
        &Err(BudgetRefusal::InvalidQuote),
        "trap_guest_charge > max_guest_units",
    )?;

    // Overflowing guest + host units is malformed.
    let overflow_quote = sample_quote(
        "q-overflow",
        "exec:east",
        "acct:bob",
        &["kv.read"],
        u64::MAX,
        1,
        10,
        8_000,
    );
    ensure_eq(
        &ledger.reserve("inv-overflow", "g-main", &overflow_quote, now_ms),
        &Err(BudgetRefusal::InvalidQuote),
        "u64::MAX + 1 overflow quote",
    )?;

    // Trapped outcome bills trap_guest_charge (ignoring measured guest_units) plus host_units.
    let trap_quote = sample_quote(
        "q-trap",
        "exec:east",
        "acct:bob",
        &["kv.read"],
        100,
        50,
        30,
        8_000,
    );
    ledger
        .reserve("inv-trap", "g-main", &trap_quote, now_ms)
        .map_err(|err| format!("reserve inv-trap failed: {err}"))?;
    let trap_receipt = ledger
        .settle(
            "inv-trap",
            &Measurement {
                outcome: ExecutionOutcome::Trapped,
                guest_units: 999,
                host_units: 20,
                effect_receipts: vec!["rcpt:trap".to_owned()],
            },
        )
        .map_err(|err| format!("settle inv-trap failed: {err}"))?;
    ensure_eq(
        &trap_receipt.debited_guest,
        &30,
        "trapped guest debit uses trap charge",
    )?;
    ensure_eq(&trap_receipt.debited_host, &20, "trapped host debit")?;
    ensure_eq(&trap_receipt.released, &100, "trapped released remainder")?;

    // NotStarted releases 100% of the reservation and bills zero.
    let idle_quote = sample_quote(
        "q-idle",
        "exec:east",
        "acct:bob",
        &["kv.read"],
        80,
        20,
        10,
        8_000,
    );
    ledger
        .reserve("inv-idle", "g-main", &idle_quote, now_ms)
        .map_err(|err| format!("reserve inv-idle failed: {err}"))?;
    let idle_receipt = ledger
        .settle(
            "inv-idle",
            &Measurement {
                outcome: ExecutionOutcome::NotStarted,
                guest_units: 80,
                host_units: 20,
                effect_receipts: Vec::new(),
            },
        )
        .map_err(|err| format!("settle inv-idle failed: {err}"))?;
    ensure_eq(&idle_receipt.debited_guest, &0, "not_started guest debit")?;
    ensure_eq(&idle_receipt.debited_host, &0, "not_started host debit")?;
    ensure_eq(&idle_receipt.released, &100, "not_started full release")?;

    let final_bal = ledger
        .balance("g-main")
        .ok_or_else(|| "missing g-main balance".to_owned())?;
    ensure(
        final_bal.available == 450 && final_bal.reserved == 0 && final_bal.consumed == 50,
        "unexpected final g-main balance",
    )?;

    Ok(())
}
