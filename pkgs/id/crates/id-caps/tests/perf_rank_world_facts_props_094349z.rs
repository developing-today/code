//! Property-based tests for `performance_rank` and `world_facts`
//! (Run 094349z; Refs #4403, Refs #25105).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{PlatformDeclaration, gemini_platform_declaration};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn sample_platform(seed: u8) -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    gemini_platform_declaration(identity, 1, 1_700_000_000)
}

fn valid_world_facts(
    operator_key: &SigningKey,
    platform: &PlatformDeclaration,
    epoch: u64,
    policy: PersistencePolicy,
    issued_at: u64,
    expires_at: Option<u64>,
) -> WorldFacts {
    WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "trammel-prime".to_owned(),
        operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
        epoch,
        ruleset: "cooperative-v1".to_owned(),
        exercised_capabilities: vec!["layout.self".to_owned(), "embed.slot".to_owned()],
        persistence_policy: policy,
        platform_digest: platform.digest(),
        issued_at,
        expires_at,
    }
}

proptest! {
    #[test]
    fn classify_is_monotone_and_worst_dimension_dominates(
        mem in 0_u64..(6_u64 << 30),
        fuel in 0_u64..8_000_000,
        blob in 0_u64..(700_u64 << 20),
        media in 0_u64..40_000,
        d_mem in 0_u64..(1_u64 << 30),
        d_fuel in 0_u64..1_000_000,
        d_blob in 0_u64..(100_u64 << 20),
        d_media in 0_u64..5_000,
    ) {
        let base = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(d_mem),
            per_tick_fuel: fuel.saturating_add(d_fuel),
            blob_download_bytes: blob.saturating_add(d_blob),
            media_complexity: media.saturating_add(d_media),
        };
        let r_base = classify(&base);
        let r_heavier = classify(&heavier);
        prop_assert!(r_heavier >= r_base);

        // Worst single-dimension rank equals combined classification
        let r_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let r_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: blob,
            media_complexity: 0,
        });
        let r_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: media,
        });
        let worst = [r_mem, r_fuel, r_blob, r_media]
            .into_iter()
            .max()
            .unwrap_or(PerformanceRank::Excellent);
        prop_assert_eq!(r_base, worst);
    }

    #[test]
    fn shield_table_respects_minimum_and_trust_tiers(
        rank in arb_rank(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let action = shield_action(rank, minimum, trust);
        if rank <= minimum {
            prop_assert_eq!(action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(action, expected);
        }
    }

    #[test]
    fn shield_decision_matches_classify_and_shield_action(
        mem in 0_u64..(6_u64 << 30),
        fuel in 0_u64..8_000_000,
        blob in 0_u64..(700_u64 << 20),
        media in 0_u64..40_000,
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let m = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let decision = shield_decision(&m, minimum, trust);
        let expected_rank = classify(&m);
        prop_assert_eq!(decision.rank, expected_rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(expected_rank, minimum, trust));
    }

    #[test]
    fn world_facts_canonical_and_signed_round_trip(
        op_seed in 1_u8..=250,
        plat_seed in 1_u8..=250,
        epoch in 1_u64..100_000,
        policy in arb_policy(),
        issued_at in 1_u64..2_000_000_000,
        ttl in proptest::option::of(1_u64..1_000_000),
    ) {
        let op_key = SigningKey::from_bytes(&[op_seed; 32]);
        let platform = sample_platform(plat_seed);
        let expires_at = ttl.map(|dt| issued_at.saturating_add(dt));
        let facts = valid_world_facts(&op_key, &platform, epoch, policy, issued_at, expires_at);

        // Policy wire name round-trip
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name("unknown-policy"), None);

        // Canonical bytes round-trip and digest format
        let canonical = facts.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&canonical), Ok(facts.clone()));
        let digest = facts.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        // Trailing garbage and truncated bytes fail with MalformedEncoding
        let mut with_trailing = canonical.clone();
        with_trailing.push(0);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&with_trailing),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&canonical[..canonical.len() - 1]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        // Signed wire round-trip and full admission check
        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        prop_assert_eq!(SignedWorldFacts::from_bytes(&wire), Ok(signed.clone()));
        prop_assert_eq!(signed.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));
        prop_assert_eq!(
            signed.verify_and_validate(&platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Signature tamper fails with BadSignature
        let mut tampered = signed.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn world_facts_validation_refusals_have_stable_codes(
        op_seed in 1_u8..=250,
        bad_version in 2_u32..100,
    ) {
        let op_key = SigningKey::from_bytes(&[op_seed; 32]);
        let platform = sample_platform(op_seed);
        let base = valid_world_facts(
            &op_key,
            &platform,
            5,
            PersistencePolicy::ReplicatedDurable,
            1_700_000_000,
            Some(1_700_003_600),
        );

        let mut f_ver = base.clone();
        f_ver.format_version = bad_version;
        let err = validate_world_facts(&f_ver, &platform, None);
        prop_assert_eq!(err, Err(WorldFactsRefusal::UnsupportedFormat(bad_version)));
        prop_assert_eq!(
            WorldFactsRefusal::UnsupportedFormat(bad_version).code(),
            "unsupported_format"
        );

        let mut f_alg = base.clone();
        f_alg.hash_algorithm = "md5".to_owned();
        prop_assert_eq!(
            validate_world_facts(&f_alg, &platform, None),
            Err(WorldFactsRefusal::UnsupportedHashAlgorithm("md5".to_owned()))
        );

        let mut f_world = base.clone();
        f_world.world = "   ".to_owned();
        prop_assert_eq!(
            validate_world_facts(&f_world, &platform, None),
            Err(WorldFactsRefusal::EmptyField("world"))
        );

        let mut f_exp = base.clone();
        f_exp.expires_at = Some(f_exp.issued_at);
        prop_assert_eq!(
            validate_world_facts(&f_exp, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        let mut f_empty = base.clone();
        f_empty.exercised_capabilities.clear();
        prop_assert_eq!(
            validate_world_facts(&f_empty, &platform, None),
            Err(WorldFactsRefusal::EmptyList("exercised_capabilities"))
        );

        let mut f_dup = base.clone();
        f_dup.exercised_capabilities = vec!["layout.self".to_owned(), "layout.self".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&f_dup, &platform, None),
            Err(WorldFactsRefusal::DuplicateEntry("layout.self".to_owned()))
        );

        let mut f_unk = base.clone();
        f_unk.exercised_capabilities = vec!["nonexistent.cap.094349z".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&f_unk, &platform, None),
            Err(WorldFactsRefusal::UnknownCapability(
                "nonexistent.cap.094349z".to_owned()
            ))
        );

        let mut f_unoffered = base.clone();
        f_unoffered.exercised_capabilities = vec!["http.fetch".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&f_unoffered, &platform, None),
            Err(WorldFactsRefusal::CapabilityNotOffered("http.fetch".to_owned()))
        );

        let mut f_bad_dig = base.clone();
        f_bad_dig.platform_digest = "not-hex".to_owned();
        prop_assert_eq!(
            validate_world_facts(&f_bad_dig, &platform, None),
            Err(WorldFactsRefusal::MalformedPlatformDigest)
        );

        let mut f_mismatch = base;
        f_mismatch.platform_digest = "0".repeat(64);
        prop_assert_eq!(
            validate_world_facts(&f_mismatch, &platform, None),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );
    }
}

#[test]
fn performance_rank_order_and_extreme_ceiling_saturation() {
    for pair in PerformanceRank::ALL.windows(2) {
        assert!(pair[0] < pair[1]);
        assert_eq!(format!("{}", pair[0]), pair[0].as_str());
    }
    let max_m = PerformanceMeasurement {
        wasm_memory_bytes: u64::MAX,
        per_tick_fuel: u64::MAX,
        blob_download_bytes: u64::MAX,
        media_complexity: u64::MAX,
    };
    assert_eq!(classify(&max_m), PerformanceRank::VeryPoor);
}
