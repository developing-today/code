//! Property-based tests for `storage_needs` and `world_agents` (Run 004538z).
//!
//! Static-audit verified; covers `NeedKind`/`JournalOrdering` parse round-trips,
//! durability predicates, `storage_needs_from_app_toml` empty/location-field rules,
//! `ConcurrencyCaps` builder semantics, and `WorldAgents` initial/leave invariants.

use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, NeedKind, storage_needs_from_app_toml,
};
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn storage_needs_kind_and_ordering_roundtrip(
        kind_idx in 0usize..NeedKind::ALL.len(),
        ord_idx in 0usize..JournalOrdering::ALL.len(),
        unknown in "[a-z]{12,18}",
    ) {
        let kind = NeedKind::ALL[kind_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(
            kind.is_durable(),
            kind != NeedKind::EphemeralSessionScratch
        );
        prop_assert_eq!(NeedKind::parse(&unknown), None);

        let ord = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        prop_assert_eq!(JournalOrdering::parse(&unknown), None);
    }

    #[test]
    fn storage_needs_empty_manifest_and_location_field_rejection(
        app_name in "[a-z][a-z0-9_-]{2,12}",
        loc_idx in 0usize..LOCATION_FIELDS.len(),
    ) {
        let minimal = format!("name = \"{app_name}\"\n");
        match storage_needs_from_app_toml(&minimal) {
            Ok(needs) => {
                prop_assert!(needs.is_empty());
                prop_assert!(needs.is_ephemeral_only());
                prop_assert_eq!(needs.required().count(), 0);
            }
            Err(err) => {
                prop_assert!(false, "expected minimal app.toml to parse, got: {}", err);
            }
        }

        let forbidden = LOCATION_FIELDS[loc_idx];
        let leaking = format!(
            "name = \"{app_name}\"\n\n[storage.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n{forbidden} = \"/tmp/leak\"\n"
        );
        prop_assert!(storage_needs_from_app_toml(&leaking).is_err());
    }

    #[test]
    fn world_agents_concurrency_caps_and_initial_state(
        world_name in "[a-z][a-z0-9.-]{2,12}",
        role_a in "[a-z]{3,8}",
        role_b in "[a-z]{3,8}",
        cap_a in 0u32..500u32,
        cap_b in 0u32..500u32,
        agent_byte in any::<u8>(),
    ) {
        let empty_caps = ConcurrencyCaps::none();
        prop_assert_eq!(empty_caps.cap(&role_a), None);

        let caps = ConcurrencyCaps::none()
            .with(role_a.clone(), cap_a)
            .with(role_b.clone(), cap_b);
        if role_a == role_b {
            prop_assert_eq!(caps.cap(&role_a), Some(cap_b));
        } else {
            prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
            prop_assert_eq!(caps.cap(&role_b), Some(cap_b));
        }

        let mut agents = WorldAgents::new(world_name.clone(), caps);
        prop_assert_eq!(agents.world(), world_name.as_str());
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());

        let agent = [agent_byte; 32];
        prop_assert!(agents.session(&agent).is_none());
        prop_assert!(agents.spend(&agent, 1_000).is_none());
        prop_assert!(agents.leave(&agent, 1_000).is_err());

        let updated = ConcurrencyCaps::none().with(role_a.clone(), cap_a.saturating_add(1));
        agents.set_caps(updated);
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_a.saturating_add(1)));
    }
}
