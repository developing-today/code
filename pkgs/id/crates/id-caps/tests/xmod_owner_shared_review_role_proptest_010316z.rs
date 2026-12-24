//! Cross-module property-based tests for `owner_review`, `shared_review`,
//! and `role_config`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T01:03:16Z` (`2026-12-23T19:03:16-06:00`).
//!
//! Covers:
//! - `role_config::RoleRegistry` starter installation, `RoleDefinition::validate` and
//!   `lifetime_within_bounds` boundary invariants, and `grant` / `revoke` lifecycle conservation.
//! - `owner_review::short_key` canonical formatting and `ReviewQueue` fail-closed lookup/deny
//!   behavior on unknown request ids and empty expiry sweeps.
//! - `shared_review::SharedEditQueue` fail-closed deny/expire invariants, `SpendCharger` initial
//!   cursor invariants, and `requesting_agents` extraction.

use id_caps::agent_delegation::AgentId;
use id_caps::owner_review::{DEFAULT_REVIEW_TTL_SECS, ReviewQueue, short_key};
use id_caps::role_config::{RoleRegistry, starter_roles};
use id_caps::shared_review::{
    NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedEditQueue, SpendCharger, requesting_agents,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `short_key` is deterministic, non-empty, and purely lowercase ASCII hex.
    #[test]
    fn owner_review_short_key_is_deterministic_lowercase_hex(
        agent_key in prop::array::uniform32(any::<u8>()),
    ) {
        let a = short_key(&agent_key);
        let b = short_key(&agent_key);
        prop_assert_eq!(&a, &b);
        prop_assert!(!a.is_empty());
        prop_assert!(a.bytes().all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
    }

    /// Empty `ReviewQueue` and `SharedEditQueue` both fail closed on arbitrary unknown
    /// request IDs and return empty expiry vectors at any timestamp.
    #[test]
    fn review_queues_fail_closed_on_unknown_requests_and_empty_expiry(
        ttl_secs in 1u64..=86_400u64,
        request_id in any::<u64>(),
        now in 0u64..=1_000_000u64,
    ) {
        let mut owner_q = ReviewQueue::new(ttl_secs);
        prop_assert!(owner_q.pending().is_empty());
        prop_assert!(owner_q.request(request_id).is_none());
        prop_assert!(owner_q.resolutions().is_empty());
        prop_assert!(owner_q.expire(now).is_empty());
        prop_assert!(owner_q.deny(request_id, "owner", now).is_err());

        let mut shared_q = SharedEditQueue::new(ttl_secs);
        prop_assert!(shared_q.pending().is_empty());
        prop_assert!(shared_q.resolutions().is_empty());
        prop_assert!(shared_q.expire(now).is_empty());
        prop_assert!(shared_q.deny(request_id, "owner", now).is_err());
        prop_assert!(requesting_agents(shared_q.resolutions()).is_empty());
    }

    /// Every starter role in `role_config::starter_roles()` validates cleanly and
    /// `lifetime_within_bounds` matches `[lifetime_min_secs, lifetime_max_secs]`.
    #[test]
    fn role_config_starter_roles_validate_and_match_lifetime_bounds(
        probe_secs in 0u64..=10_000_000u64,
    ) {
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for role in &starters {
            prop_assert!(role.validate().is_ok());
            let expected = probe_secs >= role.lifetime_min_secs
                && probe_secs <= role.lifetime_max_secs;
            prop_assert_eq!(role.lifetime_within_bounds(probe_secs), expected);
        }
    }

    /// `RoleRegistry::grant` and `revoke` preserve active grant membership and append
    /// audit events monotonically for installed starter roles.
    #[test]
    fn role_registry_grant_and_revoke_lifecycle(
        agent_key in prop::array::uniform32(any::<u8>()),
        now in 1_000u64..=100_000u64,
    ) {
        let mut reg = RoleRegistry::new("world-review-test");
        prop_assert_eq!(reg.world(), "world-review-test");
        let installed = reg.install_starters("owner", now);
        prop_assert!(!installed.is_empty());

        let starters = starter_roles();
        let Some(first_role) = starters.first() else {
            prop_assert!(false, "starter_roles must be non-empty");
            return Ok(());
        };
        prop_assert!(reg.record(&first_role.name).is_some());

        let events_before = reg.events().len();
        let grant_res = reg.grant(&first_role.name, AgentId(agent_key), "owner", now + 1);
        prop_assert!(grant_res.decision.is_ok());
        prop_assert_eq!(reg.list_grants().len(), 1);
        prop_assert!(reg.events().len() > events_before);

        let revoke_res = reg.revoke(&first_role.name, AgentId(agent_key), "owner", now + 2);
        prop_assert!(revoke_res.decision.is_ok());
        prop_assert!(reg.list_grants().is_empty());
    }
}

#[test]
fn review_constants_and_spend_charger_defaults_are_well_formed() {
    assert!(DEFAULT_REVIEW_TTL_SECS > 0);
    assert!(!NOT_PERMITTED.is_empty());
    // A default surface act costs exactly one tool call.
    assert_eq!(SURFACE_ACT_CHARGE.frames, 0);
    assert_eq!(SURFACE_ACT_CHARGE.tool_calls, 1);
    assert_eq!(SURFACE_ACT_CHARGE.program_invocations, 0);
    let charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
}
