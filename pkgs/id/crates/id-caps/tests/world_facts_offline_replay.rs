//! Defensive offline-replay verification suite for `id_caps::world_facts` (Refs #18843).
//!
//! Validates signed pre-join world facts records:
//! domain-separated canonical wire encoding and strict non-canonical/trailing-byte
//! rejection, Ed25519 operator signature verification, forward-only `epoch` and
//! `expires_at > issued_at` enforcement, `exercised ⊆ offered` capability checks
//! against the cited `PlatformDeclaration` digest, and fail-closed refusal of
//! unknown, duplicate, empty, or unsupported fields.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::world_caps::CATALOG;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_platform(platform_key: &SigningKey) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "gemini-platform".to_owned(),
        identity: ProviderIdentity(platform_key.verifying_key().to_bytes()),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_000,
        expires_at: Some(9_000),
        components: vec!["gateway".to_owned()],
        offered_capabilities: vec![CATALOG[0].to_owned()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

fn sample_facts(op_key: &SigningKey, platform: &PlatformDeclaration) -> WorldFacts {
    WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "world-alpha".to_owned(),
        operator: ProviderIdentity(op_key.verifying_key().to_bytes()),
        epoch: 2,
        ruleset: "trammel".to_owned(),
        exercised_capabilities: vec![CATALOG[0].to_owned()],
        persistence_policy: PersistencePolicy::ReplicatedDurable,
        platform_digest: platform.digest(),
        issued_at: 2_000,
        expires_at: Some(5_000),
    }
}

#[test]
fn canonical_encoding_and_signed_wire_roundtrip_reject_tampering_and_trailing_bytes() {
    let plat_key = key(0x10);
    let op_key = key(0x20);
    let platform = sample_platform(&plat_key);
    let facts = sample_facts(&op_key, &platform);

    let canonical = facts.canonical_bytes();
    assert_eq!(
        WorldFacts::from_canonical_bytes(&canonical),
        Ok(facts.clone())
    );

    // Trailing byte and wrong domain prefix both fail closed as MalformedEncoding.
    let mut with_trailing = canonical.clone();
    with_trailing.push(0x00);
    assert_eq!(
        WorldFacts::from_canonical_bytes(&with_trailing),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
    let mut bad_domain = canonical;
    bad_domain[5] ^= 0xff;
    assert_eq!(
        WorldFacts::from_canonical_bytes(&bad_domain),
        Err(WorldFactsRefusal::MalformedEncoding)
    );

    // Signed wire roundtrip passes full verify_and_validate; short buffer fails.
    let signed = SignedWorldFacts::sign(facts, &op_key);
    let wire = signed.to_bytes();
    let decoded = SignedWorldFacts::from_bytes(&wire).unwrap();
    assert_eq!(decoded, signed);
    assert_eq!(decoded.verify_and_validate(&platform, Some(1)), Ok(()));
    assert_eq!(
        SignedWorldFacts::from_bytes(&wire[..63]),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
}

#[test]
fn verify_signature_fails_closed_on_wrong_key_or_mutated_field() {
    let plat_key = key(0x11);
    let op_key = key(0x21);
    let rogue_key = key(0x22);
    let platform = sample_platform(&plat_key);
    let facts = sample_facts(&op_key, &platform);

    // Signed with rogue_key while claiming op_key as operator fails BadSignature.
    let forged = SignedWorldFacts::sign(facts.clone(), &rogue_key);
    assert_eq!(
        forged.verify_signature(),
        Err(WorldFactsRefusal::BadSignature)
    );
    assert_eq!(
        forged.verify_and_validate(&platform, None),
        Err(WorldFactsRefusal::BadSignature)
    );

    // Mutating any signed field invalidates a legitimate signature.
    let mut tampered = SignedWorldFacts::sign(facts, &op_key);
    tampered.facts.epoch += 1;
    assert_eq!(
        tampered.verify_signature(),
        Err(WorldFactsRefusal::BadSignature)
    );
}

#[test]
fn validate_enforces_forward_only_epoch_and_expiry_after_issue() {
    let plat_key = key(0x12);
    let op_key = key(0x23);
    let platform = sample_platform(&plat_key);
    let facts = sample_facts(&op_key, &platform);

    // Same or lower epoch is rejected.
    assert_eq!(
        validate_world_facts(&facts, &platform, Some(2)),
        Err(WorldFactsRefusal::EpochNotForward {
            previous: 2,
            offered: 2,
        })
    );
    assert_eq!(
        validate_world_facts(&facts, &platform, Some(5)),
        Err(WorldFactsRefusal::EpochNotForward {
            previous: 5,
            offered: 2,
        })
    );

    // Expiry <= issued_at is rejected.
    let mut bad_expiry = facts;
    bad_expiry.expires_at = Some(bad_expiry.issued_at);
    assert_eq!(
        validate_world_facts(&bad_expiry, &platform, Some(1)),
        Err(WorldFactsRefusal::ExpiryNotAfterIssue)
    );
}

#[test]
fn validate_enforces_exercised_subset_of_offered_and_platform_digest_match() {
    let plat_key = key(0x13);
    let op_key = key(0x24);
    let platform = sample_platform(&plat_key);
    let mut facts = sample_facts(&op_key, &platform);

    // Exercising a catalog capability NOT offered by the cited platform fails closed.
    let unoffered = CATALOG[1].to_owned();
    assert_ne!(unoffered, CATALOG[0]);
    facts.exercised_capabilities.push(unoffered.clone());
    assert_eq!(
        validate_world_facts(&facts, &platform, None),
        Err(WorldFactsRefusal::CapabilityNotOffered(unoffered))
    );

    // Malformed or mismatched platform_digest fails closed.
    let mut bad_hex = sample_facts(&op_key, &platform);
    bad_hex.platform_digest = "NOT_HEX".to_owned();
    assert_eq!(
        validate_world_facts(&bad_hex, &platform, None),
        Err(WorldFactsRefusal::MalformedPlatformDigest)
    );

    let mut wrong_digest = sample_facts(&op_key, &platform);
    wrong_digest.platform_digest = "0".repeat(64);
    assert_eq!(
        validate_world_facts(&wrong_digest, &platform, None),
        Err(WorldFactsRefusal::PlatformDigestMismatch)
    );
}

#[test]
fn validate_rejects_unknown_duplicate_empty_and_unsupported_format_fields() {
    let plat_key = key(0x14);
    let op_key = key(0x25);
    let platform = sample_platform(&plat_key);

    let mut bad_ver = sample_facts(&op_key, &platform);
    bad_ver.format_version = 99;
    assert_eq!(
        validate_world_facts(&bad_ver, &platform, None),
        Err(WorldFactsRefusal::UnsupportedFormat(99))
    );

    let mut bad_hash = sample_facts(&op_key, &platform);
    bad_hash.hash_algorithm = "md5".to_owned();
    assert_eq!(
        validate_world_facts(&bad_hash, &platform, None),
        Err(WorldFactsRefusal::UnsupportedHashAlgorithm(
            "md5".to_owned()
        ))
    );

    let mut empty_world = sample_facts(&op_key, &platform);
    empty_world.world = "   ".to_owned();
    assert_eq!(
        validate_world_facts(&empty_world, &platform, None),
        Err(WorldFactsRefusal::EmptyField("world"))
    );

    let mut empty_caps = sample_facts(&op_key, &platform);
    empty_caps.exercised_capabilities.clear();
    assert_eq!(
        validate_world_facts(&empty_caps, &platform, None),
        Err(WorldFactsRefusal::EmptyList("exercised_capabilities"))
    );

    let mut dup_caps = sample_facts(&op_key, &platform);
    dup_caps.exercised_capabilities.push(CATALOG[0].to_owned());
    assert_eq!(
        validate_world_facts(&dup_caps, &platform, None),
        Err(WorldFactsRefusal::DuplicateEntry(CATALOG[0].to_owned()))
    );

    let mut unknown_cap = sample_facts(&op_key, &platform);
    unknown_cap.exercised_capabilities = vec!["nonexistent.cap".to_owned()];
    assert_eq!(
        validate_world_facts(&unknown_cap, &platform, None),
        Err(WorldFactsRefusal::UnknownCapability(
            "nonexistent.cap".to_owned()
        ))
    );
}

#[test]
fn persistence_policy_wire_names_and_digest_determinism() {
    for policy in [
        PersistencePolicy::Ephemeral,
        PersistencePolicy::LocalDurable,
        PersistencePolicy::ReplicatedDurable,
    ] {
        assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
    }
    assert_eq!(PersistencePolicy::from_name("magic-cloud"), None);
    assert_eq!(WorldFactsRefusal::BadSignature.code(), "bad_signature");
    assert_eq!(
        WorldFactsRefusal::MalformedEncoding.code(),
        "malformed_encoding"
    );

    let plat_key = key(0x15);
    let op_key = key(0x26);
    let platform = sample_platform(&plat_key);
    let f1 = sample_facts(&op_key, &platform);
    let f2 = sample_facts(&op_key, &platform);
    assert_eq!(f1.digest_bytes(), f2.digest_bytes());
    assert_eq!(f1.digest(), f2.digest());
    assert_eq!(f1.digest().len(), 64);
}
