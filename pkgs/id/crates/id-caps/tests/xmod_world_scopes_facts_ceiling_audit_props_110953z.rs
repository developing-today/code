//! Cross-module property-based tests for `world_scopes`, `world_facts`,
//! and `ceiling_audit` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn test_platform() -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_purity() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn make_valid_facts(
    operator_seed: [u8; 32],
    world: String,
    ruleset: String,
    epoch: u64,
    policy: PersistencePolicy,
    issued_at: u64,
    expires_delta: Option<u64>,
    cap_mask: u8,
) -> (SigningKey, PlatformDeclaration, WorldFacts) {
    let key = SigningKey::from_bytes(&operator_seed);
    let platform = test_platform();
    let pool = ["chat.say", "records.read", "world.info"];
    let mut exercised = Vec::new();
    for (idx, name) in pool.iter().enumerate() {
        if (cap_mask & (1_u8 << idx)) != 0 {
            exercised.push((*name).to_string());
        }
    }
    if exercised.is_empty() {
        exercised.push("world.info".to_string());
    }
    let expires_at = expires_delta.map(|d| issued_at.saturating_add(d.max(1)));
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_string(),
        world,
        operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        ruleset,
        exercised_capabilities: exercised,
        persistence_policy: policy,
        platform_digest: platform.digest(),
        issued_at,
        expires_at,
    };
    (key, platform, facts)
}

proptest! {
    #[test]
    fn prop_world_scopes_lattice_attenuation_and_bits_roundtrip(
        raw_a in any::<u8>(),
        raw_b in any::<u8>(),
    ) {
        let recognized_mask = WorldScopes::all_recognized().bits();
        if (raw_a & !recognized_mask) != 0 {
            prop_assert!(WorldScopes::from_bits(raw_a).is_none());
        } else {
            let a = WorldScopes::from_bits(raw_a).expect("recognized bits parse");
            prop_assert_eq!(a.bits(), raw_a);
        }

        let a = WorldScopes::from_bits(raw_a & recognized_mask).expect("masked bits parse");
        let b = WorldScopes::from_bits(raw_b & recognized_mask).expect("masked bits parse");

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));

        // CHAT implies HISTORY and reads_chat.
        if a.contains(WorldScopes::CHAT) {
            prop_assert!(a.implied().contains(WorldScopes::HISTORY));
            prop_assert!(a.reads_chat());
        }

        // Attenuation requires DELEGATE on parent, JOIN on requested, and subset of implied.
        let att = a.attenuate(b);
        let expected = a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b);
        prop_assert_eq!(att.is_some(), expected);
        if let Some(granted) = att {
            prop_assert_eq!(granted, b);
        }
    }

    #[test]
    fn prop_world_facts_signed_wire_roundtrip_and_tamper_fails_closed(
        op_byte in 1_u8..=254_u8,
        world in "[a-z][a-z0-9-]{2,16}",
        ruleset in "[a-z][a-z0-9-]{2,12}",
        epoch in 2_u64..10_000_u64,
        policy in arb_policy(),
        issued_at in 1_700_000_000_u64..1_800_000_000_u64,
        expires_delta in prop::option::of(1_u64..86_400_u64),
        cap_mask in 1_u8..=7_u8,
        flip_idx in 0_usize..64_usize,
    ) {
        let (key, platform, facts) = make_valid_facts(
            [op_byte; 32],
            world,
            ruleset,
            epoch,
            policy,
            issued_at,
            expires_delta,
            cap_mask,
        );
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let signed = SignedWorldFacts::sign(facts, &key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire).expect("valid wire bytes decode");
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.facts.digest_bytes(), signed.facts.digest_bytes());
        prop_assert_eq!(decoded.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        // Non-forward epoch must be refused.
        let stale = decoded.verify_and_validate(&platform, Some(epoch));
        prop_assert!(matches!(stale, Err(WorldFactsRefusal::EpochNotForward { .. })), "expected Err");

        // Flipping any bit in the signature fails closed.
        let mut tampered = wire;
        tampered[flip_idx] ^= 0x01;
        let tampered_signed = SignedWorldFacts::from_bytes(&tampered).expect("header still parses");
        prop_assert!(tampered_signed.verify_signature().is_err());
    }

    #[test]
    fn prop_world_facts_rejects_expiry_and_unknown_or_mismatched_platform(
        issued_at in 1_700_000_100_u64..1_800_000_000_u64,
        back_offset in 0_u64..100_u64,
        bad_cap in "unknown\\.cap\\.[a-z]{3,8}",
    ) {
        let (_key, platform, mut facts) = make_valid_facts(
            [42_u8; 32],
            "audit-world".to_string(),
            "audit-facet".to_string(),
            5,
            PersistencePolicy::Ephemeral,
            issued_at,
            None,
            0b111,
        );

        // expires_at <= issued_at must fail with ExpiryNotAfterIssue.
        facts.expires_at = Some(issued_at - back_offset);
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        // Unknown capability must fail with UnknownCapability.
        facts.expires_at = None;
        facts.exercised_capabilities.push(bad_cap.clone());
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, None),
            Err(WorldFactsRefusal::UnknownCapability(bad_cap))
        );

        // Mismatched 64-hex platform digest must fail with PlatformDigestMismatch.
        facts.exercised_capabilities.pop();
        let flipped_char = if facts.platform_digest.starts_with('0') { '1' } else { '0' };
        let mut bad_digest = String::with_capacity(facts.platform_digest.len());
        bad_digest.push(flipped_char);
        bad_digest.push_str(&facts.platform_digest[1..]);
        facts.platform_digest = bad_digest;
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, None),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );
    }

    #[test]
    fn prop_ceiling_audit_purity_ceiling_monotone_and_fail_closed(
        p_low in arb_purity(),
        p_high in arb_purity(),
    ) {
        let (lo, hi) = if p_low <= p_high { (p_low, p_high) } else { (p_high, p_low) };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        // Relaxing the purity threshold never increases the number of purity findings.
        prop_assert!(audit_lo.purity_findings().count() >= audit_hi.purity_findings().count());
        prop_assert_eq!(
            audit_lo.effective_default_purity_level(),
            audit_hi.effective_default_purity_level()
        );

        // Unregistered / wildcard names always fail closed regardless of declared purity.
        let closed = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("<unknown>", hi), ("*", hi), ("RegistryProbe", hi)],
        );
        prop_assert_eq!(closed.len(), 3);
        for finding in &closed {
            prop_assert!(finding.is_purity_finding());
            prop_assert!(matches!(
                finding,
                CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }
            ), "expected PurityLevelExceedsDeclaration");
        }
    }

    #[test]
    fn prop_xmod_world_facts_caps_align_with_ceiling_audit_and_scopes(
        cap_mask in 1_u8..=7_u8,
        role_idx in 0_usize..WorldScopes::ROLES.len(),
    ) {
        let (key, platform, facts) = make_valid_facts(
            [19_u8; 32],
            "xmod-world".to_string(),
            "xmod-facet".to_string(),
            1,
            PersistencePolicy::ReplicatedDurable,
            1_700_000_200,
            Some(3_600),
            cap_mask,
        );
        let signed = SignedWorldFacts::sign(facts, &key);
        prop_assert_eq!(signed.verify_and_validate(&platform, None), Ok(()));

        let audit = audit_default_registry();
        prop_assert!(!audit.entries.is_empty());

        for cap in &signed.facts.exercised_capabilities {
            prop_assert!(CATALOG.contains(&cap.as_str()));
            // Guest scope (JOIN | CHAT | INPUT) must allow all three standard world effects.
            prop_assert!(WorldScopes::GUEST.allows_effect(cap));
        }

        let role_name = WorldScopes::ROLES[role_idx];
        let role_scopes = WorldScopes::from_role(role_name).expect("named role parses");
        prop_assert_eq!(WorldScopes::from_bits(role_scopes.bits()), Some(role_scopes));
    }
}
