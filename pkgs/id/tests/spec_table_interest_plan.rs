//! Spec-derived test table for `id_core::interest_plan` (Refs #20793, #20785).

use std::collections::BTreeMap;

use id_core::interest_plan::{
    EntityObs, FAR_D2, GRAPH_CAP_HOPS, GRAPH_OUT_HOPS, HYSTERESIS_PERCENT, Handoff, MID_D2,
    NEAR_D2, Planner, Pos, Tier, handoff_events, raw_tier,
};

fn obs(id: u64, zone: &str, x: i64, y: i64, graph_hops: u32) -> EntityObs {
    EntityObs {
        id,
        zone: zone.to_owned(),
        pos: Pos { x, y },
        graph_hops,
    }
}

#[test]
fn interest_plan_constants_tiers_and_dist2_table() {
    assert_eq!(NEAR_D2, 32 * 32);
    assert_eq!(MID_D2, 96 * 96);
    assert_eq!(FAR_D2, 256 * 256);
    assert_eq!(GRAPH_CAP_HOPS, 2);
    assert_eq!(GRAPH_OUT_HOPS, 4);
    assert_eq!(HYSTERESIS_PERCENT, 81);

    let tier_cases: &[(Tier, u32, &str)] = &[
        (Tier::Hz60, 60, "60 Hz"),
        (Tier::Hz10, 10, "10 Hz"),
        (Tier::Hz1, 1, "1 Hz"),
        (Tier::Out, 0, "0 Hz"),
    ];
    for &(tier, hz, label) in tier_cases {
        assert_eq!(tier.hz(), hz);
        assert_eq!(tier.to_string(), label);
    }
    assert!(Tier::Hz60 < Tier::Hz10);
    assert!(Tier::Hz10 < Tier::Hz1);
    assert!(Tier::Hz1 < Tier::Out);

    let origin = Pos::default();
    assert_eq!(origin.dist2(Pos { x: 3, y: 4 }), 25);
    assert_eq!(
        Pos { x: 10, y: -5 }.dist2(Pos { x: -2, y: 7 }),
        Pos { x: -2, y: 7 }.dist2(Pos { x: 10, y: -5 })
    );
    let clamped = 1_i64 << 20;
    assert_eq!(
        origin.dist2(Pos {
            x: clamped * 4,
            y: 0
        }),
        clamped * clamped
    );
}

#[test]
fn interest_plan_raw_tier_spatial_and_graph_table() {
    let origin = Pos { x: 0, y: 0 };

    let cases: &[(&str, i64, i64, u32, Tier)] = &[
        ("origin_0_hops", 0, 0, 0, Tier::Hz60),
        ("near_exact_boundary", 32, 0, 0, Tier::Hz60),
        ("near_just_outside", 32, 1, 0, Tier::Hz10),
        ("mid_exact_boundary", 96, 0, 2, Tier::Hz10),
        ("mid_just_outside", 96, 1, 2, Tier::Hz1),
        ("far_exact_boundary", 256, 0, 0, Tier::Hz1),
        ("far_just_outside", 256, 1, 0, Tier::Out),
        ("near_capped_at_3_hops", 5, 0, 3, Tier::Hz1),
        ("mid_capped_at_4_hops", 50, 0, 4, Tier::Hz1),
        ("far_unchanged_at_3_hops", 200, 0, 3, Tier::Hz1),
        ("out_not_raised_by_cap", 300, 0, 3, Tier::Out),
        ("near_excluded_at_5_hops", 0, 0, 5, Tier::Out),
    ];

    for &(label, x, y, hops, expected) in cases {
        let e = obs(1, "z0", x, y, hops);
        assert_eq!(raw_tier(origin, &e), expected, "{label}");
    }
}

#[test]
fn interest_plan_hysteresis_and_sorting_table() {
    let origin = Pos { x: 0, y: 0 };
    let mut planner = Planner::new();

    // First-seen entities take raw tier and output is sorted by entity id.
    let initial = planner.plan(
        origin,
        &[
            obs(30, "z0", 300, 0, 0),
            obs(10, "z0", 40, 0, 0),
            obs(20, "z0", 120, 0, 0),
        ],
    );
    assert_eq!(
        initial,
        vec![(10, Tier::Hz10), (20, Tier::Hz1), (30, Tier::Out)]
    );

    // Crossing just inside each faster boundary fails 81% hysteresis and holds previous tier:
    // - id 10: x=29 -> d2=841, 84100 > 1024*81 (82944) -> holds Hz10
    // - id 20: x=87 -> d2=7569, 756900 > 9216*81 (746496) -> holds Hz1
    // - id 30: x=231 -> d2=53361, 5336100 > 65536*81 (5308416) -> holds Out
    let held = planner.plan(
        origin,
        &[
            obs(10, "z0", 29, 0, 0),
            obs(20, "z0", 87, 0, 0),
            obs(30, "z0", 231, 0, 0),
        ],
    );
    assert_eq!(
        held,
        vec![(10, Tier::Hz10), (20, Tier::Hz1), (30, Tier::Out)]
    );

    // Moving properly inside the 81% band upgrades every entity:
    // - id 10: x=28 -> d2=784, 78400 <= 82944 -> Hz60
    // - id 20: x=86 -> d2=7396, 739600 <= 746496 -> Hz10
    // - id 30: x=230 -> d2=52900, 5290000 <= 5308416 -> Hz1
    let upgraded = planner.plan(
        origin,
        &[
            obs(10, "z0", 28, 0, 0),
            obs(20, "z0", 86, 0, 0),
            obs(30, "z0", 230, 0, 0),
        ],
    );
    assert_eq!(
        upgraded,
        vec![(10, Tier::Hz60), (20, Tier::Hz10), (30, Tier::Hz1)]
    );

    // Downgrades happen immediately; omitted entities are forgotten on reappearance.
    let downgraded = planner.plan(origin, &[obs(10, "z0", 33, 0, 0)]);
    assert_eq!(downgraded, vec![(10, Tier::Hz10)]);

    let reappeared = planner.plan(origin, &[obs(20, "z0", 31, 0, 0)]);
    assert_eq!(reappeared, vec![(20, Tier::Hz60)]);
}

#[test]
fn interest_plan_handoff_events_table() {
    let mut before = BTreeMap::new();
    before.insert(1_u64, "zone-a".to_owned());
    before.insert(2_u64, "zone-a".to_owned());
    before.insert(3_u64, "zone-b".to_owned());
    before.insert(4_u64, "zone-c".to_owned());

    let after = vec![
        obs(4, "zone-d", 0, 0, 0),
        obs(1, "zone-a", 10, 0, 0),
        obs(5, "zone-e", 0, 0, 0),
        obs(2, "zone-b", 0, 0, 0),
    ];

    let handoffs = handoff_events(&before, &after);
    assert_eq!(
        handoffs,
        vec![
            Handoff {
                id: 2,
                from: "zone-a".to_owned(),
                to: "zone-b".to_owned(),
            },
            Handoff {
                id: 4,
                from: "zone-c".to_owned(),
                to: "zone-d".to_owned(),
            },
        ]
    );
}
