//! Property-based invariant tests for `program_registry_pkarr` (#20785).
//!
//! Exercises `GalleryPkarrPointer::{encode, decode, identity}` canonical
//! round-trips, separator/budget/duplicate-field refusals, and multi-pointer
//! `sign_pointers` / `resolve_pointers` cryptographic verification and tamper
//! rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, resolve_pointers,
    sign_pointers,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}".prop_map(String::from)
}

proptest! {
    #[test]
    fn gallery_pkarr_pointer_encode_decode_roundtrip_and_refusals(
        author_seed in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        content_hash in hex64_strategy(),
        bad_sep in prop_oneof![Just(';'), Just('=')],
    ) {
        prop_assert_eq!(GALLERY_RECORD_LABEL, "_idg");

        // The author must be a valid Ed25519 public key, not arbitrary
        // hex: `check_identity` parses it as a `VerifyingKey`.
        let author = encode_hex(&SigningKey::from_bytes(&author_seed).verifying_key().to_bytes());

        let ptr = GalleryPkarrPointer {
            author: author.clone(),
            name: name.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let encoded = match ptr.encode() {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "valid GalleryPkarrPointer::encode failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);

        let decoded = match GalleryPkarrPointer::decode(&encoded) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "valid GalleryPkarrPointer::decode failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded, &ptr);
        prop_assert_eq!(decoded.identity(), ptr.identity());

        // Names carrying ';' or '=' are refused by encode().
        let bad_ptr = GalleryPkarrPointer {
            author,
            name: format!("{name}{bad_sep}x"),
            version,
            content_hash,
        };
        prop_assert!(bad_ptr.encode().is_err());

        // Unknown field, duplicate version tag, and oversized payloads are refused by decode().
        let with_extra = format!("{encoded};extra=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_extra).is_err());

        let with_dup_v = format!("{encoded};v=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_dup_v).is_err());

        let oversized = format!("{encoded}{}", "a".repeat(PKARR_MAX_PACKET_BYTES));
        prop_assert!(GalleryPkarrPointer::decode(&oversized).is_err());
    }

    #[test]
    fn sign_and_resolve_pointers_roundtrip_and_security_refusals(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        names in prop::collection::btree_set(safe_name_strategy(), 1..=3),
        versions in prop::collection::vec(any::<u64>(), 3),
        hashes in prop::collection::vec(hex64_strategy(), 3),
        timestamp_us in any::<u64>(),
        flip_idx in 0_usize..512_usize,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();
        let author_a = encode_hex(&pub_a);
        let author_b = encode_hex(&pub_b);

        let pointers: Vec<GalleryPkarrPointer> = names
            .iter()
            .enumerate()
            .map(|(i, name)| GalleryPkarrPointer {
                author: author_a.clone(),
                name: name.clone(),
                version: versions[i],
                content_hash: hashes[i].clone(),
            })
            .collect();

        // Empty pointer slice is refused.
        prop_assert!(sign_pointers(&key_a, &[], timestamp_us).is_err());

        // Duplicate program names are refused.
        let dup_list = vec![pointers[0].clone(), pointers[0].clone()];
        prop_assert!(sign_pointers(&key_a, &dup_list, timestamp_us).is_err());

        // Foreign-authored pointer is refused.
        if author_a != author_b {
            let mut foreign = pointers[0].clone();
            foreign.author = author_b;
            prop_assert!(sign_pointers(&key_a, &[foreign], timestamp_us).is_err());
        }

        // Valid multi-pointer packet signs and resolves back identically.
        let item = match sign_pointers(&key_a, &pointers, timestamp_us) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "valid sign_pointers failed: {err:?}");
                return Ok(());
            }
        };
        let payload = item.to_relay_payload();
        match resolve_pointers(&pub_a, &payload) {
            Ok((resolved_ts, resolved_ptrs)) => {
                prop_assert_eq!(resolved_ts, timestamp_us);
                prop_assert_eq!(resolved_ptrs, pointers);
            }
            Err(err) => prop_assert!(false, "valid resolve_pointers failed: {err:?}"),
        }

        // Wrong verifying key must refuse.
        if pub_a != pub_b {
            prop_assert!(resolve_pointers(&pub_b, &payload).is_err());
        }

        // Any single-byte tamper in the relay payload must refuse.
        if !payload.is_empty() {
            let mut tampered = payload;
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= flip_mask;
            prop_assert!(resolve_pointers(&pub_a, &tampered).is_err());
        }
    }
}
