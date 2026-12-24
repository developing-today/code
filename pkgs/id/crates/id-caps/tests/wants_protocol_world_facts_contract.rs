//! `WANTS_PROTOCOL.md` vs `id_caps::world_facts` drift-check contract suite.
//!
//! Pins the public pre-join `WorldFacts` / `SignedWorldFacts` canonical
//! encoding (`id.world-facts.v1`), `PersistencePolicy` wire names,
//! `WorldFactsRefusal::code()` taxonomy, Ed25519 signature + pkarr wire
//! format, and `validate_world_facts` admission rules (`Refs #20792`,
//! `Refs #20785`, `Refs #28216`).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

fn operator_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_platform() -> PlatformDeclaration {
    let platform_key = operator_key(7);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&platform_key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn sample_facts(platform: &PlatformDeclaration, op_seed: u8) -> WorldFacts {
    let op_key = operator_key(op_seed);
    WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: "arena-one".to_owned(),
        operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
        epoch: 1,
        ruleset: "standard-facet".to_owned(),
        exercised_capabilities: vec![
            "chat.say".to_owned(),
            "records.read".to_owned(),
            "world.info".to_owned(),
        ],
        persistence_policy: PersistencePolicy::LocalDurable,
        platform_digest: platform.digest(),
        issued_at: 1_700_000_100,
        expires_at: None,
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[test]
fn constants_persistence_policy_and_refusal_codes_contract() {
    assert_eq!(WORLD_FACTS_FORMAT_VERSION, 1);
    assert_eq!(FACTS_HASH_ALGORITHM, "sha-256");

    let policies = [
        (PersistencePolicy::Ephemeral, "ephemeral"),
        (PersistencePolicy::LocalDurable, "local-durable"),
        (PersistencePolicy::ReplicatedDurable, "replicated-durable"),
    ];
    for (policy, expected_name) in policies {
        assert_eq!(policy.name(), expected_name);
        assert_eq!(PersistencePolicy::from_name(expected_name), Some(policy));
    }
    for invalid in [
        "",
        "Ephemeral",
        "local_durable",
        " local-durable ",
        "forever",
    ] {
        assert_eq!(PersistencePolicy::from_name(invalid), None);
    }

    // Exhaustive machine-readable refusal code contract across all 13 variants.
    let cases = [
        (WorldFactsRefusal::BadSignature, "bad_signature"),
        (
            WorldFactsRefusal::UnsupportedFormat(2),
            "unsupported_format",
        ),
        (
            WorldFactsRefusal::UnsupportedHashAlgorithm("sha-512".to_owned()),
            "unsupported_hash_algorithm",
        ),
        (WorldFactsRefusal::EmptyField("world"), "empty_field"),
        (
            WorldFactsRefusal::EmptyList("exercised_capabilities"),
            "empty_list",
        ),
        (
            WorldFactsRefusal::DuplicateEntry("chat.say".to_owned()),
            "duplicate_entry",
        ),
        (
            WorldFactsRefusal::UnknownCapability("x.y".to_owned()),
            "unknown_capability",
        ),
        (
            WorldFactsRefusal::CapabilityNotOffered("layout.self".to_owned()),
            "capability_not_offered",
        ),
        (
            WorldFactsRefusal::MalformedPlatformDigest,
            "malformed_platform_digest",
        ),
        (
            WorldFactsRefusal::PlatformDigestMismatch,
            "platform_digest_mismatch",
        ),
        (
            WorldFactsRefusal::EpochNotForward {
                previous: 3,
                offered: 3,
            },
            "epoch_not_forward",
        ),
        (
            WorldFactsRefusal::ExpiryNotAfterIssue,
            "expiry_not_after_issue",
        ),
        (WorldFactsRefusal::MalformedEncoding, "malformed_encoding"),
    ];
    for (refusal, expected_code) in cases {
        assert_eq!(refusal.code(), expected_code);
    }
}

#[test]
fn validate_world_facts_and_signed_wire_format_contract() -> Result<(), String> {
    let platform = sample_platform();
    let op_key = operator_key(11);
    let base = sample_facts(&platform, 11);

    // Canonical bytes domain prefix and digest hex/bytes agreement.
    let canonical = base.canonical_bytes();
    let expected_domain = b"id.world-facts.v1";
    let expected_len = u32::try_from(expected_domain.len())
        .map_err(|err| format!("domain length overflow: {err}"))?
        .to_be_bytes();
    assert_eq!(&canonical[..4], &expected_len);
    assert_eq!(&canonical[4..4 + expected_domain.len()], expected_domain);
    assert_eq!(
        WorldFacts::from_canonical_bytes(&canonical),
        Ok(base.clone())
    );
    assert_eq!(base.digest().len(), 64);
    assert_eq!(hex_encode(&base.digest_bytes()), base.digest());

    // Signed wire format round-trip and full verify_and_validate admission.
    let signed = SignedWorldFacts::sign(base.clone(), &op_key);
    let wire = signed.to_bytes();
    assert_eq!(wire.len(), 64 + canonical.len());
    assert_eq!(&wire[64..], canonical.as_slice());
    let decoded = SignedWorldFacts::from_bytes(&wire)
        .map_err(|err| format!("SignedWorldFacts::from_bytes failed: {err:?}"))?;
    assert_eq!(decoded, signed);
    assert_eq!(decoded.verify_and_validate(&platform, None), Ok(()));
    assert_eq!(decoded.verify_and_validate(&platform, Some(0)), Ok(()));

    // Malformed wire bodies rejected.
    assert_eq!(
        SignedWorldFacts::from_bytes(&wire[..63]),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
    assert_eq!(
        SignedWorldFacts::from_bytes(&wire[..64]),
        Err(WorldFactsRefusal::MalformedEncoding)
    );
    let mut trailing = wire.clone();
    trailing.push(0x00);
    assert_eq!(
        SignedWorldFacts::from_bytes(&trailing),
        Err(WorldFactsRefusal::MalformedEncoding)
    );

    // Wrong signing key fails verify_signature and verify_and_validate.
    let wrong_signed = SignedWorldFacts::sign(base.clone(), &operator_key(99));
    assert_eq!(
        wrong_signed.verify_signature(),
        Err(WorldFactsRefusal::BadSignature)
    );
    assert_eq!(
        wrong_signed.verify_and_validate(&platform, None),
        Err(WorldFactsRefusal::BadSignature)
    );

    // Validation refusal matrix.
    let mut bad_ver = base.clone();
    bad_ver.format_version = 2;
    assert_eq!(
        validate_world_facts(&bad_ver, &platform, None),
        Err(WorldFactsRefusal::UnsupportedFormat(2))
    );

    let mut bad_hash = base.clone();
    bad_hash.hash_algorithm = "sha-512".to_owned();
    assert_eq!(
        validate_world_facts(&bad_hash, &platform, None),
        Err(WorldFactsRefusal::UnsupportedHashAlgorithm(
            "sha-512".to_owned()
        ))
    );

    let mut blank_world = base.clone();
    blank_world.world = "   ".to_owned();
    assert_eq!(
        validate_world_facts(&blank_world, &platform, None),
        Err(WorldFactsRefusal::EmptyField("world"))
    );

    let mut blank_ruleset = base.clone();
    blank_ruleset.ruleset = "\t\n".to_owned();
    assert_eq!(
        validate_world_facts(&blank_ruleset, &platform, None),
        Err(WorldFactsRefusal::EmptyField("ruleset"))
    );

    assert_eq!(
        validate_world_facts(&base, &platform, Some(1)),
        Err(WorldFactsRefusal::EpochNotForward {
            previous: 1,
            offered: 1,
        })
    );

    let mut bad_expiry = base.clone();
    bad_expiry.expires_at = Some(bad_expiry.issued_at);
    assert_eq!(
        validate_world_facts(&bad_expiry, &platform, None),
        Err(WorldFactsRefusal::ExpiryNotAfterIssue)
    );

    let mut empty_caps = base.clone();
    empty_caps.exercised_capabilities.clear();
    assert_eq!(
        validate_world_facts(&empty_caps, &platform, None),
        Err(WorldFactsRefusal::EmptyList("exercised_capabilities"))
    );

    let mut dup_caps = base.clone();
    dup_caps.exercised_capabilities.push("chat.say".to_owned());
    assert_eq!(
        validate_world_facts(&dup_caps, &platform, None),
        Err(WorldFactsRefusal::DuplicateEntry("chat.say".to_owned()))
    );

    let mut unknown_cap = base.clone();
    unknown_cap
        .exercised_capabilities
        .push("teleport.anywhere".to_owned());
    assert_eq!(
        validate_world_facts(&unknown_cap, &platform, None),
        Err(WorldFactsRefusal::UnknownCapability(
            "teleport.anywhere".to_owned()
        ))
    );

    let mut unoffered_cap = base.clone();
    unoffered_cap
        .exercised_capabilities
        .push("layout.self".to_owned());
    assert_eq!(
        validate_world_facts(&unoffered_cap, &platform, None),
        Err(WorldFactsRefusal::CapabilityNotOffered(
            "layout.self".to_owned()
        ))
    );

    let mut uppercase_digest = base.clone();
    uppercase_digest.platform_digest = base.platform_digest.to_ascii_uppercase();
    assert_eq!(
        validate_world_facts(&uppercase_digest, &platform, None),
        Err(WorldFactsRefusal::MalformedPlatformDigest)
    );

    let mut mismatched_digest = base;
    mismatched_digest.platform_digest = "0".repeat(64);
    assert_eq!(
        validate_world_facts(&mismatched_digest, &platform, None),
        Err(WorldFactsRefusal::PlatformDigestMismatch)
    );
    Ok(())
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_canonical_bytes_roundtrip_digest_determinism_and_trailing_rejection(
        world in "[a-z0-9-]{1,24}",
        ruleset in "[a-z0-9-]{1,24}",
        epoch in 1_u64..=10_000,
        issued_at in 1_000_u64..=2_000_000_000,
        ttl in prop::option::of(1_u64..=86_400),
        policy in arb_policy(),
        trailing_byte in any::<u8>(),
    ) {
        let platform = sample_platform();
        let mut record = sample_facts(&platform, 17);
        record.world = world;
        record.ruleset = ruleset;
        record.epoch = epoch;
        record.issued_at = issued_at;
        record.expires_at = ttl.map(|d| issued_at.saturating_add(d));
        record.persistence_policy = policy;

        let encoded = record.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&encoded), Ok(record.clone()));
        prop_assert_eq!(hex_encode(&record.digest_bytes()), record.digest());

        let mut with_trailing = encoded;
        with_trailing.push(trailing_byte);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&with_trailing),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
    }

    #[test]
    fn prop_signed_world_facts_wire_roundtrip_and_single_bit_tamper_detection(
        seed in 1_u8..=250,
        epoch in 1_u64..=1_000,
        sig_byte_idx in 0_usize..64,
        bit_shift in 0_u8..8,
    ) {
        let platform = sample_platform();
        let key = operator_key(seed);
        let mut record = sample_facts(&platform, seed);
        record.epoch = epoch;

        let signed = SignedWorldFacts::sign(record, &key);
        let wire = signed.to_bytes();
        let Ok(decoded) = SignedWorldFacts::from_bytes(&wire) else {
            return Err(TestCaseError::fail("SignedWorldFacts::from_bytes failed"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        // Flipping any single bit in the 64-byte signature must fail verification.
        let mut forged = wire;
        forged[sig_byte_idx] ^= 1_u8 << bit_shift;
        let Ok(decoded_forged) = SignedWorldFacts::from_bytes(&forged) else {
            return Err(TestCaseError::fail("forged signature should still decode structurally"));
        };
        prop_assert_eq!(
            decoded_forged.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn prop_epoch_monotonicity_and_expiry_after_issue_boundary(
        previous_epoch in 0_u64..=10_000,
        offered_epoch in 0_u64..=10_000,
        issued_at in 1_000_u64..=100_000,
        expires_at in 0_u64..=200_000,
    ) {
        let platform = sample_platform();
        let mut record = sample_facts(&platform, 23);
        record.epoch = offered_epoch;
        record.issued_at = issued_at;
        record.expires_at = Some(expires_at);

        let res = validate_world_facts(&record, &platform, Some(previous_epoch));
        if offered_epoch <= previous_epoch {
            prop_assert_eq!(
                res,
                Err(WorldFactsRefusal::EpochNotForward {
                    previous: previous_epoch,
                    offered: offered_epoch,
                })
            );
        } else if expires_at <= issued_at {
            prop_assert_eq!(res, Err(WorldFactsRefusal::ExpiryNotAfterIssue));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn prop_exercised_subset_of_offered_admitted_and_duplicates_refused(
        mask in 1_u8..=7,
        dup_idx in 0_usize..3,
    ) {
        let platform = sample_platform();
        let candidates = ["chat.say", "records.read", "world.info"];
        let selected: Vec<String> = candidates
            .iter()
            .enumerate()
            .filter(|&(i, _)| ((mask >> i) & 1) == 1)
            .map(|(_, &name)| name.to_owned())
            .collect();

        let mut record = sample_facts(&platform, 29);
        record.exercised_capabilities = selected.clone();
        prop_assert_eq!(validate_world_facts(&record, &platform, None), Ok(()));

        // Duplicating any selected entry must fail with DuplicateEntry.
        let dup_target = selected[dup_idx % selected.len()].clone();
        record.exercised_capabilities.push(dup_target.clone());
        prop_assert_eq!(
            validate_world_facts(&record, &platform, None),
            Err(WorldFactsRefusal::DuplicateEntry(dup_target))
        );
    }
}
