//! Cross-module property-based tests for `world_facts` and `governance`.
//!
//! Producer run: 2026-12-26T15:02:27Z (2026-12-26T09:02:27-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T15:02:27Z|2026-12-26T09:02:27-06:00
//! Refs #4403, Refs #25105

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::governance::GovernanceScopes;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use proptest::prelude::*;

fn arb_persistence_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_valid_scope_bits() -> impl Strategy<Value = u16> {
    0u16..=GovernanceScopes::all_recognized().bits()
}

proptest! {
    #[test]
    fn world_facts_canonical_bytes_and_signed_envelope_roundtrip(
        key_seed in any::<[u8; 32]>(),
        world in "[a-z][a-z0-9_-]{1,20}",
        ruleset in "[a-z][a-z0-9_-]{1,16}",
        epoch in 1u64..100_000u64,
        issued_at in 1_000_000u64..2_000_000_000u64,
        ttl in proptest::option::of(1u64..86_400u64),
        policy in arb_persistence_policy(),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let key = SigningKey::from_bytes(&key_seed);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned(), "world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: "a".repeat(64),
            issued_at,
            expires_at: ttl.map(|d| issued_at.saturating_add(d)),
        };

        let canon = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&canon);
        prop_assert_eq!(decoded, Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);

        let signed = SignedWorldFacts::sign(facts, &key);
        prop_assert!(signed.verify_signature().is_ok());

        let wire = signed.to_bytes();
        let parsed = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(parsed.as_ref(), Ok(&signed));
        if let Ok(ok_signed) = parsed {
            prop_assert!(ok_signed.verify_signature().is_ok());
        }

        // Flipping any signature byte must fail signature verification.
        let mut tampered = wire;
        tampered[flip_idx] ^= flip_mask;
        if let Ok(bad_signed) = SignedWorldFacts::from_bytes(&tampered) {
            prop_assert!(bad_signed.verify_signature().is_err());
        }
    }

    #[test]
    fn governance_scopes_bits_lattice_and_attenuation_invariants(
        a_bits in arb_valid_scope_bits(),
        b_bits in arb_valid_scope_bits(),
        high_bit in 9u16..16u16,
    ) {
        let a_opt = GovernanceScopes::from_bits(a_bits);
        let b_opt = GovernanceScopes::from_bits(b_bits);
        prop_assert!(a_opt.is_some());
        prop_assert!(b_opt.is_some());

        // Any unrecognized high bit must fail closed.
        let invalid_bits = a_bits | (1u16 << high_bit);
        prop_assert_eq!(GovernanceScopes::from_bits(invalid_bits), None);

        if let (Some(a), Some(b)) = (a_opt, b_opt) {
            prop_assert_eq!(a.bits(), a_bits);
            prop_assert_eq!(a.implied(), a);
            prop_assert_eq!(a.union(b), b.union(a));
            prop_assert_eq!(a.intersect(b), b.intersect(a));
            prop_assert!(a.union(b).contains(a));
            prop_assert!(a.union(b).contains(b));
            prop_assert!(a.contains(a.intersect(b)));

            // Attenuation requires DELEGATE and requested subset, never manufacturing SUCCEED.
            let att = a.attenuate(b);
            if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
                prop_assert_eq!(att, Some(b));
            } else {
                prop_assert_eq!(att, None);
            }
            if !a.is_successor() {
                prop_assert_eq!(a.attenuate(GovernanceScopes::SUCCEED), None);
            }
        }
    }

    #[test]
    fn governance_roles_and_wire_names_reject_unknowns(
        bad_name in "[a-z_]{1,12}".prop_filter(
            "must not be a recognized scope name",
            |s| !matches!(
                s.as_str(),
                "flag"
                    | "hide"
                    | "close_report"
                    | "decide_appeal"
                    | "revoke"
                    | "admit"
                    | "expel"
                    | "succeed"
                    | "delegate"
            ),
        ),
    ) {
        prop_assert_eq!(GovernanceScopes::from_role("moderator"), Some(GovernanceScopes::MODERATION));
        prop_assert!(!GovernanceScopes::MODERATION.is_successor());
        prop_assert!(GovernanceScopes::MODERATION.is_moderator());
        prop_assert_eq!(GovernanceScopes::from_names(["flag", bad_name.as_str()]), None);
    }
}
