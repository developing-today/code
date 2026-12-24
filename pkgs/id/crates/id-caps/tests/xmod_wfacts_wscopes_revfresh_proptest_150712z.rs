//! Cross-module property-based tests for `world_facts`, `world_scopes`,
//! and `revocation_freshness` (`20261224-150712z`, Refs #4403, Refs #25105).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::revocation_freshness::{
    FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts, PolicyPosition,
    decide,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use id_caps::world_scopes::WorldScopes;
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel_frontier(rev_seq: u64, role_seq: u64) -> Frontier {
    Frontier::from_inputs(vec![
        (
            InputId::new("revocations"),
            InputFrontier::relation(rev_seq),
        ),
        (InputId::new("roles"), InputFrontier::relation(role_seq)),
    ])
}

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_world_facts_canonical_roundtrip_signing_and_epoch_monotonicity(
        seed in 1u8..=250u8,
        epoch in 1u64..10_000u64,
        issued_at in 1_600_000_000u64..1_800_000_000u64,
        ttl in 1u64..86_400u64,
        policy_idx in 0usize..3usize,
    ) {
        let policies = [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ];
        let policy = policies[policy_idx];
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let key = key_from_seed(seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let platform = roc_world_platform_declaration(identity.clone(), 1, issued_at);
        let cap = platform.offered_capabilities[0].clone();

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: format!("world-{seed}"),
            operator: identity,
            epoch,
            ruleset: "ruleset-v1".to_owned(),
            exercised_capabilities: vec![cap],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        let canon = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&canon);
        prop_assert_eq!(decoded.as_ref().ok(), Some(&facts));
        if let Ok(restored_facts) = decoded {
            prop_assert_eq!(restored_facts.digest(), facts.digest());
            prop_assert_eq!(restored_facts.digest_bytes(), facts.digest_bytes());
        }

        let signed = SignedWorldFacts::sign(facts.clone(), &key);
        let wire = signed.to_bytes();
        let restored = SignedWorldFacts::from_bytes(&wire);
        prop_assert!(restored.is_ok());
        if let Ok(mut check) = restored {
            prop_assert!(check.verify_signature().is_ok());
            prop_assert!(check.verify_and_validate(&platform, Some(epoch - 1)).is_ok());
            prop_assert_eq!(
                check.verify_and_validate(&platform, Some(epoch)),
                Err(WorldFactsRefusal::EpochNotForward {
                    previous: epoch,
                    offered: epoch,
                })
            );

            // Tampering with the signature fails verification.
            check.signature[0] ^= 0x5a;
            prop_assert_eq!(check.verify_signature(), Err(WorldFactsRefusal::BadSignature));
        }

        // Expiry at or before issued_at is refused.
        let mut expired = facts;
        expired.expires_at = Some(issued_at);
        let signed_expired = SignedWorldFacts::sign(expired, &key);
        prop_assert_eq!(
            signed_expired.verify_and_validate(&platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );
    }

    #[test]
    fn prop_world_scopes_lattice_attenuation_and_role_roundtrip(
        raw_a in 0u8..=0b0111_1111u8,
        raw_b in 0u8..=0b0111_1111u8,
        invalid_high_bit in 0b1000_0000u8..=u8::MAX,
    ) {
        let a_opt = WorldScopes::from_bits(raw_a);
        let b_opt = WorldScopes::from_bits(raw_b);
        prop_assert!(a_opt.is_some());
        prop_assert!(b_opt.is_some());
        prop_assert!(WorldScopes::from_bits(invalid_high_bit).is_none());

        if let (Some(a), Some(b)) = (a_opt, b_opt) {
            prop_assert_eq!(a.bits(), raw_a);
            prop_assert_eq!(a.union(b), b.union(a));
            prop_assert_eq!(a.intersect(b), b.intersect(a));
            prop_assert!(a.union(b).contains(a));
            prop_assert!(a.union(b).contains(b));
            prop_assert!(a.contains(a.intersect(b)));
            prop_assert!(a.difference(b).intersect(b).is_empty());

            // CHAT always implies HISTORY and reads_chat.
            if a.contains(WorldScopes::CHAT) {
                prop_assert!(a.implied().contains(WorldScopes::HISTORY));
                prop_assert!(a.reads_chat());
            }

            // Attenuation requires DELEGATE on grantor, JOIN on requested, and subset of implied.
            let att = a.attenuate(b);
            let should_succeed = a.contains(WorldScopes::DELEGATE)
                && b.contains(WorldScopes::JOIN)
                && a.implied().contains(b);
            prop_assert_eq!(att.is_some(), should_succeed);
            if let Some(delegated) = att {
                prop_assert_eq!(delegated, b);
                prop_assert!(a.implied().contains(delegated));
            }

            // Name round-trip preserves all scope bits.
            let names: Vec<&str> = a.names().collect();
            prop_assert_eq!(WorldScopes::from_names(names), Some(a));
        }

        // Every documented role parses and includes JOIN.
        for role in WorldScopes::ROLES {
            let parsed = WorldScopes::from_role(role);
            prop_assert!(parsed.is_some());
            if let Some(scopes) = parsed {
                prop_assert!(scopes.contains(WorldScopes::JOIN));
            }
        }
        prop_assert!(WorldScopes::from_role("nonexistent-role").is_none());
    }

    #[test]
    fn prop_revocation_freshness_contract_precedence_and_clock_boundaries(
        req_rev in 1u64..500u64,
        req_role in 1u64..500u64,
        have_rev in 0u64..700u64,
        have_role in 0u64..700u64,
        max_age in 1u64..3_600u64,
        confirmed_at in 1_000_000u64..2_000_000u64,
        elapsed in 0u64..7_200u64,
    ) {
        let required = rel_frontier(req_rev, req_role);
        let have = rel_frontier(have_rev, have_role);
        let contract = FreshnessContract::max_age(max_age).with_required(required);
        prop_assert!(contract.is_fail_closed());
        prop_assert_eq!(contract.label(), "max-age+at-least");

        let mut registry = NamespaceContracts::new();
        registry.declare("world.alpha", contract.clone());
        prop_assert!(registry.is_declared("world.alpha"));

        let now = confirmed_at + elapsed;
        let pos = PolicyPosition::confirmed(have.clone(), confirmed_at);
        let decision = registry.decide("world.alpha", &pos, now);

        let frontier_ok = have_rev >= req_rev && have_role >= req_role;
        if !frontier_ok {
            // Frontier lag takes precedence over staleness.
            prop_assert!(matches!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::Behind { .. })
            ), "expected Refuse");
        } else if elapsed > max_age {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: elapsed,
                    max_age_secs: max_age,
                })
            );
        } else {
            prop_assert!(decision.is_served());
            if let Some(read_pos) = decision.position() {
                prop_assert_eq!(read_pos.age_secs, Some(elapsed));
                prop_assert_eq!(read_pos.contract, "max-age+at-least");
            }
        }

        // Confirmed-in-future under max_age fails closed when frontier is satisfied.
        if frontier_ok {
            let future_pos = PolicyPosition::confirmed(have, now + 1);
            let future_dec = decide("world.alpha", &contract, &future_pos, now);
            prop_assert_eq!(
                future_dec,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at: now + 1,
                    now,
                })
            );
        }
    }
}
