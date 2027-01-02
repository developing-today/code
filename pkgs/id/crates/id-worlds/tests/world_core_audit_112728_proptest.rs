//! Property-based and unit audit tests for `id_worlds::world::core`.
//!
//! Run `112728` — strictly additive audit coverage for `WorldCore`
//! construction validation (`new`, `new_with_clock`), limit nonzero guards,
//! and journal replay parity between `WorldCore::restore` and
//! `WorldCore::restore_replica`.
//!
//! Refs #20785

use std::sync::Arc;

use id_worlds::world::{
    JOURNAL_VERSION, JOURNAL_VERSION_PORTALS, JournalEntry, ManualClock, WorldCore, WorldLimits,
};
use proptest::prelude::*;

const BASE_EPOCH_MS: u64 = 1_700_000_000_000;

#[test]
fn new_rejects_empty_world_id_and_zero_limit_fields() {
    assert!(WorldCore::new("", WorldLimits::default()).is_err());
    assert!(WorldCore::new("   \t\n ", WorldLimits::default()).is_err());

    let mut zero_participants = WorldLimits::default();
    zero_participants.participants = 0;
    assert!(WorldCore::new("w-0", zero_participants).is_err());

    let mut zero_chat = WorldLimits::default();
    zero_chat.chat_bytes = 0;
    assert!(WorldCore::new("w-1", zero_chat).is_err());

    let mut zero_input = WorldLimits::default();
    zero_input.input_bytes = 0;
    assert!(WorldCore::new("w-2", zero_input).is_err());

    let mut zero_retained = WorldLimits::default();
    zero_retained.retained_events = 0;
    assert!(WorldCore::new("w-3", zero_retained).is_err());

    let mut zero_presentation = WorldLimits::default();
    zero_presentation.presentation_bytes = 0;
    assert!(WorldCore::new("w-4", zero_presentation).is_err());

    let mut zero_snapshot = WorldLimits::default();
    zero_snapshot.snapshot_bytes = 0;
    assert!(WorldCore::new("w-5", zero_snapshot).is_err());

    let mut zero_tick = WorldLimits::default();
    zero_tick.min_tick_ms = 0;
    assert!(WorldCore::new("w-6", zero_tick).is_err());
}

#[test]
fn restore_and_restore_replica_reject_mismatched_world_id_header() {
    let entries = vec![JournalEntry::Created {
        world_id: "other-world".to_owned(),
        version: JOURNAL_VERSION,
    }];
    assert!(WorldCore::restore("expected-world", WorldLimits::default(), entries.clone()).is_err());
    assert!(
        WorldCore::restore_replica("expected-world", WorldLimits::default(), entries).is_err()
    );
}

#[test]
fn restore_and_restore_replica_replay_portal_grants_identically() -> anyhow::Result<()> {
    let entries = vec![
        JournalEntry::Created {
            world_id: "portal-replay-112728".to_owned(),
            version: JOURNAL_VERSION_PORTALS,
        },
        JournalEntry::PortalGrantSet {
            peer: "peer-alpha".to_owned(),
            granted: true,
        },
        JournalEntry::PortalGrantSet {
            peer: "peer-beta".to_owned(),
            granted: true,
        },
        JournalEntry::PortalGrantSet {
            peer: "peer-alpha".to_owned(),
            granted: false,
        },
    ];

    let primary = WorldCore::restore(
        "portal-replay-112728",
        WorldLimits::default(),
        entries.clone(),
    )?;
    let replica = WorldCore::restore_replica(
        "portal-replay-112728",
        WorldLimits::default(),
        entries,
    )?;

    assert_eq!(primary.core.world_id(), "portal-replay-112728");
    assert_eq!(replica.core.world_id(), "portal-replay-112728");
    assert_eq!(
        primary.core.current_sequence(),
        replica.core.current_sequence()
    );
    assert!(primary.recovery_events.is_empty());
    assert!(replica.recovery_events.is_empty());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_new_and_empty_restore_invariants_for_valid_world_ids(
        world_id in "[a-zA-Z0-9_-]{1,32}",
    ) {
        let limits = WorldLimits::default();
        let clock = Arc::new(ManualClock::new(BASE_EPOCH_MS));

        let core_sys = WorldCore::new(world_id.clone(), limits.clone())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let core_clk = WorldCore::new_with_clock(world_id.clone(), limits.clone(), clock)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let restored = WorldCore::restore(world_id.clone(), limits.clone(), Vec::new())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let replica = WorldCore::restore_replica(world_id.clone(), limits, Vec::new())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(core_sys.world_id(), world_id.as_str());
        prop_assert_eq!(core_clk.world_id(), world_id.as_str());
        prop_assert_eq!(restored.core.world_id(), world_id.as_str());
        prop_assert_eq!(replica.core.world_id(), world_id.as_str());

        prop_assert_eq!(core_sys.current_sequence(), 0);
        prop_assert_eq!(core_clk.current_sequence(), 0);
        prop_assert_eq!(restored.core.current_sequence(), 0);
        prop_assert_eq!(replica.core.current_sequence(), 0);

        prop_assert!(restored.recovery_events.is_empty());
        prop_assert!(replica.recovery_events.is_empty());
    }

    #[test]
    fn prop_whitespace_world_id_always_rejected(blank in "[ \t\n\r]{0,16}") {
        prop_assert!(WorldCore::new(blank.clone(), WorldLimits::default()).is_err());
        prop_assert!(WorldCore::restore(blank.clone(), WorldLimits::default(), Vec::new()).is_err());
        prop_assert!(WorldCore::restore_replica(blank, WorldLimits::default(), Vec::new()).is_err());
    }

    #[test]
    fn prop_restore_and_replica_parity_on_portal_grant_sequences(
        world_id in "[a-z][a-z0-9-]{1,16}",
        ops in prop::collection::vec(("[a-z][a-z0-9-]{1,12}", any::<bool>()), 1..16),
    ) {
        let mut entries = Vec::with_capacity(ops.len().saturating_add(1));
        entries.push(JournalEntry::Created {
            world_id: world_id.clone(),
            version: JOURNAL_VERSION_PORTALS,
        });
        for (peer, granted) in ops {
            entries.push(JournalEntry::PortalGrantSet { peer, granted });
        }

        let primary = WorldCore::restore(world_id.clone(), WorldLimits::default(), entries.clone())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let replica = WorldCore::restore_replica(world_id.clone(), WorldLimits::default(), entries)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(primary.core.world_id(), world_id.as_str());
        prop_assert_eq!(replica.core.world_id(), world_id.as_str());
        prop_assert_eq!(primary.core.current_sequence(), replica.core.current_sequence());
        prop_assert_eq!(primary.core.isolation(), replica.core.isolation());
        prop_assert_eq!(primary.core.policy(), replica.core.policy());
        prop_assert!(primary.recovery_events.is_empty());
        prop_assert!(replica.recovery_events.is_empty());
    }
}
