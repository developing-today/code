#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// ABI scope: Rust host-side integration test verifying `SignedWorldFacts`
// Ed25519 signing, canonical round-trip, forward-epoch validation, and
// `roc_world_platform_declaration` capability binding in `id-caps`.
// Exercises host Rust types only and invokes no Wasm32 guest exports from
// `../../../examples/roc-world/ABI.md` (`plaza_*`),
// `../../../examples/roc-web-wasm/ABI.md` (`web_*`), or
// `../../../examples/roc-stdio/platform.roc`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};

#[test]
fn signed_world_facts_round_trip_and_validation() {
    assert_eq!(
        PersistencePolicy::from_name(PersistencePolicy::LocalDurable.name()),
        Some(PersistencePolicy::LocalDurable)
    );
    assert!(PersistencePolicy::from_name("unknown").is_none());

    let key = SigningKey::from_bytes(&[9_u8; 32]);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let platform = roc_world_platform_declaration(identity.clone(), 1, 1_700_000_000);
    let cap = platform.offered_capabilities[0].clone();

    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "arena".to_owned(),
        operator: identity,
        epoch: 2,
        ruleset: "sha256:ruleset-v1".to_owned(),
        exercised_capabilities: vec![cap],
        persistence_policy: PersistencePolicy::Ephemeral,
        platform_digest: platform.digest(),
        issued_at: 1_700_000_010,
        expires_at: Some(1_700_003_600),
    };

    let canon = facts.canonical_bytes();
    let decoded = WorldFacts::from_canonical_bytes(&canon).unwrap();
    assert_eq!(decoded, facts);
    assert_eq!(decoded.digest(), facts.digest());

    let signed = SignedWorldFacts::sign(facts, &key);
    let wire = signed.to_bytes();
    let restored = SignedWorldFacts::from_bytes(&wire).unwrap();
    restored.verify_signature().unwrap();
    restored.verify_and_validate(&platform, Some(1)).unwrap();

    assert_eq!(
        restored.verify_and_validate(&platform, Some(2)),
        Err(WorldFactsRefusal::EpochNotForward {
            previous: 2,
            offered: 2,
        })
    );
}
