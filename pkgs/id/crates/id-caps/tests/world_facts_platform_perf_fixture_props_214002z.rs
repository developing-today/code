//! Property-based tests for `world_facts` and `platform_performance_fixture`
//! (Refs #4403, Refs #25105).

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformDeclaration, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn sample_platform(seed: u8) -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&[seed; 32]);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn valid_facts_for(
    operator_seed: u8,
    platform: &PlatformDeclaration,
    world: String,
    ruleset: String,
    epoch: u64,
    policy: PersistencePolicy,
    issued_at: u64,
    expires_delta: Option<u64>,
) -> (SigningKey, WorldFacts) {
    let op_key = SigningKey::from_bytes(&[operator_seed; 32]);
    let cap = platform
        .offered_capabilities
        .first()
        .cloned()
        .unwrap_or_else(|| "world.info".to_owned());
    let expires_at = expires_delta.and_then(|d| issued_at.checked_add(d.max(1)));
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
        expires_at,
    };
    (op_key, facts)
}

proptest! {
    #[test]
    fn persistence_policy_wire_name_round_trips(
        policy in arb_policy(),
        bad in "[a-z0-9_-]{1,24}".prop_filter("not a known policy", |s| {
            s != "ephemeral" && s != "local-durable" && s != "replicated-durable"
        }),
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name(&bad), None);
    }

    #[test]
    fn signed_world_facts_wire_round_trip_and_tamper_rejection(
        op_seed in 1_u8..=250,
        plat_seed in 1_u8..=250,
        world in "[a-z0-9-]{1,24}",
        ruleset in "[a-z0-9-]{1,24}",
        epoch in 1_u64..=10_000,
        policy in arb_policy(),
        issued_at in 1_000_000_u64..=2_000_000_000,
        expires_delta in prop::option::of(1_u64..=86_400),
        flip_idx in 0_usize..256,
    ) {
        let platform = sample_platform(plat_seed);
        let (op_key, facts) = valid_facts_for(
            op_seed,
            &platform,
            world,
            ruleset,
            epoch,
            policy,
            issued_at,
            expires_delta,
        );
        let signed = SignedWorldFacts::sign(facts.clone(), &op_key);
        let digest = signed.facts.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let bytes = signed.to_bytes();
        let Ok(decoded) = SignedWorldFacts::from_bytes(&bytes) else {
            return Err(TestCaseError::fail("valid signed facts failed to decode"));
        };
        prop_assert_eq!(decoded.clone(), signed.clone());
        prop_assert_eq!(decoded.verify_and_validate(&platform, None), Ok(()));
        prop_assert_eq!(decoded.facts.digest_bytes(), facts.digest_bytes());

        // Truncation and trailing bytes must be rejected structurally.
        prop_assert_eq!(
            SignedWorldFacts::from_bytes(&bytes[..63]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        let mut with_trailing = bytes.clone();
        with_trailing.push(0);
        prop_assert_eq!(
            SignedWorldFacts::from_bytes(&with_trailing),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        // Flipping any bit in the signature must fail signature verification.
        let mut bad_sig = bytes.clone();
        bad_sig[flip_idx % 64] ^= 0x01;
        let Ok(tampered) = SignedWorldFacts::from_bytes(&bad_sig) else {
            return Err(TestCaseError::fail("signature-flipped bytes should still decode structurally"));
        };
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }

    #[test]
    fn validate_world_facts_rejects_epoch_expiry_and_digest_violations(
        prev_epoch in 1_u64..=10_000,
        epoch_drop in 0_u64..=10,
        issued_at in 100_u64..=10_000,
        bad_version in 2_u32..=100,
    ) {
        let platform = sample_platform(9);
        let offered_epoch = prev_epoch.saturating_sub(epoch_drop);
        let (_, mut facts) = valid_facts_for(
            11,
            &platform,
            "arena".to_owned(),
            "classic".to_owned(),
            offered_epoch,
            PersistencePolicy::Ephemeral,
            issued_at,
            None,
        );
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: prev_epoch,
                offered: offered_epoch,
            })
        );

        facts.epoch = prev_epoch.saturating_add(1);
        facts.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        facts.expires_at = None;
        facts.format_version = bad_version;
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::UnsupportedFormat(bad_version))
        );

        facts.format_version = WORLD_FACTS_FORMAT_VERSION;
        facts.platform_digest = "not-a-hex-digest".to_owned();
        prop_assert_eq!(
            validate_world_facts(&facts, &platform, Some(prev_epoch)),
            Err(WorldFactsRefusal::MalformedPlatformDigest)
        );
    }

    #[test]
    fn ecs_workload_fixture_rejects_zero_and_overflow_bounds(
        nonzero in 1_u64..=1_000_000,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, nonzero),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(nonzero, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, u64::MAX),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }

    #[test]
    fn ecs_workload_fixture_checksum_matches_closed_form_and_digest_is_distinct(
        entity_count in 1_u64..=48,
        updates_per_batch in 1_u64..=24,
    ) {
        let Ok(fixture) = EcsWorkloadFixture::new(entity_count, updates_per_batch) else {
            return Err(TestCaseError::fail("small positive fixture dimensions must succeed"));
        };
        prop_assert_eq!(fixture.entity_count(), entity_count);
        prop_assert_eq!(fixture.updates_per_batch(), updates_per_batch);
        prop_assert_eq!(
            fixture.update_operations_per_batch(),
            entity_count * updates_per_batch
        );

        let digest = fixture.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let Ok(other) = EcsWorkloadFixture::new(entity_count + 1, updates_per_batch) else {
            return Err(TestCaseError::fail("incremented entity_count must succeed"));
        };
        prop_assert_ne!(digest, other.digest());

        let expected_sum = (0..entity_count).fold(0_u64, |acc, id| {
            let velocity = (id % 17) + 1;
            let final_pos = id + updates_per_batch * velocity;
            acc.wrapping_add(final_pos)
        });
        prop_assert_eq!(fixture.run_batch(), Ok(expected_sum));
    }

    #[test]
    fn measure_signed_evidence_rejects_invalid_profiles_and_windows(
        entity_count in 1_u64..=8,
        updates_per_batch in 1_u64..=4,
    ) {
        let Ok(fixture) = EcsWorkloadFixture::new(entity_count, updates_per_batch) else {
            return Err(TestCaseError::fail("small positive fixture must succeed"));
        };
        let key = SigningKey::from_bytes(&[19_u8; 32]);
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key.verifying_key()),
                1,
                1_700_000_000,
            ),
            &key,
        );
        let guest = GuestRuntimeProfile {
            guest: "ecs-guest".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "ecs-rt".to_owned(),
            runtime_version: "1.0.0".to_owned(),
        };
        let host = HostProfile {
            name: "host-a".to_owned(),
            cpu_model: "ref-cpu".to_owned(),
            cpu_cores: 4,
            memory_bytes: 1_073_741_824,
            os_release: "linux-6".to_owned(),
        };

        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &host, 0, Duration::from_millis(1)),
            Err(PerformanceFixtureError::ZeroSamples)
        );
        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &host, 1, Duration::ZERO),
            Err(PerformanceFixtureError::WindowTooShort)
        );
        let mut bad_host = host.clone();
        bad_host.cpu_cores = 0;
        prop_assert_eq!(
            fixture.measure_signed_evidence(&decl, &key, &guest, &bad_host, 1, Duration::from_millis(1)),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );
    }
}
