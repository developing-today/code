//! Cross-module property-based tests for `world_agents` and `world_powers`.
//!
//! Covers `WorldPowers` bitmask algebra, wire-name round-trips, legacy
//! `WorldScopes` implication and effective union, muted-tag routing,
//! `ConcurrencyCaps` / `WorldAgents` empty-state invariants, and `PresenceEvent`
//! JSON round-trips (`Refs #4403`, `Refs #25105`).

use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN_REFUSED, JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid WorldPowers mask", WorldPowers::from_bits)
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid WorldScopes mask", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn world_powers_bitmask_algebra_and_name_round_trips(
        raw_bits in any::<u16>(),
        a in arb_powers(),
        b in arb_powers(),
    ) {
        let recognized_mask = WorldPowers::all_recognized().bits();
        let parsed = WorldPowers::from_bits(raw_bits);
        prop_assert_eq!(parsed.is_some(), (raw_bits & !recognized_mask) == 0);
        if let Some(p) = parsed {
            prop_assert_eq!(p.bits(), raw_bits);
            prop_assert_eq!(p.is_empty(), raw_bits == 0);
            prop_assert_eq!(p.count(), raw_bits.count_ones());
        }

        // Wire-name round-trip.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(names.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(names), Some(a));
        prop_assert_eq!(WorldPowers::from_name("definitely_unknown_power"), None);

        // Set-algebra laws.
        let u = a.union(b);
        let inter = a.intersect(b);
        let diff = a.difference(b);
        prop_assert!(u.contains(a));
        prop_assert!(u.contains(b));
        prop_assert!(a.contains(inter));
        prop_assert!(b.contains(inter));
        prop_assert!(a.contains(diff));
        prop_assert!(diff.intersect(b).is_empty());
        prop_assert_eq!(diff.union(inter), a);
    }

    #[test]
    fn world_powers_implied_by_scopes_effective_and_tag_routing(
        scopes in arb_scopes(),
        granted in arb_powers(),
        tag in "[a-z_]{1,16}",
    ) {
        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
        let mod_powers = WorldPowers::REVOKE.union(WorldPowers::BOOT).union(WorldPowers::MUTE);
        prop_assert_eq!(implied.contains(mod_powers), scopes.is_moderator());

        let eff = WorldPowers::effective(scopes, granted);
        prop_assert_eq!(eff, implied.union(granted));
        prop_assert!(eff.contains(granted));
        prop_assert!(eff.contains(implied));

        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn concurrency_caps_and_world_agents_empty_state_invariants(
        world_id in "[a-z0-9_-]{1,16}",
        role_a in "[a-z]{2,10}",
        cap_a in 0u32..100,
        cap_b in 0u32..100,
        agent_byte in any::<u8>(),
        now in 0u64..100_000,
    ) {
        let caps = ConcurrencyCaps::none().with(role_a.clone(), cap_a);
        prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
        prop_assert_eq!(caps.cap("unconfigured_role_zzz"), None);

        let mut agents = WorldAgents::new(world_id.clone(), caps);
        prop_assert_eq!(agents.world(), world_id.as_str());
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_a));
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());

        let agent_key = [agent_byte; 32];
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert_eq!(agents.spend(&agent_key, now), None);

        let mut store = QuotaLedgerStore::new();
        prop_assert_eq!(
            agents.leave(&agent_key, &mut store, now),
            Err(NotPresent { agent_key })
        );

        let updated_caps = ConcurrencyCaps::none().with(role_a.clone(), cap_b);
        agents.set_caps(updated_caps);
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_b));
    }

    #[test]
    fn presence_event_and_join_refusal_serde_round_trip(
        seq in any::<u64>(),
        agent_byte in any::<u8>(),
        cap in 0u32..500,
        at in any::<u64>(),
        variant in 0u8..5,
    ) {
        let refusal = match variant {
            0 => JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            },
            1 => JoinRefusal::OutsideCeiling,
            2 => JoinRefusal::AlreadyPresent,
            3 => JoinRefusal::RoleAtCap {
                role: "builder".to_owned(),
                cap,
            },
            _ => JoinRefusal::LedgerCheckedOut,
        };
        let event = PresenceEvent {
            seq,
            kind: EVENT_AGENT_JOIN_REFUSED.to_owned(),
            world: "world-main".to_owned(),
            agent_key: [agent_byte; 32],
            agent_label: "bot-1".to_owned(),
            owner: "owner-1".to_owned(),
            role: "builder".to_owned(),
            refusal: Some(refusal),
            at,
        };
        let Ok(encoded) = serde_json::to_string(&event) else {
            return Err(TestCaseError::fail("PresenceEvent must serialize"));
        };
        prop_assert!(encoded.contains("\"reason\":"));
        let Ok(decoded) = serde_json::from_str::<PresenceEvent>(&encoded) else {
            return Err(TestCaseError::fail("PresenceEvent must deserialize"));
        };
        prop_assert_eq!(decoded, event);
    }
}
