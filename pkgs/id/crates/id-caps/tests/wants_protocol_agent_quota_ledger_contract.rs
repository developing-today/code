//! Contract tests pinning `id_caps::agent_quota_ledger` (#8301, v2 step 3 of
//! #6301; #14526, #14580, #14602) against `WANTS_PROTOCOL.md`.
//!
//! `pkgs/id/crates/id-caps/src/agent_quota_ledger.rs` is publicly exported by
//! `id-caps` while `WANTS_PROTOCOL.md` currently has zero mentions of
//! `agent_quota_ledger`, `AgentQuotaLedger`, or `QuotaLedgerStore`. These
//! contract tests pin the live public API surface, deterministic clock-free
//! replenishment, multi-axis exhaustion, exclusive checkout, snapshot/restore,
//! orphan release, and generation-fenced close semantics.

use std::error::Error;

use id_caps::agent_quota_ledger::{
    AgentQuotaLedger, LedgerCheckedOut, LedgerExhaustion, QuotaLedgerStore, spend_by_role,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

type TestResult = Result<(), Box<dyn Error>>;

const AGENT_A: [u8; 32] = [0x11; 32];
const AGENT_B: [u8; 32] = [0x22; 32];
const AGENT_C: [u8; 32] = [0x33; 32];

fn quota(frames: u64, tool_calls: u64, program_invocations: u64) -> Quota {
    Quota {
        frames,
        tool_calls,
        program_invocations,
    }
}

fn class_with(budget: Quota, replenishment: Option<(u64, Quota)>) -> QuotaClass {
    QuotaClass {
        budget,
        replenishment: replenishment
            .map(|(every_secs, amount)| Replenishment { every_secs, amount }),
    }
}

fn charge_ok(ledger: &mut AgentQuotaLedger, now: u64, charge: Quota) -> Result<(), String> {
    ledger
        .charge(now, charge)
        .map_err(|err| format!("expected charge admission at {now}, got {err:?}"))
}

fn charge_err(
    ledger: &mut AgentQuotaLedger,
    now: u64,
    charge: Quota,
) -> Result<LedgerExhaustion, String> {
    match ledger.charge(now, charge) {
        Ok(()) => Err(format!("expected charge refusal at {now}, got Ok(())")),
        Err(err) => Ok(err),
    }
}

fn store_open_ok(
    store: &mut QuotaLedgerStore,
    agent_key: [u8; 32],
    world: &str,
    role: &str,
    class: QuotaClass,
    now: u64,
) -> Result<AgentQuotaLedger, String> {
    store
        .open(agent_key, world, role, class, now)
        .map_err(|err| format!("expected store.open success, got {err:?}"))
}

fn store_open_err(
    store: &mut QuotaLedgerStore,
    agent_key: [u8; 32],
    world: &str,
    role: &str,
    class: QuotaClass,
    now: u64,
) -> Result<LedgerCheckedOut, String> {
    match store.open(agent_key, world, role, class, now) {
        Ok(_) => Err(String::from("expected LedgerCheckedOut error, got Ok")),
        Err(err) => Ok(err),
    }
}

#[test]
fn open_initializes_zero_spend_and_accessors() -> TestResult {
    let budget = quota(10, 5, 2);
    let mut ledger = AgentQuotaLedger::open(
        AGENT_A,
        "world-alpha",
        "archivist",
        class_with(budget, None),
        100,
    );

    assert_eq!(ledger.agent_key(), &AGENT_A);
    assert_eq!(ledger.world(), "world-alpha");
    assert_eq!(ledger.role(), "archivist");
    assert_eq!(ledger.budget(), budget);
    assert_eq!(ledger.spend_at(100), Quota::zero());
    assert_eq!(ledger.spend(100), Quota::zero());
    assert!(ledger.can_admit(100, budget));
    assert!(!ledger.can_admit(100, quota(11, 0, 0)));
    Ok(())
}

#[test]
fn reopen_preserves_spend_across_serde_and_adopts_new_role_budget() -> TestResult {
    let mut ledger = AgentQuotaLedger::open(
        AGENT_A,
        "world-alpha",
        "archivist",
        class_with(quota(4, 5, 3), None),
        10,
    );
    charge_ok(&mut ledger, 11, quota(1, 2, 1))?;

    let wire = serde_json::to_string(&ledger)?;
    let mut restored: AgentQuotaLedger = serde_json::from_str(&wire)?;
    restored.reopen("curator", class_with(quota(4, 2, 3), None), 12);

    assert_eq!(restored.role(), "curator");
    assert_eq!(restored.budget(), quota(4, 2, 3));
    assert_eq!(restored.spend_at(12), quota(1, 2, 1));

    let err = charge_err(&mut restored, 13, quota(0, 1, 0))?;
    assert_eq!(err.axis, "tool_calls");
    assert_eq!(err.replenishes_at, None);
    Ok(())
}

#[test]
fn charge_refuses_all_three_axes_in_priority_order_without_mutation() -> TestResult {
    let mut ledger = AgentQuotaLedger::open(
        AGENT_A,
        "world-alpha",
        "runner",
        class_with(quota(2, 2, 2), Some((60, quota(1, 1, 1)))),
        100,
    );
    charge_ok(&mut ledger, 100, quota(1, 1, 1))?;
    let before = ledger.spend_at(110);

    // Exceeding all three axes reports `frames` first.
    let frames_err = charge_err(&mut ledger, 110, quota(2, 2, 2))?;
    assert_eq!(
        frames_err,
        LedgerExhaustion {
            axis: String::from("frames"),
            replenishes_at: Some(160),
        }
    );
    assert_eq!(ledger.spend_at(110), before);

    // Exceeding `tool_calls` and `program_invocations` reports `tool_calls`.
    let tools_err = charge_err(&mut ledger, 110, quota(0, 2, 2))?;
    assert_eq!(
        tools_err,
        LedgerExhaustion {
            axis: String::from("tool_calls"),
            replenishes_at: Some(160),
        }
    );
    assert_eq!(ledger.spend_at(110), before);

    // Exceeding only `program_invocations` reports `program_invocations`.
    let prog_err = charge_err(&mut ledger, 110, quota(0, 0, 2))?;
    assert_eq!(
        prog_err,
        LedgerExhaustion {
            axis: String::from("program_invocations"),
            replenishes_at: Some(160),
        }
    );
    assert_eq!(ledger.spend_at(110), before);
    Ok(())
}

#[test]
fn replenishment_whole_periods_saturation_and_backwards_clock() -> TestResult {
    let mut ledger = AgentQuotaLedger::open(
        AGENT_A,
        "world-alpha",
        "runner",
        class_with(quota(3, 3, 3), Some((60, quota(1, 2, 1)))),
        200,
    );
    charge_ok(&mut ledger, 200, quota(3, 3, 3))?;

    // Backwards clock regains nothing and keeps the next tick at 260.
    let back_err = charge_err(&mut ledger, 100, quota(1, 0, 0))?;
    assert_eq!(back_err.axis, "frames");
    assert_eq!(back_err.replenishes_at, Some(260));

    // One second before the tick still regains nothing.
    let pre_err = charge_err(&mut ledger, 259, quota(1, 0, 0))?;
    assert_eq!(pre_err.replenishes_at, Some(260));

    // Exactly one period regains (1, 2, 1) -> remaining spend is (2, 1, 2).
    assert_eq!(ledger.spend(260), quota(2, 1, 2));
    charge_ok(&mut ledger, 260, quota(1, 2, 1))?;
    assert_eq!(ledger.spend_at(260), quota(3, 3, 3));

    // Next tick after 260 is 320.
    let next_err = charge_err(&mut ledger, 319, quota(0, 1, 0))?;
    assert_eq!(next_err.axis, "tool_calls");
    assert_eq!(next_err.replenishes_at, Some(320));

    // Multi-period jump saturates spend to zero without underflow.
    assert_eq!(ledger.spend(260 + 60 * 10), Quota::zero());
    Ok(())
}

#[test]
fn can_admit_and_spend_at_are_strictly_read_only() -> TestResult {
    let mut ledger = AgentQuotaLedger::open(
        AGENT_A,
        "world-alpha",
        "archivist",
        class_with(quota(0, 1, 0), Some((60, quota(0, 1, 0)))),
        100,
    );
    charge_ok(&mut ledger, 100, quota(0, 1, 0))?;

    assert!(!ledger.can_admit(159, quota(0, 1, 0)));
    assert!(ledger.can_admit(160, quota(0, 1, 0)));
    assert_eq!(ledger.spend_at(160), Quota::zero());
    assert_eq!(ledger.spend_at(159), quota(0, 1, 0));

    // Neither `can_admit(160)` nor `spend_at(160)` advanced `last_replenished_at`.
    let err = charge_err(&mut ledger, 159, quota(0, 1, 0))?;
    assert_eq!(err.replenishes_at, Some(160));
    charge_ok(&mut ledger, 160, quota(0, 1, 0))?;
    Ok(())
}

#[test]
fn free_function_spend_by_role_sums_across_agents_after_replenishment() -> TestResult {
    let mut a = AgentQuotaLedger::open(
        AGENT_A,
        "w1",
        "archivist",
        class_with(quota(5, 5, 5), Some((60, quota(0, 1, 0)))),
        0,
    );
    let mut b = AgentQuotaLedger::open(
        AGENT_B,
        "w2",
        "archivist",
        class_with(quota(5, 5, 5), None),
        0,
    );
    let mut c = AgentQuotaLedger::open(
        AGENT_C,
        "w1",
        "courier",
        class_with(quota(5, 5, 5), None),
        0,
    );

    charge_ok(&mut a, 0, quota(1, 3, 0))?;
    charge_ok(&mut b, 0, quota(2, 1, 1))?;
    charge_ok(&mut c, 0, quota(0, 2, 1))?;

    let mut ledgers = [a, b, c];
    // At t = 60, `a` regains 1 tool_call (leaving 2), `b` keeps (2, 1, 1), `c` keeps (0, 2, 1).
    let totals = spend_by_role(&mut ledgers, 60);
    assert_eq!(totals.get("archivist"), Some(&quota(3, 3, 1)));
    assert_eq!(totals.get("courier"), Some(&quota(0, 2, 1)));
    assert_eq!(totals.len(), 2);
    Ok(())
}

#[test]
fn store_exclusive_checkout_per_pair_and_banked_spend_on_close() -> TestResult {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 2, 0), None);

    let mut h1 = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 0)?;
    assert!(store.is_checked_out(&AGENT_A, "w1"));

    // Duplicate open on the same (agent, world) pair is refused (#14526).
    let refusal = store_open_err(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 0)?;
    assert_eq!(
        refusal,
        LedgerCheckedOut {
            agent_key: AGENT_A,
            world: String::from("w1"),
        }
    );

    // Different world for same agent, and different agent in same world, open independently.
    let h_other_world = store_open_ok(&mut store, AGENT_A, "w2", "archivist", cls.clone(), 0)?;
    let h_other_agent = store_open_ok(&mut store, AGENT_B, "w1", "archivist", cls.clone(), 0)?;
    assert!(store.is_checked_out(&AGENT_A, "w2"));
    assert!(store.is_checked_out(&AGENT_B, "w1"));

    charge_ok(&mut h1, 1, quota(0, 2, 0))?;
    assert!(store.close(h1));
    assert!(!store.is_checked_out(&AGENT_A, "w1"));
    assert!(store.close(h_other_world));
    assert!(store.close(h_other_agent));

    let mut reopened = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls, 2)?;
    assert_eq!(reopened.spend_at(2), quota(0, 2, 0));
    let err = charge_err(&mut reopened, 2, quota(0, 1, 0))?;
    assert_eq!(err.axis, "tool_calls");
    Ok(())
}

#[test]
fn store_snapshot_restore_drops_runtime_checkouts_and_prefers_later_duplicates() -> TestResult {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 3, 0), None);

    let mut first = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 0)?;
    charge_ok(&mut first, 0, quota(0, 1, 0))?;
    assert!(store.close(first));

    // Leave a checkout live when taking the snapshot.
    let _live = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 1)?;
    assert!(store.is_checked_out(&AGENT_A, "w1"));

    let snapshot_json = serde_json::to_string(&store.ledgers())?;
    assert!(!snapshot_json.contains("checkout_gen"));

    let mut entries: Vec<AgentQuotaLedger> = serde_json::from_str(&snapshot_json)?;
    // Append a later duplicate entry for the same (agent, world) with higher spend.
    let mut newer = AgentQuotaLedger::open(AGENT_A, "w1", "senior-archivist", cls.clone(), 0);
    charge_ok(&mut newer, 1, quota(0, 2, 0))?;
    entries.push(newer);

    let mut restored = QuotaLedgerStore::restore(entries);
    assert!(!restored.is_checked_out(&AGENT_A, "w1"));
    let reopened = store_open_ok(&mut restored, AGENT_A, "w1", "senior-archivist", cls, 2)?;
    assert_eq!(reopened.role(), "senior-archivist");
    assert_eq!(reopened.spend_at(2), quota(0, 2, 0));
    Ok(())
}

#[test]
fn store_release_recovers_dropped_handle_preserving_prior_banked_spend() -> TestResult {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 3, 0), None);

    assert_eq!(store.release(&AGENT_A, "w1"), None);

    let mut s1 = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 0)?;
    charge_ok(&mut s1, 0, quota(0, 1, 0))?;
    assert!(store.close(s1));
    assert_eq!(store.release(&AGENT_A, "w1"), None);

    {
        let mut dropped = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 1)?;
        charge_ok(&mut dropped, 1, quota(0, 1, 0))?;
        // Dropped without close (#14580).
    }

    assert!(store.is_checked_out(&AGENT_A, "w1"));
    let released = store
        .release(&AGENT_A, "w1")
        .ok_or("expected Some(ledger) from release on checked-out pair")?;
    assert!(!store.is_checked_out(&AGENT_A, "w1"));
    // Prior session's banked spend survives; the dropped handle's unbanked charge does not.
    assert_eq!(released.spend_at(2), quota(0, 1, 0));

    let rejoined = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls, 2)?;
    assert_eq!(rejoined.spend_at(2), quota(0, 1, 0));
    Ok(())
}

#[test]
fn store_stale_generation_close_is_ignored_while_and_after_new_holder_runs() -> TestResult {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 4, 0), None);

    let stale_a = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 0)?;
    let _released_a = store
        .release(&AGENT_A, "w1")
        .ok_or("expected release after open")?;

    let mut holder = store_open_ok(&mut store, AGENT_A, "w1", "archivist", cls.clone(), 1)?;
    charge_ok(&mut holder, 1, quota(0, 2, 0))?;

    // Stale close while new holder is live returns false and keeps checkout (#14602).
    assert!(!store.close(stale_a.clone()));
    assert!(store.is_checked_out(&AGENT_A, "w1"));
    assert!(store_open_err(&mut store, AGENT_A, "w1", "archivist", cls, 1).is_ok());

    // Current holder closes cleanly and banks spend = 2.
    assert!(store.close(holder));
    assert!(!store.is_checked_out(&AGENT_A, "w1"));
    assert_eq!(
        store.spend_for_agent(&AGENT_A, "w1", 1),
        Some(quota(0, 2, 0))
    );

    // Stale close even AFTER the new holder has closed must still return false and not overwrite.
    assert!(!store.close(stale_a));
    assert_eq!(
        store.spend_for_agent(&AGENT_A, "w1", 1),
        Some(quota(0, 2, 0))
    );
    Ok(())
}

#[test]
fn store_owner_views_read_per_agent_and_per_role_without_advancing_clock() -> TestResult {
    let mut store = QuotaLedgerStore::new();
    let repl_cls = class_with(quota(0, 2, 0), Some((60, quota(0, 1, 0))));
    let flat_cls = class_with(quota(0, 5, 0), None);

    let mut a = store_open_ok(&mut store, AGENT_A, "w1", "archivist", repl_cls.clone(), 0)?;
    charge_ok(&mut a, 0, quota(0, 2, 0))?;
    assert!(store.close(a));

    let mut b = store_open_ok(&mut store, AGENT_B, "w1", "courier", flat_cls, 0)?;
    charge_ok(&mut b, 0, quota(0, 3, 0))?;
    assert!(store.close(b));

    assert_eq!(
        store.spend_for_agent(&AGENT_A, "w1", 60),
        Some(quota(0, 1, 0))
    );
    assert_eq!(store.spend_for_agent(&AGENT_A, "missing", 60), None);
    assert_eq!(store.spend_for_agent(&AGENT_C, "w1", 60), None);

    let by_role = store.spend_by_role(60);
    assert_eq!(by_role.get("archivist"), Some(&quota(0, 1, 0)));
    assert_eq!(by_role.get("courier"), Some(&quota(0, 3, 0)));

    // Confirm owner reads did not mutate stored ledger clock.
    let stored = store
        .get(&AGENT_A, "w1")
        .ok_or("expected stored ledger for AGENT_A in w1")?;
    assert_eq!(stored.spend_at(59), quota(0, 2, 0));
    assert_eq!(stored.spend_at(119), quota(0, 1, 0));

    let mut rejoined = store_open_ok(&mut store, AGENT_A, "w1", "archivist", repl_cls, 119)?;
    charge_ok(&mut rejoined, 119, quota(0, 1, 0))?;
    assert_eq!(rejoined.spend_at(119), quota(0, 2, 0));
    Ok(())
}
