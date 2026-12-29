#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::sync::Arc;

use id_worlds::world::{SystemClock, WorldCore, WorldLimits};
use proptest::prelude::*;

fn non_blank_world_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,48}"
}

fn whitespace_only() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\r')],
        0..16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn world_core_rejects_blank_or_whitespace_world_ids(blank in whitespace_only()) {
        prop_assert!(WorldCore::new(blank.clone(), WorldLimits::default()).is_err());
        prop_assert!(
            WorldCore::new_with_clock(blank, WorldLimits::default(), Arc::new(SystemClock))
                .is_err()
        );
    }

    #[test]
    fn world_core_accepts_non_blank_ids_with_default_limits(world_id in non_blank_world_id()) {
        prop_assert!(WorldCore::new(world_id.clone(), WorldLimits::default()).is_ok());
        prop_assert!(
            WorldCore::new_with_clock(world_id, WorldLimits::default(), Arc::new(SystemClock))
                .is_ok()
        );
    }

    #[test]
    fn world_core_rejects_any_zero_required_limit_field(
        world_id in non_blank_world_id(),
        zero_field in 0_u8..7_u8,
    ) {
        let mut limits = WorldLimits::default();
        match zero_field {
            0 => limits.participants = 0,
            1 => limits.chat_bytes = 0,
            2 => limits.input_bytes = 0,
            3 => limits.retained_events = 0,
            4 => limits.presentation_bytes = 0,
            5 => limits.snapshot_bytes = 0,
            _ => limits.min_tick_ms = 0,
        }
        prop_assert!(WorldCore::new(world_id, limits).is_err());
    }

    #[test]
    fn world_core_accepts_arbitrary_positive_limits_and_optional_zero_checkpoint(
        world_id in non_blank_world_id(),
        participants in 1_usize..=4096,
        chat_bytes in 1_usize..=65_536,
        input_bytes in 1_usize..=65_536,
        retained_events in 1_usize..=4096,
        presentation_bytes in 1_usize..=65_536,
        snapshot_bytes in 1_usize..=1_048_576,
        checkpoint_every in any::<u64>(),
        min_tick_ms in 1_u64..=60_000,
        region_sharded in any::<bool>(),
        grant_on_use in any::<bool>(),
    ) {
        let limits = WorldLimits {
            participants,
            chat_bytes,
            input_bytes,
            region_sharded,
            retained_events,
            presentation_bytes,
            snapshot_bytes,
            checkpoint_every,
            min_tick_ms,
            grant_on_use,
            ..WorldLimits::default()
        };
        prop_assert!(WorldCore::new(world_id, limits).is_ok());
    }

    #[test]
    fn world_core_validates_server_caps_ceiling_names(
        world_id in non_blank_world_id(),
        bad_cap in prop_oneof![
            Just("".to_owned()),
            Just("invalid cap with spaces".to_owned()),
            Just("UNKNOWN.CAP.NAME".to_owned()),
            "not_a_real_cap_[a-z0-9]{1,16}".prop_map(|s| s),
        ],
    ) {
        let mut empty_caps = WorldLimits::default();
        empty_caps.server_caps = BTreeSet::new();
        prop_assert!(WorldCore::new(world_id.clone(), empty_caps).is_ok());

        let mut bad_limits = WorldLimits::default();
        bad_limits.server_caps.insert(bad_cap);
        prop_assert!(WorldCore::new(world_id, bad_limits).is_err());
    }
}
