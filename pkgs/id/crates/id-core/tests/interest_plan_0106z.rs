//! Integration tests for `id_core::interest_plan` (#21542).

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
fn pos_dist2_clamps_extreme_deltas_without_overflow() {
    let a = Pos { x: 0, y: 0 };
    let b = Pos {
        x: 50_000_000,
        y: -50_000_000,
    };
    let max_delta = 1_i64 << 20;
    assert_eq!(a.dist2(b), 2 * max_delta * max_delta);
    assert_eq!(b.dist2(a), a.dist2(b));
    assert_eq!(a.dist2(a), 0);
}

#[test]
fn tier_constants_ordering_hz_and_display_match_contract() {
    assert_eq!(NEAR_D2, 32 * 32);
    assert_eq!(MID_D2, 96 * 96);
    assert_eq!(FAR_D2, 256 * 256);
    assert_eq!(GRAPH_CAP_HOPS, 2);
    assert_eq!(GRAPH_OUT_HOPS, 4);
    assert_eq!(HYSTERESIS_PERCENT, 81);

    assert!(Tier::Hz60 < Tier::Hz10);
    assert!(Tier::Hz10 < Tier::Hz1);
    assert!(Tier::Hz1 < Tier::Out);

    assert_eq!(Tier::Hz60.hz(), 60);
    assert_eq!(Tier::Hz10.hz(), 10);
    assert_eq!(Tier::Hz1.hz(), 1);
    assert_eq!(Tier::Out.hz(), 0);

    assert_eq!(Tier::Hz60.to_string(), "60 Hz");
    assert_eq!(Tier::Hz10.to_string(), "10 Hz");
    assert_eq!(Tier::Hz1.to_string(), "1 Hz");
    assert_eq!(Tier::Out.to_string(), "0 Hz");
}

#[test]
fn raw_tier_respects_exact_spatial_and_graph_boundaries() {
    // Exact spatial boundaries at graph_hops == GRAPH_CAP_HOPS (still uncapped).
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 32, 0, GRAPH_CAP_HOPS)),
        Tier::Hz60
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 33, 0, GRAPH_CAP_HOPS)),
        Tier::Hz10
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 96, 0, GRAPH_CAP_HOPS)),
        Tier::Hz10
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 97, 0, GRAPH_CAP_HOPS)),
        Tier::Hz1
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 256, 0, GRAPH_CAP_HOPS)),
        Tier::Hz1
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(1, "z0", 257, 0, GRAPH_CAP_HOPS)),
        Tier::Out
    );

    // Above GRAPH_CAP_HOPS and <= GRAPH_OUT_HOPS caps Hz60/Hz10 at Hz1, never raises Out.
    assert_eq!(
        raw_tier(ORIGIN, &obs(2, "z0", 0, 0, GRAPH_CAP_HOPS + 1)),
        Tier::Hz1
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(2, "z0", 50, 0, GRAPH_OUT_HOPS)),
        Tier::Hz1
    );
    assert_eq!(
        raw_tier(ORIGIN, &obs(2, "z0", 257, 0, GRAPH_OUT_HOPS)),
        Tier::Out
    );

    // Above GRAPH_OUT_HOPS is always Out even at zero spatial distance.
    assert_eq!(
        raw_tier(ORIGIN, &obs(3, "z0", 0, 0, GRAPH_OUT_HOPS + 1)),
        Tier::Out
    );
}

#[test]
fn planner_enforces_hysteresis_across_all_upgrade_bands_and_sorts_by_id() {
    let mut planner = Planner::new();

    // Unseen entities take their raw tiers, returned sorted by entity id.
    let tick0 = planner.plan(
        ORIGIN,
        &[
            obs(30, "z0", 300, 0, 0), // Out
            obs(10, "z0", 120, 0, 0), // Hz1
            obs(20, "z0", 40, 0, 0),  // Hz10
        ],
    );
    assert_eq!(
        tick0,
        vec![(10, Tier::Hz1), (20, Tier::Hz10), (30, Tier::Out)]
    );

    // Just inside each faster band (above 81% of squared bound) must hold previous tier:
    // - Out -> Hz1 threshold: 231^2 * 100 = 5_336_100 > 65_536 * 81 (5_308_416) -> holds Out
    // - Hz1 -> Hz10 threshold: 87^2 * 100 = 756_900 > 9_216 * 81 (746_496) -> holds Hz1
    // - Hz10 -> Hz60 threshold: 29^2 * 100 = 84_100 > 1_024 * 81 (82_944) -> holds Hz10
    let tick1 = planner.plan(
        ORIGIN,
        &[
            obs(30, "z0", 231, 0, 0),
            obs(10, "z0", 87, 0, 0),
            obs(20, "z0", 29, 0, 0),
        ],
    );
    assert_eq!(
        tick1,
        vec![(10, Tier::Hz1), (20, Tier::Hz10), (30, Tier::Out)]
    );

    // Properly inside each faster band (<= 81% of squared bound) upgrades immediately:
    // - 230^2 * 100 = 5_290_000 <= 5_308_416 -> Hz1
    // - 86^2 * 100 = 739_600 <= 746_496 -> Hz10
    // - 28^2 * 100 = 78_400 <= 82_944 -> Hz60
    let tick2 = planner.plan(
        ORIGIN,
        &[
            obs(30, "z0", 230, 0, 0),
            obs(10, "z0", 86, 0, 0),
            obs(20, "z0", 28, 0, 0),
        ],
    );
    assert_eq!(
        tick2,
        vec![(10, Tier::Hz10), (20, Tier::Hz60), (30, Tier::Hz1)]
    );

    // Downgrades happen immediately on the next tick; omitted entity (20) is forgotten.
    let tick3 = planner.plan(
        ORIGIN,
        &[
            obs(30, "z0", 257, 0, 0), // Out
            obs(10, "z0", 97, 0, 0),  // Hz1
        ],
    );
    assert_eq!(tick3, vec![(10, Tier::Hz1), (30, Tier::Out)]);

    // Re-appearing entity (20) has no stale memory and takes its raw tier directly.
    let tick4 = planner.plan(ORIGIN, &[obs(20, "z0", 31, 0, 0)]);
    assert_eq!(tick4, vec![(20, Tier::Hz60)]);
}

#[test]
fn handoff_events_sorts_by_id_and_ignores_stationary_new_or_vanished_entities() {
    let mut before = BTreeMap::new();
    before.insert(5, "alpha".to_owned());
    before.insert(2, "alpha".to_owned());
    before.insert(9, "beta".to_owned());
    before.insert(1, "gamma".to_owned());

    let after = vec![
        obs(9, "delta", 0, 0, 0),  // handoff: beta -> delta
        obs(5, "alpha", 10, 0, 0), // same zone: ignored
        obs(2, "beta", 0, 0, 0),   // handoff: alpha -> beta
        obs(7, "alpha", 0, 0, 0),  // newly appeared: ignored
    ];

    let events = handoff_events(&before, &after);
    assert_eq!(
        events,
        vec![
            Handoff {
                id: 2,
                from: "alpha".to_owned(),
                to: "beta".to_owned(),
            },
            Handoff {
                id: 9,
                from: "beta".to_owned(),
                to: "delta".to_owned(),
            },
        ]
    );
}
