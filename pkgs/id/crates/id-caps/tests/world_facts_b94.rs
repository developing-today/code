#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};

fn sample_facts(operator: ProviderIdentity, platform_digest: String, epoch: u64) -> WorldFacts {
    WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-facts-test".to_owned(),
        operator,
        epoch,
        ruleset: "v1".to_owned(),
        exercised_capabilities: vec![
            "chat.say".to_owned(),
            "records.read".to_owned(),
            "world.info".to_owned(),
        ],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest,
        issued_at: 1_700_000_000,
        expires_at: Some(1_700_003_600),
    }
}

#[test]
fn signed_world_facts_round_trip_bytes_and_validate() {
    let op_key = SigningKey::from_bytes(&[11; 32]);
    let plat_key = SigningKey::from_bytes(&[12; 32]);
    let op_id = ProviderIdentity::from_verifying_key(&op_key.verifying_key());
    let plat_id = ProviderIdentity::from_verifying_key(&plat_key.verifying_key());
    let platform = roc_world_platform_declaration(plat_id, 1, 1_700_000_000);

    let facts = sample_facts(op_id, platform.digest(), 1);
    let signed = SignedWorldFacts::sign(facts, &op_key);
    let bytes = signed.to_bytes();
    let decoded = SignedWorldFacts::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, signed);
    assert!(decoded.verify_and_validate(&platform, None).is_ok());
}

#[test]
fn platform_digest_mismatch_and_tampered_signature_are_refused() {
    let op_key = SigningKey::from_bytes(&[13; 32]);
    let plat_key = SigningKey::from_bytes(&[14; 32]);
    let op_id = ProviderIdentity::from_verifying_key(&op_key.verifying_key());
    let plat_id = ProviderIdentity::from_verifying_key(&plat_key.verifying_key());
    let platform = roc_world_platform_declaration(plat_id, 1, 1_700_000_000);

    let wrong_digest = "0".repeat(64);
    let bad = SignedWorldFacts::sign(sample_facts(op_id, wrong_digest, 1), &op_key);
    assert_eq!(
        bad.verify_and_validate(&platform, None),
        Err(WorldFactsRefusal::PlatformDigestMismatch)
    );

    let mut tampered = SignedWorldFacts::sign(sample_facts(op_id, platform.digest(), 2), &op_key);
    tampered.signature[0] ^= 0x55;
    assert_eq!(
        tampered.verify_signature(),
        Err(WorldFactsRefusal::BadSignature)
    );
}

#[test]
fn persistence_policy_names_round_trip() {
    for p in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(p.name()), Some(p));
    }
    assert_eq!(PersistencePolicy::from_name("unknown-policy"), None);
}
