#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::world_caps::default_ceiling_names;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};

fn sample_platform_and_facts(key: &SigningKey) -> (PlatformDeclaration, WorldFacts) {
    let cap = default_ceiling_names()
        .into_iter()
        .next()
        .expect("at least one default ceiling capability");
    let platform = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "id-host-facts".to_owned(),
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_000,
        expires_at: Some(5_000),
        components: vec!["core".to_owned()],
        offered_capabilities: vec![cap.clone()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    };
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-facts-b83".to_owned(),
        operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch: 1,
        ruleset: "default-v1".to_owned(),
        exercised_capabilities: vec![cap],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest: platform.digest(),
        issued_at: 1_500,
        expires_at: Some(4_500),
    };
    (platform, facts)
}

#[test]
fn world_facts_canonical_bytes_roundtrip_and_signature_verify() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let (platform, facts) = sample_platform_and_facts(&key);

    let bytes = facts.canonical_bytes();
    let decoded = WorldFacts::from_canonical_bytes(&bytes).expect("decode canonical bytes");
    assert_eq!(decoded, facts);
    assert_eq!(validate_world_facts(&facts, &platform, None), Ok(()));

    let signed = SignedWorldFacts::sign(facts, &key);
    assert_eq!(signed.verify_signature(), Ok(()));
    let wire = signed.to_bytes();
    let wire_back = SignedWorldFacts::from_bytes(&wire).expect("decode signed bytes");
    assert_eq!(wire_back, signed);
}

#[test]
fn persistence_policy_name_roundtrip() {
    for policy in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
    }
    assert_eq!(PersistencePolicy::from_name("unknown"), None);
}

#[test]
fn world_facts_refuses_bad_format_and_malformed_bytes() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let (platform, mut facts) = sample_platform_and_facts(&key);
    facts.format_version = 99;
    assert_eq!(
        validate_world_facts(&facts, &platform, None),
        Err(WorldFactsRefusal::UnsupportedFormat(99))
    );
    assert_eq!(
        WorldFacts::from_canonical_bytes(b"not-valid"),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
}
