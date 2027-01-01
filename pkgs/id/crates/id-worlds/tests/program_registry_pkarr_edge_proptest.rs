//! Property-based edge-case tests for `id_worlds::program_registry_pkarr`.
//!
//! Covers canonical pointer TXT encoding/decoding, separator and malformed
//! field rejection, multi-pointer signing and resolution, author/duplicate
//! refusal, and arbitrary corrupt relay payload rejection.

use ed25519_dalek::SigningKey;
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, resolve_pointers, sign_pointers,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn hex32_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| encode_hex(&bytes))
}

/// A valid author key: pointer encode/decode run `check_identity`
/// (program_bundle.rs), which requires the author to parse as an Ed25519
/// verifying key, which arbitrary 32-byte hex usually is not, so derive
/// it from a signing-key seed.
fn author_key_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>()
        .prop_map(|seed| encode_hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes()))
}

fn safe_program_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,30}"
}

fn valid_pointer_for_author(author: String) -> impl Strategy<Value = GalleryPkarrPointer> {
    (safe_program_name_strategy(), any::<u64>(), hex32_strategy()).prop_map(
        move |(name, version, content_hash)| GalleryPkarrPointer {
            author: author.clone(),
            name,
            version,
            content_hash,
        },
    )
}

proptest! {
    #[test]
    fn pointer_encode_decode_roundtrip_and_separator_rejection(
        author in author_key_strategy(),
        name in safe_program_name_strategy(),
        version in any::<u64>(),
        content_hash in hex32_strategy(),
        sep in prop_oneof![Just(';'), Just('=')],
        bad_version in 2u32..1000u32,
    ) {
        let pointer = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let encoded = match pointer.encode() {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "valid pointer failed encode: {err}");
                return Ok(());
            }
        };
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        let decoded = match GalleryPkarrPointer::decode(&encoded) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "encoded pointer failed decode: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded, pointer);

        let mut bad_sep_pointer = GalleryPkarrPointer {
            author,
            name: format!("{name}{sep}tail"),
            version,
            content_hash,
        };
        prop_assert!(bad_sep_pointer.encode().is_err());

        bad_sep_pointer.name = name;
        let wrong_v = encoded.replacen("v=1", &format!("v={bad_version}"), 1);
        prop_assert!(GalleryPkarrPointer::decode(&wrong_v).is_err());

        let oversized = format!("{encoded};pad={}", "x".repeat(PKARR_MAX_PACKET_BYTES));
        prop_assert!(GalleryPkarrPointer::decode(&oversized).is_err());
    }

    #[test]
    fn sign_and_resolve_pointers_roundtrip_and_tamper_rejection(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        timestamp_us in 1u64..u64::MAX,
        v1 in any::<u64>(),
        v2 in any::<u64>(),
        h1 in hex32_strategy(),
        h2 in hex32_strategy(),
        flip_idx in 0usize..512usize,
    ) {
        prop_assume!(key_bytes != other_key_bytes);
        let key = SigningKey::from_bytes(&key_bytes);
        let other = SigningKey::from_bytes(&other_key_bytes);
        let author = encode_hex(key.verifying_key().as_bytes());
        let pointers = vec![
            GalleryPkarrPointer {
                author: author.clone(),
                name: "alpha-prog".to_owned(),
                version: v1,
                content_hash: h1,
            },
            GalleryPkarrPointer {
                author,
                name: "beta-prog".to_owned(),
                version: v2,
                content_hash: h2,
            },
        ];

        let item = match sign_pointers(&key, &pointers, timestamp_us) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "sign_pointers failed: {err}");
                return Ok(());
            }
        };
        let payload = item.to_relay_payload();
        let pubkey = key.verifying_key().to_bytes();

        let (resolved_ts, resolved_ptrs) = match resolve_pointers(&pubkey, &payload) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "resolve_pointers failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, pointers);

        let wrong_pubkey = other.verifying_key().to_bytes();
        prop_assert!(resolve_pointers(&wrong_pubkey, &payload).is_err());

        if !payload.is_empty() {
            let mut tampered = payload;
            let idx = flip_idx % tampered.len();
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 0x01;
            }
            prop_assert!(resolve_pointers(&pubkey, &tampered).is_err());
        }
    }

    #[test]
    fn sign_pointers_rejects_empty_duplicate_name_or_mismatched_author(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        timestamp_us in 1u64..u64::MAX,
        name in safe_program_name_strategy(),
        v1 in any::<u64>(),
        v2 in any::<u64>(),
        h1 in hex32_strategy(),
        h2 in hex32_strategy(),
    ) {
        prop_assume!(key_bytes != other_key_bytes);
        let key = SigningKey::from_bytes(&key_bytes);
        let other = SigningKey::from_bytes(&other_key_bytes);
        let author = encode_hex(key.verifying_key().as_bytes());
        let other_author = encode_hex(other.verifying_key().as_bytes());

        prop_assert!(sign_pointers(&key, &[], timestamp_us).is_err());

        let dup_a = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version: v1,
            content_hash: h1.clone(),
        };
        let dup_b = GalleryPkarrPointer {
            author,
            name: name.clone(),
            version: v2,
            content_hash: h2,
        };
        prop_assert!(sign_pointers(&key, &[dup_a, dup_b], timestamp_us).is_err());

        let mismatched = GalleryPkarrPointer {
            author: other_author,
            name,
            version: v1,
            content_hash: h1,
        };
        prop_assert!(sign_pointers(&key, &[mismatched], timestamp_us).is_err());
    }

    #[test]
    fn decode_rejects_duplicate_missing_or_unknown_fields(
        author in hex32_strategy(),
        extra_key in "[a-z]{3,8}",
        extra_val in "[a-z0-9]{1,8}",
        pointer in author_key_strategy().prop_flat_map(valid_pointer_for_author),
    ) {
        let encoded = match pointer.encode() {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "valid pointer failed encode: {err}");
                return Ok(());
            }
        };
        let unknown = format!("{encoded};{extra_key}={extra_val}");
        prop_assert!(GalleryPkarrPointer::decode(&unknown).is_err());

        let duplicate_author = format!("{encoded};author={author}");
        prop_assert!(GalleryPkarrPointer::decode(&duplicate_author).is_err());

        let missing_hash = encoded
            .split(';')
            .filter(|part| !part.starts_with("hash="))
            .collect::<Vec<_>>()
            .join(";");
        prop_assert!(GalleryPkarrPointer::decode(&missing_hash).is_err());
    }

    #[test]
    fn resolve_pointers_rejects_arbitrary_corrupt_relay_payloads(
        pubkey in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assert!(resolve_pointers(&pubkey, &payload).is_err());
    }
}
