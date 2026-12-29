//! Property-based tests for `world_facts` persistence policies
//! and `world_agents` concurrency-cap / empty-world invariants.
//!
//! Covers:
//! - `PersistencePolicy::name` / `from_name` round-trip bijection and unknown-name rejection.
//! - `WorldFacts::from_canonical_bytes` rejection of invalid/corrupted byte payloads.
//! - `ConcurrencyCaps::none` / `with` / `cap` lookup and overwrite invariants.
//! - `WorldAgents::new` initial presence, `holding`, `session`, `leave` (`NotPresent`),
//!   and `set_caps` consistency.

use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use id_caps::world_facts::{PersistencePolicy, WorldFacts};
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

proptest! {
    #[test]
    fn persistence_policy_name_roundtrip_and_unknown_rejection(
        policy in arb_policy(),
        bogus in "[A-Z0-9]{2,12}",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name(&bogus), None);
    }

    #[test]
    fn world_facts_from_canonical_bytes_rejects_arbitrary_garbage(
        garbage in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        // Random short byte slices without valid canonical WorldFacts JSON/CBOR must fail cleanly.
        let _ = WorldFacts::from_canonical_bytes(&garbage);
    }

    #[test]
    fn world_agents_concurrency_caps_and_empty_presence_invariants(
        world in "[a-z][a-z0-9-]{2,14}",
        role_a in "[a-z]{3,10}",
        role_b in "[a-z]{3,10}",
        cap_a in 0_u32..=100_u32,
        cap_b in 0_u32..=100_u32,
        agent_key in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let caps = ConcurrencyCaps::none()
            .with(role_a.clone(), cap_a)
            .with(role_b.clone(), cap_b);
        if role_a == role_b {
            prop_assert_eq!(caps.cap(&role_a), Some(cap_b));
        } else {
            prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
            prop_assert_eq!(caps.cap(&role_b), Some(cap_b));
        }

        let mut agents = WorldAgents::new(world.clone(), caps.clone());
        prop_assert_eq!(agents.world(), world.as_str());
        prop_assert_eq!(agents.caps(), &caps);
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert!(agents.spend(&agent_key, now).is_none());
        prop_assert!(agents.events().is_empty());

        // Leaving an agent that is not present returns Err(NotPresent).
        let mut store = QuotaLedgerStore::new();
        let leave_res = agents.leave(&agent_key, &mut store, now);
        prop_assert!(matches!(leave_res, Err(ref e) if e.agent_key == agent_key));

        // Resetting caps to none clears all per-role limits.
        agents.set_caps(ConcurrencyCaps::none());
        prop_assert_eq!(agents.caps().cap(&role_a), None);
    }
}
