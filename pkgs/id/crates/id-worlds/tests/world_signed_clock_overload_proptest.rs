//! Property-based tests for `world::signed`, `world::clock`, and
//! `world::overload` invariants.
//!
//! Refs #20785

use id_worlds::world::hotness::{HotnessBand, HotnessReport};
use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadReport,
};
use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use id_worlds::world::{Clock, HostCapacitySnapshot, ManualClock, SystemClock};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn arb_overload_level() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
    ]
}

proptest! {
    #[test]
    fn prop_world_group_is_deterministic_and_separates_distinct_worlds(
        w1 in "[a-z][a-z0-9_-]{0,20}",
        w2 in "[a-z][a-z0-9_-]{0,20}",
    ) {
        prop_assert_eq!(world_group(&w1), world_group(&w1));
        if w1 != w2 {
            prop_assert_ne!(world_group(&w1), world_group(&w2));
        }
    }

    #[test]
    fn prop_move_chain_verifies_sequential_moves_and_rejects_tampering(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        steps in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=64), 1..=6),
    ) {
        prop_assert_eq!(MOVE_KIND, "world.move");
        let key = SigningKey::from_bytes(&key_seed);
        let author = *key.verifying_key().as_bytes();
        let mut chain = MoveChain::new();
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert!(chain.frontier().is_none());

        for (idx, payload) in steps.iter().enumerate() {
            let seq = u32::try_from(idx).unwrap_or(0);
            let signed = sign_move(&key, &world_id, seq, chain.frontier(), payload);
            prop_assert!(signed.is_ok());
            if let Ok(ev) = signed {
                // Tampered payload must fail verification before acceptance.
                let mut bad_payload = payload.clone();
                bad_payload[0] ^= 0x01;
                prop_assert!(chain.verify(&ev.bytes, &world_id, &bad_payload, &author).is_err());

                // Wrong world ID must fail verification.
                let wrong_world = format!("{world_id}-other");
                prop_assert!(chain.verify(&ev.bytes, &wrong_world, payload, &author).is_err());

                // Valid event advances seq and frontier monotonically.
                let accepted = chain.verify_and_accept(&ev.bytes, &world_id, payload, &author);
                prop_assert!(accepted.is_ok());
                if let Ok(acc) = accepted {
                    prop_assert_eq!(chain.next_seq(), seq.saturating_add(1));
                    prop_assert_eq!(chain.frontier(), Some(acc.id));
                }
            }
        }
    }

    #[test]
    fn prop_sign_move_rejects_whitespace_only_world_ids(
        key_seed in any::<[u8; 32]>(),
        spaces in 0_usize..=12_usize,
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let blank = " ".repeat(spaces);
        prop_assert!(sign_move(&key, &blank, 0, None, &payload).is_err());
    }

    #[test]
    fn prop_manual_clock_advances_monotonically(
        start_ms in 0_u64..10_000_000_000_u64,
        deltas in proptest::collection::vec(0_u64..1_000_000_u64, 0..=16),
    ) {
        let clock = ManualClock::new(start_ms);
        prop_assert_eq!(clock.now_ms(), start_ms);
        let mut expected = start_ms;
        let mut prev_instant = clock.now_instant();

        for delta in deltas {
            clock.advance(delta);
            expected = expected.saturating_add(delta);
            prop_assert_eq!(clock.now_ms(), expected);
            let now_inst = clock.now_instant();
            prop_assert!(now_inst >= prev_instant);
            prev_instant = now_inst;
        }
    }

    #[test]
    fn prop_overload_levels_have_monotone_actions_and_json_roundtrip(
        a in arb_overload_level(),
        b in arb_overload_level(),
    ) {
        let act_a = a.actions();
        let act_b = b.actions();
        prop_assert_eq!(a.is_healthy(), a == OverloadLevel::Healthy);
        prop_assert_eq!(a.is_degraded(), a != OverloadLevel::Healthy);
        prop_assert_eq!(act_a.any_active(), a.is_degraded());

        if a <= b {
            prop_assert!(!act_a.coalesce_replaceable_presence || act_b.coalesce_replaceable_presence);
            prop_assert!(!act_a.bound_history || act_b.bound_history);
            prop_assert!(!act_a.refuse_new_guest_work || act_b.refuse_new_guest_work);
        }

        let json = serde_json::to_string(&a);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<OverloadLevel, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(a));
        }
    }

    #[test]
    fn prop_overload_controller_remains_healthy_under_healthy_snapshots(
        sample_count in 0_usize..=16_usize,
        ticks in 1_usize..=6_usize,
    ) {
        let mut ctrl = OverloadController::default();
        let hotness = HotnessReport {
            band: HotnessBand::Healthy,
            fired: Vec::new(),
            samples: sample_count,
        };
        let host = HostCapacitySnapshot::aggregate(&[]);

        for _ in 0..ticks {
            let report = ctrl.observe(&hotness, &host);
            prop_assert_eq!(report.level, OverloadLevel::Healthy);
            prop_assert!(!report.actions.any_active());
        }

        let json = serde_json::to_string(&ctrl.report());
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<OverloadReport, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(ctrl.report().clone()));
        }
    }
}

#[test]
fn system_clock_and_overload_policy_constants_are_valid() {
    assert_eq!(OVERLOAD_POLICY_VERSION, 1);
    assert!(OVERLOAD_RECOVERY_WINDOW_SAMPLES >= 1);
    let sys = SystemClock;
    assert!(sys.now_ms() > 0);
}
