//! Property-based tests for `id_worlds::program_registry_pkarr` pointer
//! permutation decoding, malformed-field rejections, and Ed25519 signed packet
//! round-trips (Refs #20785).

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, resolve_pointers, sign_pointers,
};
use proptest::prelude::*;

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,24}"
}

proptest! {
    #[test]
    fn decode_accepts_field_permutations_and_rejects_malformed_parts(
        seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        perm_idx in 0_usize..3_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = encode_hex(key.verifying_key().as_bytes());
        let content_hash = encode_hex(&hash_bytes);
        let expected = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version,
            content_hash: content_hash.clone(),
        };

        let fields = [
            "v=1".to_owned(),
            format!("author={author}"),
            format!("name={name}"),
            format!("version={version}"),
            format!("hash={content_hash}"),
        ];
        let reordered = match perm_idx {
            0 => [fields[4].as_str(), fields[3].as_str(), fields[2].as_str(), fields[1].as_str(), fields[0].as_str()],
            1 => [fields[2].as_str(), fields[0].as_str(), fields[4].as_str(), fields[1].as_str(), fields[3].as_str()],
            _ => [fields[1].as_str(), fields[2].as_str(), fields[3].as_str(), fields[4].as_str(), fields[0].as_str()],
        };
        let txt = reordered.join(";");
        prop_assert!(txt.len() <= PKARR_MAX_PACKET_BYTES);

        let decoded = GalleryPkarrPointer::decode(&txt)
            .map_err(|err| TestCaseError::fail(format!("reordered decode failed: {err}")))?;
        prop_assert_eq!(decoded, expected);

        // Trailing semicolon creates an empty part with no '=' and must fail.
        let trailing_semi = format!("{txt};");
        prop_assert!(GalleryPkarrPointer::decode(&trailing_semi).is_err());

        // Missing version tag must fail.
        let missing_v = format!("author={author};name={name};version={version};hash={content_hash}");
        prop_assert!(GalleryPkarrPointer::decode(&missing_v).is_err());

        // Non-u64 version must fail.
        let bad_ver = format!("v=1;author={author};name={name};version=not_a_number;hash={content_hash}");
        prop_assert!(GalleryPkarrPointer::decode(&bad_ver).is_err());

        // Name containing '=' on decode must fail.
        let eq_name = format!("v=1;author={author};name={name}=x;version={version};hash={content_hash}");
        prop_assert!(GalleryPkarrPointer::decode(&eq_name).is_err());
    }

    #[test]
    fn duplicate_fields_on_decode_always_rejected(
        seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        dup_idx in 0_u8..5_u8,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = encode_hex(key.verifying_key().as_bytes());
        let content_hash = encode_hex(&hash_bytes);
        let pointer = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let encoded = pointer
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        let extra = match dup_idx {
            0 => "v=1".to_owned(),
            1 => format!("author={author}"),
            2 => format!("name={name}"),
            3 => format!("version={version}"),
            _ => format!("hash={content_hash}"),
        };
        let duplicated = format!("{encoded};{extra}");
        prop_assert!(GalleryPkarrPointer::decode(&duplicated).is_err());
    }

    #[test]
    fn sign_and_resolve_round_trip_and_reject_tampered_or_wrong_key(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        timestamp_us in 1_u64..10_000_000_000_000_000_u64,
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice = SigningKey::from_bytes(&alice_seed);
        let bob = SigningKey::from_bytes(&bob_seed);
        let alice_pub = alice.verifying_key().to_bytes();
        let bob_pub = bob.verifying_key().to_bytes();

        let pointer = GalleryPkarrPointer {
            author: encode_hex(&alice_pub),
            name,
            version,
            content_hash: encode_hex(&hash_bytes),
        };

        // Signing another author's pointer under Bob's key must be refused.
        prop_assert!(sign_pointers(&bob, &[pointer.clone()], timestamp_us).is_err());

        // Signing under Alice's key and resolving under Alice's key round-trips.
        let item = sign_pointers(&alice, &[pointer.clone()], timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let payload = item.to_relay_payload();
        let (resolved_ts, resolved_ptrs) = resolve_pointers(&alice_pub, &payload)
            .map_err(|err| TestCaseError::fail(format!("resolve_pointers failed: {err}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, vec![pointer]);

        // Resolving Alice's payload under Bob's public key must fail.
        prop_assert!(resolve_pointers(&bob_pub, &payload).is_err());

        // Flipping a byte in the relay payload must fail verification.
        if !payload.is_empty() {
            let mut tampered = payload;
            let last_idx = tampered.len() - 1;
            tampered[last_idx] ^= 0xFF;
            prop_assert!(resolve_pointers(&alice_pub, &tampered).is_err());
        }
    }
}
