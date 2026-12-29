#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};

fn sample_platform_and_facts() -> (SigningKey, PlatformDeclaration, WorldFacts) {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let cap = PROVIDER_REGISTRY.entries().first().unwrap().name.to_owned();
    let platform = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-world".to_owned(),
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["gateway".to_owned()],
        offered_capabilities: vec![cap.clone()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    };
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-facts-b88".to_owned(),
        operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch: 1,
        ruleset: "standard".to_owned(),
        exercised_capabilities: vec![cap],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest: platform.digest(),
        issued_at: 1_700_000_000,
        expires_at: Some(1_800_000_000),
    };
    (key, platform, facts)
}

#[test]
fn persistence_policy_name_round_trips() {
    for policy in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
    }
    assert_eq!(PersistencePolicy::from_name("invalid"), None);
}

#[test]
fn world_facts_canonical_bytes_and_signing_round_trip() {
    let (key, platform, facts) = sample_platform_and_facts();
    assert!(validate_world_facts(&facts, &platform, None).is_ok());

    let bytes = facts.canonical_bytes();
    let decoded = WorldFacts::from_canonical_bytes(&bytes).unwrap();
    assert_eq!(decoded, facts);
    assert_eq!(facts.digest().len(), 64);

    let signed = SignedWorldFacts::sign(facts, &key);
    assert_eq!(signed.signature.len(), 64);
}

#[test]
fn validate_world_facts_rejects_bad_format_and_hash_algorithm() {
    let (_key, platform, mut facts) = sample_platform_and_facts();
    facts.format_version = 42;
    assert_eq!(
        validate_world_facts(&facts, &platform, None),
        Err(WorldFactsRefusal::UnsupportedFormat(42))
    );

    facts.format_version = WORLD_FACTS_FORMAT_VERSION;
    facts.hash_algorithm = "md5".to_owned();
    assert_eq!(
        validate_world_facts(&facts, &platform, None),
        Err(WorldFactsRefusal::UnsupportedHashAlgorithm(
            "md5".to_owned()
        ))
    );
}
