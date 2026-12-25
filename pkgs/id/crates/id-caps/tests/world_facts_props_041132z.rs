#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_caps::world_facts`.
//!
//! Verifies `PersistencePolicy` wire-name round-trips, `WorldFacts` and
//! `SignedWorldFacts` canonical encoding/decoding bijectivity, digest
//! determinism, Ed25519 tamper detection, `validate_world_facts` refusal
//! paths, and panic-free decoding of arbitrary byte slices.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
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

fn arb_nonempty_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}"
}

fn arb_key_bytes() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn test_platform(key_bytes: [u8; 32]) -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&key_bytes);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn arb_world_facts() -> impl Strategy<Value = (SigningKey, WorldFacts)> {
    (
        arb_key_bytes(),
        arb_nonempty_label(),
        arb_nonempty_label(),
        any::<u64>(),
        prop::collection::vec(arb_nonempty_label(), 0..=4),
        arb_policy(),
        any::<u64>(),
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            |(key_bytes, world, ruleset, epoch, caps, policy, issued_at, expires_at)| {
                let key = SigningKey::from_bytes(&key_bytes);
                let operator = ProviderIdentity::from_verifying_key(&key.verifying_key());
                let facts = WorldFacts {
                    format_version: WORLD_FACTS_FORMAT_VERSION,
                    hash_algorithm: FACTS_HASH_ALGORITHM.to_string(),
                    world,
                    operator,
                    epoch,
                    ruleset,
                    exercised_capabilities: caps,
                    persistence_policy: policy,
                    platform_digest: "a".repeat(64),
                    issued_at,
                    expires_at,
                };
                (key, facts)
            },
        )
}

proptest! {
    #[test]
    fn persistence_policy_wire_name_round_trips_and_rejects_unknown(
        policy in arb_policy(),
        other in "[a-z0-9_-]{0,24}",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        if other != "ephemeral" && other != "local-durable" && other != "replicated-durable" {
            prop_assert_eq!(PersistencePolicy::from_name(&other), None);
        }
    }

    #[test]
    fn canonical_bytes_and_signed_wire_round_trip_and_detect_tampering(
        (key, facts) in arb_world_facts(),
        flip_idx in 0usize..64,
        flip_bit in 0u8..8,
        extra_byte in any::<u8>(),
    ) {
        let canonical = facts.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&canonical), Ok(facts.clone()));

        let hex_digest = facts.digest();
        prop_assert_eq!(hex_digest.len(), 64);
        prop_assert!(hex_digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        // Trailing byte and truncation must fail with MalformedEncoding.
        let mut with_trailing = canonical.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&with_trailing),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&canonical[..canonical.len() - 1]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        // Signed wire round-trip and signature verification.
        let signed = SignedWorldFacts::sign(facts, &key);
        let wire = signed.to_bytes();
        prop_assert_eq!(wire.len(), 64 + canonical.len());
        prop_assert_eq!(SignedWorldFacts::from_bytes(&wire), Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Truncating below signature length fails closed.
        prop_assert_eq!(
            SignedWorldFacts::from_bytes(&wire[..63]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );

        // Flipping any bit in the signature causes BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx] ^= 1_u8 << flip_bit;
        prop_assert_eq!(bad_sig.verify_signature(), Err(WorldFactsRefusal::BadSignature));

        // Mutating the payload after signing causes BadSignature.
        let mut bad_payload = signed;
        bad_payload.facts.epoch = bad_payload.facts.epoch.wrapping_add(1);
        prop_assert_eq!(bad_payload.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }

    #[test]
    fn validate_world_facts_accepts_valid_subset_and_enforces_refusals(
        op_key_bytes in arb_key_bytes(),
        plat_key_bytes in arb_key_bytes(),
        world in arb_nonempty_label(),
        ruleset in arb_nonempty_label(),
        policy in arb_policy(),
        prev_epoch in 0u64..10_000,
        epoch_delta in 1u64..1_000,
        issued_at in 1_000u64..100_000,
        ttl in 1u64..10_000,
        bad_version in 2u32..100,
        cap_mask in 1usize..8,
    ) {
        let platform = test_platform(plat_key_bytes);
        let op_key = SigningKey::from_bytes(&op_key_bytes);
        let operator = ProviderIdentity::from_verifying_key(&op_key.verifying_key());

        let available = &platform.offered_capabilities;
        let mut chosen = Vec::new();
        for (bit, cap) in available.iter().take(3).enumerate() {
            if (cap_mask & (1 << bit)) != 0 {
                chosen.push(cap.clone());
            }
        }
        if chosen.is_empty() {
            chosen.push(available[0].clone());
        }

        let valid = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_string(),
            world,
            operator,
            epoch: prev_epoch + epoch_delta,
            ruleset,
            exercised_capabilities: chosen,
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        let signed = SignedWorldFacts::sign(valid.clone(), &op_key);
        prop_assert_eq!(signed.verify_and_validate(&platform, Some(prev_epoch)), Ok(()));
        prop_assert_eq!(validate_world_facts(&valid, &platform, None), Ok(()));

        // Refusal: unsupported format version.
        let mut wrong_ver = valid.clone();
        wrong_ver.format_version = bad_version;
        prop_assert_eq!(
            validate_world_facts(&wrong_ver, &platform, None),
            Err(WorldFactsRefusal::UnsupportedFormat(bad_version))
        );

        // Refusal: non-forward epoch.
        prop_assert_eq!(
            validate_world_facts(&valid, &platform, Some(valid.epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: valid.epoch,
                offered: valid.epoch,
            })
        );

        // Refusal: expiry not after issue.
        let mut bad_expiry = valid.clone();
        bad_expiry.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_world_facts(&bad_expiry, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        // Refusal: malformed platform digest.
        let mut malformed_digest = valid.clone();
        malformed_digest.platform_digest = "not-a-digest".to_string();
        prop_assert_eq!(
            validate_world_facts(&malformed_digest, &platform, None),
            Err(WorldFactsRefusal::MalformedPlatformDigest)
        );

        // Refusal: well-formed but mismatched platform digest.
        let mut mismatched_digest = valid.clone();
        let alt_char = if valid.platform_digest.starts_with('0') { '1' } else { '0' };
        mismatched_digest.platform_digest = format!("{alt_char}{}", &valid.platform_digest[1..]);
        prop_assert_eq!(
            validate_world_facts(&mismatched_digest, &platform, None),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );

        // Refusal: duplicate capability entry.
        let mut dup_caps = valid.clone();
        let first_cap = dup_caps.exercised_capabilities[0].clone();
        dup_caps.exercised_capabilities.push(first_cap.clone());
        prop_assert_eq!(
            validate_world_facts(&dup_caps, &platform, None),
            Err(WorldFactsRefusal::DuplicateEntry(first_cap))
        );

        // Refusal: unknown capability.
        let mut unknown_cap = valid;
        unknown_cap
            .exercised_capabilities
            .push("nonexistent.capability.xyz".to_string());
        prop_assert_eq!(
            validate_world_facts(&unknown_cap, &platform, None),
            Err(WorldFactsRefusal::UnknownCapability(
                "nonexistent.capability.xyz".to_string()
            ))
        );
    }

    #[test]
    fn arbitrary_bytes_decode_never_panics_and_reencodes_identically(
        raw in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        if let Ok(decoded) = WorldFacts::from_canonical_bytes(&raw) {
            prop_assert_eq!(decoded.canonical_bytes(), raw.clone());
        }
        if let Ok(decoded) = SignedWorldFacts::from_bytes(&raw) {
            prop_assert_eq!(decoded.to_bytes(), raw);
        }
    }
}
