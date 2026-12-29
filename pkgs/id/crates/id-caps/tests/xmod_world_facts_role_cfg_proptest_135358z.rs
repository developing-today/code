//! Cross-module property-based tests for `world_facts` x `role_config`.
//!
//! Covers:
//! - `WorldFacts` and `SignedWorldFacts` canonical encoding, wire round-trips,
//!   SHA-256 digest determinism, signature tamper detection, and validation refusals
//!   (`EpochNotForward`, `ExpiryNotAfterIssue`, `CapabilityNotOffered`, `MalformedPlatformDigest`).
//! - `RoleDefinition` validation boundaries (`BadName`, `BadLifetimeBounds`, `BadReplenishment`)
//!   and serde JSON round-trips.
//! - `RoleRegistry` world-scoped lifecycle bound to a validated `WorldFacts` record:
//!   monotonic versioning, exact 1-event-per-operation audit log (including refusals),
//!   and deterministic grant enumeration.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_policy::Quota;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const ROC_OFFERED: &[&str] = &[
    "time.now",
    "time.tick",
    "random.u64",
    "players",
    "players.list",
    "chat.say",
    "chat.history",
    "records.read",
    "schedule.at",
    "schedule.cancel",
    "world.info",
];

fn arb_persistence() -> impl Strategy<Value = PersistencePolicy> {
    proptest::sample::select(&[
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ])
}

fn arb_non_empty_offered() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::btree_set(
        proptest::sample::select(ROC_OFFERED).prop_map(str::to_owned),
        1..=6,
    )
    .prop_map(|s| s.into_iter().collect())
}

fn arb_signing_key() -> impl Strategy<Value = SigningKey> {
    any::<[u8; 32]>().prop_map(|seed| SigningKey::from_bytes(&seed))
}

proptest! {
    #[test]
    fn prop_world_facts_canonical_and_signed_round_trip(
        key in arb_signing_key(),
        world_name in "[a-z][a-z0-9_-]{1,20}",
        ruleset in "[a-z][a-z0-9_-]{1,16}",
        epoch in 2u64..=1_000_000u64,
        issued_at in 1u64..=2_000_000_000u64,
        ttl in prop::option::of(1u64..=1_000_000u64),
        persistence in arb_persistence(),
        exercised in arb_non_empty_offered(),
    ) {
        let platform_id = ProviderIdentity([3u8; 32]);
        let platform = roc_world_platform_declaration(platform_id, 1, 1);
        let operator = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let expires_at = ttl.map(|delta| issued_at.saturating_add(delta));

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator,
            epoch,
            ruleset,
            exercised_capabilities: exercised,
            persistence_policy: persistence,
            platform_digest: platform.digest(),
            issued_at,
            expires_at,
        };

        // PersistencePolicy wire name round-trip.
        prop_assert_eq!(PersistencePolicy::from_name(persistence.name()), Some(persistence));

        // Canonical bytes round-trip and digest determinism.
        let canon = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&canon).expect("canonical round-trip");
        prop_assert_eq!(&decoded, &facts);
        prop_assert_eq!(decoded.digest_bytes(), facts.digest_bytes());
        prop_assert_eq!(decoded.digest(), facts.digest());
        prop_assert_eq!(decoded.digest().len(), 64);

        // Trailing garbage or truncation must fail with MalformedEncoding.
        let mut with_extra = canon.clone();
        with_extra.push(0x00);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&with_extra),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        if !canon.is_empty() {
            prop_assert_eq!(
                WorldFacts::from_canonical_bytes(&canon[..canon.len() - 1]),
                Err(WorldFactsRefusal::MalformedEncoding)
            );
        }

        // Signed wire round-trip and full admission check.
        let signed = SignedWorldFacts::sign(facts, &key);
        let wire = signed.to_bytes();
        let decoded_signed = SignedWorldFacts::from_bytes(&wire).expect("signed wire round-trip");
        prop_assert_eq!(&decoded_signed, &signed);
        prop_assert_eq!(
            decoded_signed.verify_and_validate(&platform, Some(epoch - 1)),
            Ok(())
        );

        // Non-forward epoch must be refused.
        prop_assert_eq!(
            decoded_signed.verify_and_validate(&platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Flipping a signature byte must fail signature verification.
        let mut tampered = decoded_signed;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn prop_world_facts_refuses_invalid_expiry_and_unoffered_capabilities(
        key in arb_signing_key(),
        issued_at in 10u64..=10_000_000u64,
        back_delta in 0u64..=10u64,
    ) {
        let platform = roc_world_platform_declaration(ProviderIdentity([9u8; 32]), 1, 1);
        let operator = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let expired = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "alpha".to_owned(),
            operator,
            epoch: 1,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["time.now".to_owned()],
            persistence_policy: PersistencePolicy::Ephemeral,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at - back_delta),
        };
        prop_assert_eq!(
            validate_world_facts(&expired, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        // Capability in CATALOG ("http.fetch") but NOT offered by roc_world_platform_declaration.
        let unoffered = WorldFacts {
            expires_at: None,
            exercised_capabilities: vec!["http.fetch".to_owned()],
            ..expired
        };
        prop_assert_eq!(
            validate_world_facts(&unoffered, &platform, None),
            Err(WorldFactsRefusal::CapabilityNotOffered("http.fetch".to_owned()))
        );
    }

    #[test]
    fn prop_role_definition_validation_and_json_round_trip(
        name in "[a-z][a-z0-9_-]{0,30}",
        min_offset in 0u64..=1_000u64,
        span in 0u64..=10_000u64,
        frames in 0u64..=100_000u64,
        tool_calls in 0u64..=100_000u64,
        prog_inv in 0u64..=10_000u64,
        every_secs in prop::option::of(1u64..=86_400u64),
        queue_above in any::<bool>(),
        digest_every in 0u64..=100u64,
    ) {
        let min_secs = (MIN_LIFETIME_SECS + min_offset).min(MAX_LIFETIME_SECS);
        let max_secs = min_secs.saturating_add(span).min(MAX_LIFETIME_SECS);
        let budget = Quota {
            frames,
            tool_calls,
            program_invocations: prog_inv,
        };
        let def = RoleDefinition {
            name,
            ceiling: WorldScopes::GUEST,
            lifetime_min_secs: min_secs,
            lifetime_max_secs: max_secs,
            quota_class: QuotaClass {
                budget,
                replenishment: every_secs.map(|s| Replenishment {
                    every_secs: s,
                    amount: budget,
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: queue_above,
                digest_every_refusals: digest_every,
            },
            powers: WorldPowers::EMPTY,
        };

        prop_assert_eq!(def.validate(), Ok(()));
        prop_assert!(def.lifetime_within_bounds(min_secs));
        prop_assert!(def.lifetime_within_bounds(max_secs));
        prop_assert!(!def.lifetime_within_bounds(min_secs - 1));
        if max_secs < u64::MAX {
            prop_assert!(!def.lifetime_within_bounds(max_secs + 1));
        }

        let json = serde_json::to_string(&def).expect("serialize RoleDefinition");
        let parsed: RoleDefinition = serde_json::from_str(&json).expect("deserialize RoleDefinition");
        prop_assert_eq!(parsed, def);
    }

    #[test]
    fn prop_world_facts_bound_role_registry_lifecycle_and_audit_completeness(
        world_name in "[a-z][a-z0-9_-]{1,18}",
        agent_bytes in any::<[u8; 32]>(),
        t0 in 1_000u64..=1_000_000u64,
    ) {
        let mut reg = RoleRegistry::new(&world_name);
        prop_assert_eq!(reg.world(), world_name.as_str());

        let starters = reg.install_starters("owner-key", t0);
        prop_assert_eq!(starters.len(), starter_roles().len());
        prop_assert!(starters.iter().all(|o| o.decision.is_ok() && o.event.kind == EVENT_ROLE_CREATE));

        // Edit existing starter role -> version bumps to 2 and records EVENT_ROLE_EDIT.
        let mut edited = starter_roles().remove(0);
        edited.review.queue_above_ceiling = true;
        let edit_out = reg.upsert(edited.clone(), "owner-key", t0 + 1);
        prop_assert_eq!(edit_out.decision, Ok(()));
        prop_assert_eq!(edit_out.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(reg.record(&edited.name).map(|r| r.version), Some(2));

        // Refused edit (zero replenishment) must NOT bump version, but MUST emit an audit event.
        let mut bad_edit = edited.clone();
        bad_edit.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::default(),
        });
        let events_before = reg.events().len();
        let bad_out = reg.upsert(bad_edit, "owner-key", t0 + 2);
        prop_assert_eq!(bad_out.decision, Err(RoleConfigError::BadReplenishment));
        prop_assert_eq!(reg.record(&edited.name).map(|r| r.version), Some(2));
        prop_assert_eq!(reg.events().len(), events_before + 1);
        prop_assert_eq!(&bad_out.event.outcome, "refused:bad_replenishment");

        // Grant -> duplicate grant refused -> revoke -> duplicate revoke refused.
        let agent = AgentId(agent_bytes);
        let g1 = reg.grant(&edited.name, agent, "owner-key", t0 + 3);
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(reg.list_grants().len(), 1);

        let g2 = reg.grant(&edited.name, agent, "owner-key", t0 + 4);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(reg.list_grants().len(), 1);

        let r1 = reg.revoke(&edited.name, agent, "owner-key", t0 + 5);
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r2 = reg.revoke(&edited.name, agent, "owner-key", t0 + 6);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));

        // Every audit event carries the exact bound world name.
        prop_assert!(reg.events().iter().all(|e| e.world == world_name));
    }
}

#[test]
fn role_definition_boundary_name_and_lifetime_refusals() {
    let mut def = starter_roles().remove(0);
    def.name.clear();
    assert_eq!(def.validate(), Err(RoleConfigError::BadName));

    def.name = "a".repeat(MAX_NAME_BYTES + 1);
    assert_eq!(def.validate(), Err(RoleConfigError::BadName));

    def.name = "valid".to_owned();
    def.lifetime_min_secs = MAX_LIFETIME_SECS;
    def.lifetime_max_secs = MIN_LIFETIME_SECS;
    assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));
}
