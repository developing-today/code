#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::gemini_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

#[test]
fn persistence_policy_names_round_trip() {
    for policy in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
    }
    assert_eq!(PersistencePolicy::from_name("unknown-policy"), None);
}

#[test]
fn world_facts_canonical_bytes_and_signature_round_trip() {
    let sk = key(21);
    let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
    let platform = gemini_platform_declaration(id.clone(), 1, 1_000);
    let cap = platform.offered_capabilities[0].clone();

    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-facts-demo".to_owned(),
        operator: id,
        epoch: 1,
        ruleset: "default".to_owned(),
        exercised_capabilities: vec![cap],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest: platform.digest(),
        issued_at: 1_005,
        expires_at: Some(2_000),
    };

    let bytes = facts.canonical_bytes();
    let decoded = WorldFacts::from_canonical_bytes(&bytes).expect("canonical decode");
    assert_eq!(decoded, facts);
    assert_eq!(facts.digest().len(), 64);
    assert!(validate_world_facts(&facts, &platform, None).is_ok());

    let signed = SignedWorldFacts::sign(facts, &sk);
    let wire = signed.to_bytes();
    let parsed = SignedWorldFacts::from_bytes(&wire).expect("signed decode");
    assert!(parsed.verify_and_validate(&platform, None).is_ok());
}

#[test]
fn platform_digest_mismatch_and_malformed_bytes_are_refused() {
    let sk = key(22);
    let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
    let platform = gemini_platform_declaration(id.clone(), 1, 1_000);
    let cap = platform.offered_capabilities[0].clone();

    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-facts-bad".to_owned(),
        operator: id,
        epoch: 1,
        ruleset: "default".to_owned(),
        exercised_capabilities: vec![cap],
        persistence_policy: PersistencePolicy::Ephemeral,
        platform_digest: "0".repeat(64),
        issued_at: 1_005,
        expires_at: None,
    };
    assert_eq!(
        validate_world_facts(&facts, &platform, None),
        Err(WorldFactsRefusal::PlatformDigestMismatch)
    );
    assert_eq!(
        WorldFacts::from_canonical_bytes(&[0, 1, 2]),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
}
