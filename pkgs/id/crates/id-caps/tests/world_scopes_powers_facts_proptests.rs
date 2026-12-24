//! Cross-module property-based tests for `world_scopes`, `world_powers`, and `world_facts`.
//!
//! Covers:
//! - `WorldScopes` bitmask round-trips, `CHAT => HISTORY` implication idempotency,
//!   delegation attenuation monotonicity, role/wire-name parsing, and `allows_effect`
//!   monotonicity against `PROVIDER_REGISTRY`.
//! - `WorldPowers` bitmask and wire-name round-trips, `implied_by`/`effective` monotonicity
//!   across `WorldScopes`, and `power_to_change_tag` separation for `MUTED_TAG`.
//! - `WorldFacts` and `SignedWorldFacts` canonical byte round-trips, Ed25519 signature
//!   verification and tamper rejection, and `validate_world_facts` admission invariants
//!   (forward-only epoch, expiry after issue, platform digest citation, and exercised ⊆ offered).

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::world_caps::CATALOG;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid scope bits", WorldScopes::from_bits)
}

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid power bits", WorldPowers::from_bits)
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn make_platform(key_bytes: [u8; 32], offered: Vec<String>) -> PlatformDeclaration {
    let signing_key = SigningKey::from_bytes(&key_bytes);
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "test-platform".to_owned(),
        identity: ProviderIdentity::from_verifying_key(&signing_key.verifying_key()),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["gateway".to_owned()],
        offered_capabilities: offered,
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

proptest! {
    #[test]
    fn world_scopes_algebra_and_implication_laws(a in arb_scopes(), b in arb_scopes()) {
        // Round-trip through raw bits.
        prop_assert_eq!(WorldScopes::from_bits(a.bits()), Some(a));
        // Unrecognized high bit is always rejected.
        prop_assert_eq!(WorldScopes::from_bits(a.bits() | 0b1000_0000), None);

        // Union and intersection lattice laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));

        // Implication idempotency and CHAT => HISTORY.
        let imp = a.implied();
        prop_assert_eq!(imp.implied(), imp);
        prop_assert!(imp.contains(a));
        if a.contains(WorldScopes::CHAT) {
            prop_assert!(imp.contains(WorldScopes::HISTORY));
            prop_assert!(a.reads_chat());
        }
        prop_assert_eq!(
            a.reads_chat(),
            a.contains(WorldScopes::CHAT) || a.contains(WorldScopes::HISTORY)
        );
    }

    #[test]
    fn world_scopes_attenuation_enforces_delegate_join_and_subset(
        granter in arb_scopes(),
        requested in arb_scopes(),
    ) {
        let attenuated = granter.attenuate(requested);
        let expected_ok = granter.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && granter.implied().contains(requested);
        prop_assert_eq!(attenuated.is_some(), expected_ok);
        if let Some(granted) = attenuated {
            prop_assert_eq!(granted, requested);
            prop_assert!(granter.implied().contains(granted));
            // Union of granter with any other scope preserves attenuation eligibility.
            prop_assert!(granter.union(WorldScopes::INPUT).attenuate(requested).is_some());
        }
    }

    #[test]
    fn world_scopes_allows_effect_is_monotonic(
        a in arb_scopes(),
        b in arb_scopes(),
        cap_idx in 0usize..CATALOG.len(),
    ) {
        let cap = CATALOG[cap_idx];
        let joined = a.union(b);
        if a.allows_effect(cap) {
            prop_assert!(joined.allows_effect(cap));
        }
        if !a.contains(WorldScopes::JOIN) && !a.reads_chat() {
            prop_assert!(!a.allows_effect(cap));
        }
    }

    #[test]
    fn world_powers_roundtrip_and_scope_implication_monotonicity(
        scopes_a in arb_scopes(),
        scopes_b in arb_scopes(),
        powers_a in arb_powers(),
        powers_b in arb_powers(),
    ) {
        prop_assert_eq!(WorldPowers::from_bits(powers_a.bits()), Some(powers_a));
        prop_assert_eq!(WorldPowers::from_bits(powers_a.bits() | (1u16 << 9)), None);
        prop_assert_eq!(powers_a.is_empty(), powers_a == WorldPowers::EMPTY);

        // Wire names round-trip cleanly.
        let names: Vec<&str> = powers_a.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(powers_a));
        prop_assert_eq!(WorldPowers::from_names(["nonexistent_power"]), None);

        // Implied powers are monotonic with scope union.
        let imp_a = WorldPowers::implied_by(scopes_a);
        let imp_ab = WorldPowers::implied_by(scopes_a.union(scopes_b));
        prop_assert!(imp_ab.contains(imp_a));
        prop_assert_eq!(imp_a.contains(WorldPowers::INSTALL), scopes_a.is_builder());
        prop_assert_eq!(imp_a.contains(WorldPowers::REVOKE), scopes_a.is_moderator());
        prop_assert_eq!(imp_a.contains(WorldPowers::BOOT), scopes_a.is_moderator());
        prop_assert_eq!(imp_a.contains(WorldPowers::MUTE), scopes_a.is_moderator());

        // Effective powers equal implied_by(scopes) ∪ granted and are monotonic.
        let eff = WorldPowers::effective(scopes_a, powers_a);
        prop_assert_eq!(eff, imp_a.union(powers_a));
        prop_assert!(WorldPowers::effective(scopes_a.union(scopes_b), powers_a.union(powers_b)).contains(eff));
    }

    #[test]
    fn world_powers_tag_gate_isolates_muted_tag(tag in "[a-z0-9_-]{0,20}") {
        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }

    #[test]
    fn world_facts_signed_roundtrip_and_tamper_detection(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world in arb_ident(),
        ruleset in arb_ident(),
        epoch in 1u64..10_000,
        issued_at in 1_000u64..1_000_000,
        ttl in 1u64..100_000,
        policy in arb_policy(),
        cap_idx in 0usize..CATALOG.len(),
        flip_idx in 0usize..64,
    ) {
        let cap = CATALOG[cap_idx].to_owned();
        let platform = make_platform(plat_seed, vec![cap.clone()]);
        let op_key = SigningKey::from_bytes(&op_seed);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec![cap],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        // Canonical bytes round-trip and digest determinism.
        let canonical = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&canonical);
        prop_assert_eq!(decoded, Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        // Signed wire round-trip and full admission check.
        let signed = SignedWorldFacts::sign(facts.clone(), &op_key);
        let wire = signed.to_bytes();
        let decoded_signed = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded_signed, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        // Non-advancing epoch must be refused.
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Flipping any byte in the 64-byte signature fails verification.
        let mut tampered = signed;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }

    #[test]
    fn world_facts_validation_refuses_unoffered_and_bad_expiry(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world in arb_ident(),
        ruleset in arb_ident(),
        issued_at in 100u64..1_000_000,
    ) {
        // Pick two distinct catalog entries.
        prop_assume!(CATALOG.len() >= 2);
        let offered_cap = CATALOG[0].to_owned();
        let unoffered_cap = CATALOG[1].to_owned();
        let platform = make_platform(plat_seed, vec![offered_cap.clone()]);
        let op_key = SigningKey::from_bytes(&op_seed);

        let unoffered_facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.clone(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch: 2,
            ruleset: ruleset.clone(),
            exercised_capabilities: vec![unoffered_cap.clone()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: None,
        };
        prop_assert_eq!(
            validate_world_facts(&unoffered_facts, &platform, None),
            Err(WorldFactsRefusal::CapabilityNotOffered(unoffered_cap))
        );

        let bad_expiry = WorldFacts {
            exercised_capabilities: vec![offered_cap],
            expires_at: Some(issued_at),
            ..unoffered_facts
        };
        prop_assert_eq!(
            validate_world_facts(&bad_expiry, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );
    }
}

#[test]
fn world_scopes_all_roles_parse_and_include_join() {
    for role in WorldScopes::ROLES {
        let Some(scopes) = WorldScopes::from_role(role) else {
            assert!(false, "declared role {role} must parse");
            return;
        };
        assert!(scopes.contains(WorldScopes::JOIN));
    }
    assert_eq!(WorldScopes::from_role("unknown-role"), None);
}
