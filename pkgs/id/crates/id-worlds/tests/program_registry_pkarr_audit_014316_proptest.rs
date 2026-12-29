//! Property-based audit tests for `id_worlds::program_registry_pkarr`.
//!
//! Producer run: `20261228-014316` (`Gemini`, generic runtime name only).
//! Verifies `GalleryPkarrPointer` encode/decode round-trip, delimiter rejection,
//! Ed25519 signing and resolution, duplicate/author rejection, and bundle verification.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{MAX_NAME_BYTES, ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use proptest::prelude::*;

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn valid_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,31}"
}

proptest! {
    /// Any valid `GalleryPkarrPointer` round-trips identically through `encode`
    /// and `decode`, and fits well within `PKARR_MAX_PACKET_BYTES`.
    #[test]
    fn prop_pointer_encode_decode_roundtrip(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        version in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pointer = GalleryPkarrPointer {
            author: encode_hex(key.verifying_key().as_bytes()),
            name,
            version,
            content_hash: encode_hex(&hash_bytes),
        };

        let Ok(encoded) = pointer.encode() else {
            return Err(TestCaseError::fail("valid pointer failed to encode"));
        };
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);

        let Ok(decoded) = GalleryPkarrPointer::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded pointer failed to decode"));
        };
        prop_assert_eq!(decoded, pointer);
    }

    /// Names containing `;` or `=` are always rejected by `GalleryPkarrPointer::encode`.
    #[test]
    fn prop_pointer_encode_rejects_delimiters(
        seed in any::<[u8; 32]>(),
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        delim in prop_oneof![Just(';'), Just('=')],
        version in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pointer = GalleryPkarrPointer {
            author: encode_hex(key.verifying_key().as_bytes()),
            name: format!("{prefix}{delim}{suffix}"),
            version,
            content_hash: encode_hex(&hash_bytes),
        };
        prop_assert!(pointer.encode().is_err());
    }

    /// Arbitrary strings fed to `GalleryPkarrPointer::decode` never panic, and
    /// any string that succeeds must re-encode to a valid canonical form that
    /// decodes back to the exact same pointer.
    #[test]
    fn prop_pointer_decode_arbitrary_never_panics(raw in ".*") {
        if let Ok(decoded) = GalleryPkarrPointer::decode(&raw) {
            let Ok(reencoded) = decoded.encode() else {
                return Err(TestCaseError::fail("decoded pointer failed to re-encode"));
            };
            let Ok(roundtripped) = GalleryPkarrPointer::decode(&reencoded) else {
                return Err(TestCaseError::fail("re-encoded pointer failed to decode"));
            };
            prop_assert_eq!(&roundtripped, &decoded);
            prop_assert!(decoded.name.len() <= MAX_NAME_BYTES);
        }
    }

    /// `sign_pointers` followed by `resolve_pointers` round-trips the timestamp
    /// and exact pointer list under the signing author's public key, and fails
    /// verification under any distinct public key.
    #[test]
    fn prop_sign_and_resolve_roundtrip_and_wrong_author_rejection(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        names in proptest::collection::btree_set(valid_name_strategy(), 1..=3),
        version in 1u64..10_000u64,
        timestamp_us in 1u64..2_000_000_000_000_000u64,
        hash_bytes in any::<[u8; 32]>(),
    ) {
        let author_key = SigningKey::from_bytes(&author_seed);
        let author_bytes = author_key.verifying_key().to_bytes();
        let author_hex = encode_hex(&author_bytes);
        let content_hash = encode_hex(&hash_bytes);

        let pointers: Vec<GalleryPkarrPointer> = names
            .into_iter()
            .enumerate()
            .map(|(idx, name)| GalleryPkarrPointer {
                author: author_hex.clone(),
                name,
                version: version.saturating_add(idx as u64),
                content_hash: content_hash.clone(),
            })
            .collect();

        let Ok(item) = sign_pointers(&author_key, &pointers, timestamp_us) else {
            return Err(TestCaseError::fail("valid pointers failed to sign"));
        };
        let payload = item.to_relay_payload();

        let Ok((resolved_ts, resolved_ptrs)) = resolve_pointers(&author_bytes, &payload) else {
            return Err(TestCaseError::fail("signed payload failed to resolve"));
        };
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, pointers);

        let other_key = SigningKey::from_bytes(&other_seed);
        let other_bytes = other_key.verifying_key().to_bytes();
        if other_bytes != author_bytes {
            prop_assert!(resolve_pointers(&other_bytes, &payload).is_err());
        }
    }

    /// `sign_pointers` rejects duplicate program names in the same packet.
    #[test]
    fn prop_sign_pointers_rejects_duplicate_names(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        v1 in any::<u64>(),
        v2 in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
        timestamp_us in 1u64..2_000_000_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = encode_hex(key.verifying_key().as_bytes());
        let content_hash = encode_hex(&hash_bytes);

        let p1 = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version: v1,
            content_hash: content_hash.clone(),
        };
        let p2 = GalleryPkarrPointer {
            author,
            name,
            version: v2,
            content_hash,
        };
        prop_assert!(sign_pointers(&key, &[p1, p2], timestamp_us).is_err());
    }

    /// `check_fetched` accepts a freshly exported bundle matching its own
    /// pointer and rejects the bundle when the pointer's version or content hash
    /// is tampered.
    #[test]
    fn prop_check_fetched_accepts_matching_and_rejects_tampered(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        version in 1u64..100_000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(bundle) = export(
            payload,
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
            return Err(TestCaseError::fail("program bundle export failed"));
        };

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert!(check_fetched(&pointer, &bundle).is_ok());

        let mut wrong_version = pointer.clone();
        wrong_version.version = version.wrapping_add(1);
        prop_assert!(check_fetched(&wrong_version, &bundle).is_err());

        let mut wrong_hash = pointer;
        wrong_hash.content_hash = if wrong_hash.content_hash.starts_with('0') {
            format!("f{}", &wrong_hash.content_hash[1..])
        } else {
            format!("0{}", &wrong_hash.content_hash[1..])
        };
        prop_assert!(check_fetched(&wrong_hash, &bundle).is_err());
    }
}
