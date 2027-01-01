//! Integration tests for spill pool eligibility and deterministic successor selection (Refs #5787).

use id_worlds::world::spill_pool::{
    FailoverCause, PoolMember, READER_OBSERVATION_CYCLES, SpillPool,
};

fn warm_member(
    pool: &mut SpillPool,
    identity: &str,
    healthy: bool,
    replay_position: u64,
    journal_tip: u64,
    max_catch_up_lag: u64,
    holder_count: u32,
) {
    for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
        let observed = pool.observe(
            identity,
            cycle,
            true,
            true,
            healthy,
            replay_position,
            journal_tip,
            max_catch_up_lag,
            holder_count,
        );
        assert!(observed);
    }
}

#[test]
fn pool_member_observation_window_ramps_is_idempotent_and_resets_on_faults() {
    let mut member = PoolMember::configured("node-a");
    assert_eq!(member.identity, "node-a");
    assert_eq!(
        member.remaining_observation_cycles(),
        READER_OBSERVATION_CYCLES
    );
    assert!(!member.is_caught_up());
    assert_eq!(member.lag(), Some(0));
    assert!(!member.eligible(100, 5));

    for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
        member.observe(cycle, true, true, true, 98, 100, 5, 1);
    }
    assert_eq!(member.remaining_observation_cycles(), 0);
    assert_eq!(member.lag(), Some(2));
    assert!(!member.is_caught_up());
    assert!(member.eligible(100, 5));

    // Re-observing the same cycle does not inflate or reset the counter.
    let tip_cycles = member.tip_observation_cycles;
    member.observe(
        u64::from(READER_OBSERVATION_CYCLES),
        true,
        true,
        true,
        100,
        100,
        5,
        1,
    );
    assert_eq!(member.tip_observation_cycles, tip_cycles);
    assert!(member.is_caught_up());
    assert_eq!(member.lag(), Some(0));

    // A skipped renewal cycle resets streak back to 1 when still within bound.
    member.observe(
        u64::from(READER_OBSERVATION_CYCLES) + 2,
        true,
        true,
        true,
        100,
        100,
        5,
        1,
    );
    assert_eq!(member.tip_observation_cycles, 1);
    assert!(!member.eligible(100, 5));

    // Reported replay ahead of tip is out-of-bound and yields None lag.
    member.observe(
        u64::from(READER_OBSERVATION_CYCLES) + 3,
        true,
        true,
        true,
        105,
        100,
        5,
        1,
    );
    assert_eq!(member.tip_observation_cycles, 0);
    assert_eq!(member.lag(), None);
    assert!(!member.eligible(100, 5));
}

#[test]
fn spill_pool_roster_management_reconfigure_resets_window_and_counts_accurately() {
    let mut pool = SpillPool::default();
    assert!(pool.is_empty());
    assert_eq!(pool.len(), 0);
    assert!(!pool.observe("ghost", 1, true, true, true, 10, 10, 2, 0));

    pool.configure("node-c");
    pool.configure("node-a");
    pool.configure("node-b");
    assert_eq!(pool.len(), 3);
    assert!(pool.contains("node-a"));

    let ordered: Vec<&str> = pool.members().map(|m| m.identity.as_str()).collect();
    assert_eq!(ordered, vec!["node-a", "node-b", "node-c"]);

    warm_member(&mut pool, "node-a", true, 50, 50, 4, 0);
    warm_member(&mut pool, "node-b", false, 48, 50, 4, 0);
    pool.observe("node-c", 1, true, false, false, 50, 50, 4, 0);

    assert_eq!(pool.reachable_count(), 2);
    assert_eq!(pool.healthy_count(), 1);
    assert_eq!(pool.eligible_count(50, 4), 2);

    // Reconfiguring an existing identity resets its observation streak.
    pool.configure("node-a");
    assert_eq!(pool.eligible_count(50, 4), 1);
    let reset = pool.member("node-a");
    assert!(matches!(reset, Some(m) if m.tip_observation_cycles == 0));

    assert!(pool.remove("node-c").is_some());
    assert_eq!(pool.len(), 2);
    assert!(!pool.contains("node-c"));
}

#[test]
fn select_successor_enforces_five_tier_priority_and_expiry_exclusion() {
    let mut pool = SpillPool::default();
    for id in ["node-a", "node-b", "node-c", "node-d", "node-e"] {
        pool.configure(id);
    }

    // node-e: lagging by 2, healthy, 0 held worlds (loses to exact-tip candidates)
    warm_member(&mut pool, "node-e", true, 98, 100, 5, 0);
    // node-d: exact tip, unhealthy, 0 held worlds (loses to healthy exact-tip)
    warm_member(&mut pool, "node-d", false, 100, 100, 5, 0);
    // node-c: exact tip, healthy, 2 held worlds (loses to fewer held worlds)
    warm_member(&mut pool, "node-c", true, 100, 100, 5, 2);
    // node-b and node-a: exact tip, healthy, 1 held world (tied on top 3 tiers)
    warm_member(&mut pool, "node-b", true, 100, 100, 5, 1);
    warm_member(&mut pool, "node-a", true, 100, 100, 5, 1);

    // On Recovery, stickiness breaks the tie in favor of previous holder node-b.
    let sticky = pool.select_successor(100, 5, Some("node-b"), FailoverCause::Recovery);
    assert_eq!(sticky.map(|m| m.identity.as_str()), Some("node-b"));

    // Without stickiness, lexical identity picks node-a.
    let lexical = pool.select_successor(100, 5, None, FailoverCause::Recovery);
    assert_eq!(lexical.map(|m| m.identity.as_str()), Some("node-a"));

    // On HolderExpired, previous holder node-a is excluded, so node-b wins.
    let expired = pool.select_successor(100, 5, Some("node-a"), FailoverCause::HolderExpired);
    assert_eq!(expired.map(|m| m.identity.as_str()), Some("node-b"));

    // If the only eligible member is the expired holder, no successor is returned.
    let mut solo = SpillPool::default();
    solo.configure("only-node");
    warm_member(&mut solo, "only-node", true, 100, 100, 5, 0);
    assert!(
        solo.select_successor(100, 5, Some("only-node"), FailoverCause::HolderExpired)
            .is_none()
    );
    assert_eq!(
        solo.select_successor(100, 5, Some("only-node"), FailoverCause::Recovery)
            .map(|m| m.identity.as_str()),
        Some("only-node")
    );
}

#[test]
fn spill_pool_and_member_serde_round_trip_and_deny_unknown_fields() -> Result<(), serde_json::Error>
{
    let mut pool = SpillPool::default();
    pool.configure("node-alpha");
    warm_member(&mut pool, "node-alpha", true, 42, 42, 3, 2);

    let json = serde_json::to_string(&pool)?;
    let decoded: SpillPool = serde_json::from_str(&json)?;
    assert_eq!(decoded, pool);

    let bad_pool: Result<SpillPool, _> = serde_json::from_str(r#"{"members":{},"extra":1}"#);
    assert!(bad_pool.is_err());

    let bad_member: Result<PoolMember, _> = serde_json::from_str(
        r#"{"identity":"x","authenticated":false,"reachable":false,"healthy":false,"replay_position":0,"journal_tip":0,"holder_count":0,"last_renewal_cycle":null,"tip_observation_cycles":0,"bogus":true}"#,
    );
    assert!(bad_member.is_err());
    Ok(())
}
