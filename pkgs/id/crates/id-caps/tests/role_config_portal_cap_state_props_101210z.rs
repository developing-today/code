#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `role_config`, `portal`, and `cap_state`
//! (`id-caps` audit batch `20261223-101210z`, Refs #4403, Refs #25105).

use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateEvent,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrants,
    PortalRateWindow, audit_for_send, check_portal_message,
};
use id_caps::role_config::{ROLE_CONFIG_SCHEMA_VERSION, RoleRegistry, starter_roles};
use proptest::prelude::*;

proptest! {
    #[test]
    fn role_config_starters_validate_and_install_cleanly(
        world in "[a-z][a-z0-9_-]{1,18}",
        actor in "[a-z][a-z0-9_-]{1,14}",
        now in 1u64..1_000_000u64,
    ) {
        prop_assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for def in &starters {
            prop_assert!(def.validate().is_ok());
        }

        let mut reg = RoleRegistry::new(world.clone());
        prop_assert_eq!(reg.world(), world.as_str());
        let outcomes = reg.install_starters(&actor, now);
        prop_assert_eq!(outcomes.len(), starters.len());
        prop_assert_eq!(reg.records().len(), starters.len());
        prop_assert_eq!(reg.events().len(), starters.len());
    }

    #[test]
    fn portal_grants_rate_window_and_message_bounds(
        peer in "[a-z][a-z0-9_-]{1,18}",
        from_world in "[a-z][a-z0-9_-]{1,16}",
        extra_bytes in 1usize..512usize,
        t0 in 1_000u64..100_000u64,
    ) {
        let mut grants = PortalGrants::new();
        prop_assert!(!grants.allows(&peer));
        grants.grant(&peer);
        prop_assert!(grants.allows(&peer));
        let mut receiver_grants = PortalGrants::new();
        receiver_grants.grant(&from_world);
        prop_assert!(check_portal_message(&grants, &receiver_grants, &from_world, &peer, MAX_PORTAL_MESSAGE_BYTES).is_ok());
        prop_assert!(
            check_portal_message(&grants, &receiver_grants, &from_world, &peer, MAX_PORTAL_MESSAGE_BYTES + extra_bytes).is_err()
        );
        prop_assert!(grants.revoke(&peer));
        prop_assert!(!grants.allows(&peer));
        prop_assert!(check_portal_message(&grants, &receiver_grants, &from_world, &peer, 1).is_err());

        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(t0).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert!(window.admit(t0).is_err());
        prop_assert!(window.admit(t0 + PORTAL_RATE_WINDOW_MS).is_ok());

        let audit = audit_for_send(&from_world, &peer, 64);
        prop_assert_eq!(audit.parameters["bytes"].clone(), serde_json::json!(64));
    }

    #[test]
    fn cap_state_json_rejects_malformed_inputs_and_preserves_constants(
        junk in "[a-z0-9 _-]{0,32}",
    ) {
        prop_assert_eq!(CAP_STATE_KIND, "cap_state");
        prop_assert_eq!(CAP_STATE_VERSION, 1);
        prop_assert_eq!(CAP_STATE_PARTICIPANT, 0);
        prop_assert!(CapStateEvent::from_json(&junk).is_err());
    }
}
