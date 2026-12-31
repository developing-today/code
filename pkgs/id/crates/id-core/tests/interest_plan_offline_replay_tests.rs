//! Defensive offline-replay verification tests for `id_core::interest_plan`
//! (Refs #21542, #21626).
//!
//! Exercises `Pos::dist2` symmetry and world-scale clamping, exact spatial
//! distance band boundaries (axial and diagonal), graph-hop capping and
//! exclusion, exact 81% hysteresis thresholds across all three upgrade edges,
//! immediate downgrades and unobserved-entity reset with deterministic sorting,
//! graph-hop upgrade hysteresis behavior, `handoff_events` zone-change
//! isolation and ordering, and `Tier` ordering/`hz()`/`Display` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::interest_plan::{
    EntityObs, FAR_D2, GRAPH_CAP_HOPS, GRAPH_OUT_HOPS, HYSTERESIS_PERCENT, Handoff, MID_D2,
    NEAR_D2, Planner, Pos, Tier, handoff_events, raw_tier,
};

const ORIGIN: Pos = Pos { x: 0, y: 0 };

fn obs(id: u64, zone: &str, x: i64, y: i64, graph_hops: u32) -> EntityObs {
    EntityObs {
        id,
        zone: zone.to_owned(),
        pos: Pos { x, y },
        graph_hops,
    }
}

#[test]
fn offline_replay_pos_dist2_symmetry_zero_diagonal_and_clamp_ceiling() {
    let a = Pos { x: 10, y: -5 };
    let b = Pos { x: 13, y: -1 };
    assert_eq!(a.dist2(a), 0);
    assert_eq!(a.dist2(b), 25);
    assert_eq!(b.dist2(a), 25);

    let limit: i64 = 1 << 20;
    let far = Pos {
        x: 10_000_000,
        y: -10_000_000,
    };
    assert_eq!(ORIGIN.dist2(far), 2 * limit * limit);
    assert_eq!(far.dist2(ORIGIN), 2 * limit * limit);
}

#[test]
fn offline_replay_raw_tier_exact_distance_boundaries_and_diagonal_cutoff() {
    assert_eq!(NEAR_D2, 32 * 32);
    assert_eq!(MID_D2, 96 * 96);
    assert_eq!(FAR_D2, 256 * 256);

    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 32, 0, 0)), Tier::Hz60);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 33, 0, 0)), Tier::Hz10);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 96, 0, 0)), Tier::Hz10);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 97, 0, 0)), Tier::Hz1);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 256, 0, 0)), Tier::Hz1);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 257, 0, 0)), Tier::Out);

    // Diagonal boundary around NEAR_D2 = 1024: 22^2 + 22^2 = 968 <= 1024, 23^2 + 23^2 = 1058 > 1024.
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 22, 22, 0)), Tier::Hz60);
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 23, 23, 0)), Tier::Hz10);
}

#[test]
fn offline_replay_graph_hop_cap_and_exclusion_boundaries() {
    // At or below GRAPH_CAP_HOPS (2): spatial tier is uncapped.
    for hops in 0..=GRAPH_CAP_HOPS {
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 0, 0, hops)), Tier::Hz60);
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 50, 0, hops)), Tier::Hz10);
    }

    // Between GRAPH_CAP_HOPS + 1 and GRAPH_OUT_HOPS (3..=4): capped at Hz1, never raised above spatial.
    for hops in (GRAPH_CAP_HOPS + 1)..=GRAPH_OUT_HOPS {
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 0, 0, hops)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 50, 0, hops)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 200, 0, hops)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 257, 0, hops)), Tier::Out);
    }

    // Beyond GRAPH_OUT_HOPS: always Out even at zero spatial distance.
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 0, 0, GRAPH_OUT_HOPS + 1)),
        Tier::Out
    );
    assert_eq!(raw_tier(ORIGIN, &obs(1, "z0", 0, 0, u32::MAX)), Tier::Out);
}

#[test]
fn offline_replay_hysteresis_exact_81_percent_threshold_across_all_tier_upgrades() {
    assert_eq!(HYSTERESIS_PERCENT, 81);

    // 1. Hz10 -> Hz60: 29^2 * 100 = 84_100 > 82_944 (holds), 28^2 * 100 = 78_400 <= 82_944 (upgrades).
    let mut p_near = Planner::new();
    assert_eq!(
        p_near.plan(ORIGIN, &[obs(1, "z0", 40, 0, 0)]),
        vec![(1, Tier::Hz10)]
    );
    assert_eq!(
        p_near.plan(ORIGIN, &[obs(1, "z0", 29, 0, 0)]),
        vec![(1, Tier::Hz10)]
    );
    assert_eq!(
        p_near.plan(ORIGIN, &[obs(1, "z0", 28, 0, 0)]),
        vec![(1, Tier::Hz60)]
    );

    // 2. Hz1 -> Hz10: 87^2 * 100 = 756_900 > 746_496 (holds), 86^2 * 100 = 739_600 <= 746_496 (upgrades).
    let mut p_mid = Planner::new();
    assert_eq!(
        p_mid.plan(ORIGIN, &[obs(2, "z0", 120, 0, 0)]),
        vec![(2, Tier::Hz1)]
    );
    assert_eq!(
        p_mid.plan(ORIGIN, &[obs(2, "z0", 87, 0, 0)]),
        vec![(2, Tier::Hz1)]
    );
    assert_eq!(
        p_mid.plan(ORIGIN, &[obs(2, "z0", 86, 0, 0)]),
        vec![(2, Tier::Hz10)]
    );

    // 3. Out -> Hz1: 231^2 * 100 = 5_336_100 > 5_308_416 (holds), 230^2 * 100 = 5_290_000 <= 5_308_416 (upgrades).
    let mut p_far = Planner::new();
    assert_eq!(
        p_far.plan(ORIGIN, &[obs(3, "z0", 300, 0, 0)]),
        vec![(3, Tier::Out)]
    );
    assert_eq!(
        p_far.plan(ORIGIN, &[obs(3, "z0", 231, 0, 0)]),
        vec![(3, Tier::Out)]
    );
    assert_eq!(
        p_far.plan(ORIGIN, &[obs(3, "z0", 230, 0, 0)]),
        vec![(3, Tier::Hz1)]
    );
}

#[test]
fn offline_replay_planner_immediate_downgrade_unobserved_reset_and_id_sorting() {
    let mut planner = Planner::new();
    let tick1 = planner.plan(
        ORIGIN,
        &[
            obs(30, "z0", 300, 0, 0),
            obs(10, "z0", 10, 0, 0),
            obs(20, "z0", 50, 0, 0),
        ],
    );
    assert_eq!(
        tick1,
        vec![(10, Tier::Hz60), (20, Tier::Hz10), (30, Tier::Out)]
    );

    // Immediate downgrade from Hz60 directly to Out when moving far away.
    let tick2 = planner.plan(ORIGIN, &[obs(10, "z0", 300, 0, 0)]);
    assert_eq!(tick2, vec![(10, Tier::Out)]);

    // Dropping entity 10 for one tick clears its hysteresis state.
    assert!(planner.plan(ORIGIN, &[]).is_empty());
    assert_eq!(
        planner.plan(ORIGIN, &[obs(10, "z0", 31, 0, 0)]),
        vec![(10, Tier::Hz60)]
    );
}

#[test]
fn offline_replay_graph_hop_upgrade_hysteresis_holds_prior_tier_when_outside_target_band() {
    // Documents current Planner::plan behavior: when graph_hops drops from 3 (Hz1)
    // to 0 at x = 30 (raw = Hz60, d2 = 900 -> 90_000 > NEAR_D2 * 81 = 82_944),
    // the spatial hysteresis check rejects the Hz60 upgrade and holds Hz1 rather
    // than stepping up to Hz10.
    let mut planner = Planner::new();
    assert_eq!(
        planner.plan(ORIGIN, &[obs(1, "z0", 30, 0, 3)]),
        vec![(1, Tier::Hz1)]
    );
    assert_eq!(
        planner.plan(ORIGIN, &[obs(1, "z0", 30, 0, 0)]),
        vec![(1, Tier::Hz1)]
    );
    assert_eq!(
        planner.plan(ORIGIN, &[obs(1, "z0", 28, 0, 0)]),
        vec![(1, Tier::Hz60)]
    );
}

#[test]
fn offline_replay_handoff_events_sorting_no_op_same_zone_and_appear_disappear() {
    let mut before = BTreeMap::new();
    before.insert(10, "zone-a".to_owned());
    before.insert(20, "zone-a".to_owned());
    before.insert(30, "zone-b".to_owned());
    before.insert(40, "zone-c".to_owned());

    let after = vec![
        obs(30, "zone-z", 0, 0, 0),
        obs(50, "zone-new", 0, 0, 0),
        obs(20, "zone-a", 0, 0, 0),
        obs(10, "zone-b", 0, 0, 0),
    ];

    // Entity 40 disappeared, 50 appeared, 20 stayed in zone-a; only 10 and 30 hand off, sorted by id.
    let handoffs = handoff_events(&before, &after);
    assert_eq!(
        handoffs,
        vec![
            Handoff {
                id: 10,
                from: "zone-a".to_owned(),
                to: "zone-b".to_owned(),
            },
            Handoff {
                id: 30,
                from: "zone-b".to_owned(),
                to: "zone-z".to_owned(),
            },
        ]
    );

    assert!(handoff_events(&BTreeMap::new(), &after).is_empty());
    assert!(handoff_events(&before, &[]).is_empty());
}

#[test]
fn offline_replay_tier_ordering_hz_and_display_contract() {
    assert!(Tier::Hz60 < Tier::Hz10);
    assert!(Tier::Hz10 < Tier::Hz1);
    assert!(Tier::Hz1 < Tier::Out);

    for (tier, expected_hz, expected_text) in [
        (Tier::Hz60, 60, "60 Hz"),
        (Tier::Hz10, 10, "10 Hz"),
        (Tier::Hz1, 1, "1 Hz"),
        (Tier::Out, 0, "0 Hz"),
    ] {
        assert_eq!(tier.hz(), expected_hz);
        assert_eq!(format!("{tier}"), expected_text);
    }
}
