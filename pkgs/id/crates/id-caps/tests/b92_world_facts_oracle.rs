#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};

fn sample_facts(op_key: &SigningKey, platform: &PlatformDeclaration) -> WorldFacts {
    WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "demo-world".to_owned(),
        operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
        epoch: 1,
        ruleset: "sha256:0123456789abcdef".to_owned(),
        exercised_capabilities: vec!["time.now".to_owned()],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest: platform.digest(),
        issued_at: 1_000,
        expires_at: None,
    }
}

#[test]
fn world_facts_canonical_bytes_and_signed_bytes_roundtrip() {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let platform = roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        900,
    );
    let facts = sample_facts(&key, &platform);
    let bytes = facts.canonical_bytes();
    assert_eq!(WorldFacts::from_canonical_bytes(&bytes).unwrap(), facts);

    let signed = SignedWorldFacts::sign(facts, &key);
    let wire = signed.to_bytes();
    let decoded = SignedWorldFacts::from_bytes(&wire).unwrap();
    assert_eq!(decoded, signed);
    assert!(decoded.verify_and_validate(&platform, None).is_ok());
}

#[test]
fn tampered_world_facts_fails_signature_verification() {
    let key = SigningKey::from_bytes(&[22u8; 32]);
    let platform = roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        900,
    );
    let mut signed = SignedWorldFacts::sign(sample_facts(&key, &platform), &key);
    signed.facts.epoch = 2;
    assert_eq!(
        signed.verify_signature().unwrap_err(),
        WorldFactsRefusal::BadSignature
    );
}

#[test]
fn persistence_policy_wire_names_roundtrip() {
    for policy in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
    }
    assert_eq!(PersistencePolicy::from_name("unknown"), None);
}
