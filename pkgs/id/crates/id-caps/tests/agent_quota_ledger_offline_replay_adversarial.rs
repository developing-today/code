//! Defensive offline-replay adversarial tests for `id_caps::agent_quota_ledger`.
//!
//! Exercises post-close stale-generation fencing, freestanding handle rejection,
//! multi-axis charge atomicity and `u64::MAX` saturating replenishment arithmetic,
//! `QuotaLedgerStore::restore` convergence and replay fencing, cross-world/cross-agent
//! checkout isolation, and `#[serde(deny_unknown_fields)]` / `#[serde(skip)]`
//! snapshot integrity.

use id_caps::agent_quota_ledger::{AgentQuotaLedger, LedgerExhaustion, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

const AGENT_A: [u8; 32] = [0x11; 32];
const AGENT_B: [u8; 32] = [0x22; 32];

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

#[test]
fn offline_replay_stale_close_after_new_holder_closes_and_freestanding_close_are_rejected()
-> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 3, 0), None);

    // Generation 1 opens, then is released while still held.
    let stale = store
        .open(AGENT_A, "world-1", "archivist", cls.clone(), 0)
        .map_err(|err| format!("open gen 1 failed: {err:?}"))?;
    assert!(store.release(&AGENT_A, "world-1").is_some());

    // Generation 2 opens, banks 2 tool_calls, and closes cleanly (checked_out is now empty).
    let mut holder = store
        .open(AGENT_A, "world-1", "archivist", cls.clone(), 10)
        .map_err(|err| format!("open gen 2 failed: {err:?}"))?;
    holder
        .charge(10, quota(0, 2, 0))
        .map_err(|err| format!("charge gen 2 failed: {err:?}"))?;
    assert!(store.close(holder));
    assert!(!store.is_checked_out(&AGENT_A, "world-1"));

    // Late close from stale gen 1 when pair is NOT checked out must still return false
    // and preserve gen 2's banked spend of 2.
    assert!(!store.close(stale));
    let banked = store
        .spend_for_agent(&AGENT_A, "world-1", 10)
        .ok_or_else(|| "missing banked ledger".to_owned())?;
    assert_eq!(banked.tool_calls, 2);

    // Closing a freshly constructed freestanding handle (checkout_gen == 0) must also fail
    // closed and never reset banked spend once generation >= 1 exists.
    let forged = AgentQuotaLedger::open(AGENT_A, "world-1", "archivist", cls, 10);
    assert!(!store.close(forged));
    let still_banked = store
        .spend_for_agent(&AGENT_A, "world-1", 10)
        .ok_or_else(|| "missing banked ledger after forged close".to_owned())?;
    assert_eq!(still_banked.tool_calls, 2);

    Ok(())
}

#[test]
fn offline_replay_multi_axis_charge_atomicity_and_u64_max_replenishment_saturation()
-> Result<(), String> {
    // Near u64::MAX: failed multi-axis charge must charge zero on all axes and saturate replenishes_at.
    let mut near_max = AgentQuotaLedger::open(
        AGENT_A,
        "world-max",
        "operator",
        class_with(quota(2, 2, 2), Some((60, quota(1, 1, 1)))),
        u64::MAX - 30,
    );
    let refusal = near_max.charge(u64::MAX - 20, quota(1, 3, 1));
    assert_eq!(
        refusal,
        Err(LedgerExhaustion {
            axis: "tool_calls".to_owned(),
            replenishes_at: Some(u64::MAX),
        })
    );
    assert_eq!(near_max.spend_at(u64::MAX - 20), Quota::zero());

    // Massive elapsed jump to u64::MAX must saturate amount * ticks cleanly to zero spend without overflow.
    let mut long_lived = AgentQuotaLedger::open(
        AGENT_A,
        "world-jump",
        "operator",
        class_with(quota(10, 10, 10), Some((1, quota(2, 2, 2)))),
        0,
    );
    long_lived
        .charge(0, quota(5, 5, 5))
        .map_err(|err| format!("initial charge failed: {err:?}"))?;
    assert_eq!(long_lived.spend(u64::MAX), Quota::zero());
    assert!(long_lived.can_admit(u64::MAX, quota(10, 10, 10)));

    Ok(())
}

#[test]
fn offline_replay_restore_converges_and_fences_deserialized_stale_snapshots() -> Result<(), String>
{
    let cls = class_with(quota(0, 3, 0), None);
    let mut snap1 = AgentQuotaLedger::open(AGENT_A, "world-r", "archivist", cls.clone(), 0);
    snap1
        .charge(0, quota(0, 1, 0))
        .map_err(|err| format!("snap1 charge failed: {err:?}"))?;

    let mut snap2 = AgentQuotaLedger::open(AGENT_A, "world-r", "archivist", cls.clone(), 0);
    snap2
        .charge(0, quota(0, 2, 0))
        .map_err(|err| format!("snap2 charge failed: {err:?}"))?;

    let encoded = serde_json::to_string(&vec![snap1.clone(), snap2])
        .map_err(|err| format!("serialize snapshots failed: {err}"))?;
    let decoded: Vec<AgentQuotaLedger> = serde_json::from_str(&encoded)
        .map_err(|err| format!("deserialize snapshots failed: {err}"))?;

    // Later entry wins on duplicate (agent, world), and restored store starts unchecked-out.
    let mut restored = QuotaLedgerStore::restore(decoded);
    assert!(!restored.is_checked_out(&AGENT_A, "world-r"));
    let banked = restored
        .spend_for_agent(&AGENT_A, "world-r", 1)
        .ok_or_else(|| "missing restored ledger".to_owned())?;
    assert_eq!(banked.tool_calls, 2);

    // Once opened (issuing gen 1), replaying deserialized snap1 (checkout_gen == 0) via close()
    // must be ignored and cannot roll back banked spend or clear the live checkout.
    let live = restored
        .open(AGENT_A, "world-r", "archivist", cls, 2)
        .map_err(|err| format!("open after restore failed: {err:?}"))?;
    assert!(!restored.close(snap1));
    assert!(restored.is_checked_out(&AGENT_A, "world-r"));
    assert!(restored.close(live));
    let final_spend = restored
        .spend_for_agent(&AGENT_A, "world-r", 2)
        .ok_or_else(|| "missing final ledger".to_owned())?;
    assert_eq!(final_spend.tool_calls, 2);

    Ok(())
}

#[test]
fn offline_replay_cross_world_and_cross_agent_isolation_under_release_and_owner_views()
-> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 4, 0), Some((60, quota(0, 1, 0))));

    let mut a_w1 = store
        .open(AGENT_A, "w1", "archivist", cls.clone(), 0)
        .map_err(|err| format!("open a_w1 failed: {err:?}"))?;
    a_w1.charge(0, quota(0, 2, 0))
        .map_err(|err| format!("charge a_w1 failed: {err:?}"))?;
    assert!(store.close(a_w1));

    let _a_w2 = store
        .open(AGENT_A, "w2", "archivist", cls.clone(), 0)
        .map_err(|err| format!("open a_w2 failed: {err:?}"))?;
    let mut b_w1 = store
        .open(AGENT_B, "w1", "courier", cls, 0)
        .map_err(|err| format!("open b_w1 failed: {err:?}"))?;
    b_w1.charge(0, quota(0, 3, 0))
        .map_err(|err| format!("charge b_w1 failed: {err:?}"))?;

    // Releasing (AGENT_A, w2) must not disturb (AGENT_B, w1)'s checkout or (AGENT_A, w1)'s banked spend.
    assert!(store.release(&AGENT_A, "w2").is_some());
    assert!(!store.is_checked_out(&AGENT_A, "w2"));
    assert!(store.is_checked_out(&AGENT_B, "w1"));
    assert!(store.close(b_w1));

    let by_role_t0 = store.spend_by_role(0);
    assert_eq!(by_role_t0.get("archivist").map(|q| q.tool_calls), Some(2));
    assert_eq!(by_role_t0.get("courier").map(|q| q.tool_calls), Some(3));

    // Owner view at t=60 sees 1 replenished call per ledger without advancing stored replenishment clock.
    let by_role_t60 = store.spend_by_role(60);
    assert_eq!(by_role_t60.get("archivist").map(|q| q.tool_calls), Some(1));
    assert_eq!(by_role_t60.get("courier").map(|q| q.tool_calls), Some(2));
    assert_eq!(
        store
            .spend_for_agent(&AGENT_A, "w1", 0)
            .map(|q| q.tool_calls),
        Some(2)
    );

    Ok(())
}

#[test]
fn offline_replay_serialized_ledger_omits_checkout_gen_and_rejects_injected_gen()
-> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let cls = class_with(quota(0, 2, 0), None);
    let handle = store
        .open(AGENT_A, "w-serde", "archivist", cls, 42)
        .map_err(|err| format!("open failed: {err:?}"))?;

    let mut json_val =
        serde_json::to_value(&handle).map_err(|err| format!("to_value failed: {err}"))?;
    let obj = json_val
        .as_object_mut()
        .ok_or_else(|| "serialized ledger is not a JSON object".to_owned())?;
    assert!(!obj.contains_key("checkout_gen"));

    // Injecting runtime-only `checkout_gen` into a serialized snapshot must fail closed.
    obj.insert("checkout_gen".to_owned(), serde_json::json!(1));
    let err = serde_json::from_value::<AgentQuotaLedger>(json_val);
    assert!(err.is_err());

    Ok(())
}
