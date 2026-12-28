//! Property-based tests for `id_worlds::program_registry_pkarr`.
//!
//! Covers canonical `GalleryPkarrPointer::encode`/`decode` round-trips,
//! separator and budget refusal, malformed/duplicate/unknown/missing TXT field
//! rejection, `sign_pointers`/`resolve_pointers` Ed25519 key-binding and
//! duplicate-name enforcement, and `check_fetched` identity matching against
//! exported `ProgramBundle`s.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{MAX_NAME_BYTES, ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use proptest::prelude::*;

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,30}".prop_map(|s| s)
}

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn pointer_encode_decode_round_trips_and_fits_packet_budget(
        seed in key_strategy(),
        hash_bytes in key_strategy(),
        name in safe_name_strategy(),
        version in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let pointer = GalleryPkarrPointer {
            author: encode_hex(signing_key.verifying_key().as_bytes()),
            name,
            version,
            content_hash: encode_hex(&hash_bytes),
        };
        let Ok(encoded) = pointer.encode() else {
            return Err(TestCaseError::fail("valid pointer failed to encode"));
        };
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        prop_assert!(encoded.starts_with("v=1;"));

        let Ok(decoded) = GalleryPkarrPointer::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded pointer failed to decode"));
        };
        prop_assert_eq!(decoded, pointer);
    }

    #[test]
    fn pointer_encode_rejects_txt_separators_and_oversized_names(
        seed in key_strategy(),
        hash_bytes in key_strategy(),
        prefix in "[a-z0-9]{1,10}",
        suffix in "[a-z0-9]{1,10}",
        sep in prop_oneof![Just(';'), Just('=')],
        version in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let author = encode_hex(signing_key.verifying_key().as_bytes());
        let content_hash = encode_hex(&hash_bytes);

        let with_sep = GalleryPkarrPointer {
            author: author.clone(),
            name: format!("{prefix}{sep}{suffix}"),
            version,
            content_hash: content_hash.clone(),
        };
        prop_assert!(with_sep.encode().is_err());

        let too_long = GalleryPkarrPointer {
            author,
            name: "a".repeat(MAX_NAME_BYTES + 1),
            version,
            content_hash,
        };
        prop_assert!(too_long.encode().is_err());
    }

    #[test]
    fn pointer_decode_rejects_bad_version_unknown_or_duplicate_fields(
        seed in key_strategy(),
        hash_bytes in key_strategy(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        bad_v in 2u32..100u32,
        extra_key in "[a-z]{2,8}",
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let pointer = GalleryPkarrPointer {
            author: encode_hex(signing_key.verifying_key().as_bytes()),
            name,
            version,
            content_hash: encode_hex(&hash_bytes),
        };
        let Ok(encoded) = pointer.encode() else {
            return Err(TestCaseError::fail("encode failed"));
        };

        // Wrong version tag.
        let wrong_v = encoded.replacen("v=1;", &format!("v={bad_v};"), 1);
        prop_assert!(GalleryPkarrPointer::decode(&wrong_v).is_err());

        // Duplicate version field.
        let dup_v = format!("{encoded};v=1");
        prop_assert!(GalleryPkarrPointer::decode(&dup_v).is_err());

        // Unknown field (skip canonical field names).
        if !matches!(extra_key.as_str(), "v" | "author" | "name" | "version" | "hash") {
            let unknown = format!("{encoded};{extra_key}=1");
            prop_assert!(GalleryPkarrPointer::decode(&unknown).is_err());
        }

        // Over-budget raw TXT input.
        let oversized = "x".repeat(PKARR_MAX_PACKET_BYTES + 1);
        prop_assert!(GalleryPkarrPointer::decode(&oversized).is_err());
    }

    #[test]
    fn sign_and_resolve_pointers_round_trips_and_enforces_key_and_uniqueness(
        alice_seed in key_strategy(),
        bob_seed in key_strategy(),
        hash_a in key_strategy(),
        hash_b in key_strategy(),
        name_a in safe_name_strategy(),
        name_b in safe_name_strategy(),
        version_a in any::<u64>(),
        version_b in any::<u64>(),
        timestamp_us in 1u64..10_000_000_000_000_000u64,
    ) {
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let alice_bytes = alice.verifying_key().to_bytes();
        let bob_bytes = bob.verifying_key().to_bytes();
        let alice_hex = encode_hex(&alice_bytes);

        // Empty list is always refused.
        prop_assert!(sign_pointers(&alice, &[], timestamp_us).is_err());

        let ptr_a = GalleryPkarrPointer {
            author: alice_hex.clone(),
            name: name_a.clone(),
            version: version_a,
            content_hash: encode_hex(&hash_a),
        };
        let ptr_b = GalleryPkarrPointer {
            author: alice_hex,
            name: name_b.clone(),
            version: version_b,
            content_hash: encode_hex(&hash_b),
        };

        if name_a == name_b {
            prop_assert!(sign_pointers(&alice, &[ptr_a.clone(), ptr_b], timestamp_us).is_err());
        } else {
            let Ok(item) = sign_pointers(&alice, &[ptr_a.clone(), ptr_b.clone()], timestamp_us)
            else {
                return Err(TestCaseError::fail("sign_pointers failed for 2 valid pointers"));
            };
            let payload = item.to_relay_payload();
            let Ok((resolved_ts, resolved)) = resolve_pointers(&alice_bytes, &payload) else {
                return Err(TestCaseError::fail("resolve_pointers failed under alice key"));
            };
            prop_assert_eq!(resolved_ts, timestamp_us);
            prop_assert_eq!(resolved, vec![ptr_a.clone(), ptr_b]);

            // Resolving under a different key must fail.
            if alice_bytes != bob_bytes {
                prop_assert!(resolve_pointers(&bob_bytes, &payload).is_err());
                // Signing alice's pointer under bob's key must fail.
                prop_assert!(sign_pointers(&bob, &[ptr_a], timestamp_us).is_err());
            }
        }
    }

    #[test]
    fn check_fetched_accepts_matching_bundle_and_rejects_mismatched_version_or_payload(
        seed in key_strategy(),
        name in safe_name_strategy(),
        version in 1u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(bundle) = export(
            payload.clone(),
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        ) else {
            return Err(TestCaseError::fail("export failed for valid spec"));
        };

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert!(check_fetched(&pointer, &bundle).is_ok());

        let mut wrong_version = pointer.clone();
        wrong_version.version = version.wrapping_add(1);
        prop_assert!(check_fetched(&wrong_version, &bundle).is_err());

        let mut wrong_hash = pointer;
        let mut flipped = payload;
        flipped[0] ^= 0xff;
        wrong_hash.content_hash = encode_hex(blake3::hash(&flipped).as_bytes());
        prop_assert!(check_fetched(&wrong_hash, &bundle).is_err());
    }
}
