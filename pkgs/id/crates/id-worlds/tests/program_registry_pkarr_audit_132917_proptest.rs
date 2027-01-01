//! Property-based and boundary audit tests for `id_worlds::program_registry_pkarr`.
//!
//! Additive audit suite verifying canonical TXT pointer encoding/decoding,
//! packet-budget bounds, Ed25519 signing/resolution author binding, and
//! manifest-to-bundle `check_fetched` identity verification.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{MAX_NAME_BYTES, ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched,
    resolve_pointers, sign_pointers,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn hex_digest_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| encode_hex(&bytes))
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,31}"
}

fn pointer_for_key(
    key: &SigningKey,
    name: String,
    version: u64,
    content_hash: String,
) -> GalleryPkarrPointer {
    GalleryPkarrPointer {
        author: encode_hex(key.verifying_key().as_bytes()),
        name,
        version,
        content_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_encode_decode_roundtrip_and_budget(
        seed in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in any::<u64>(),
        content_hash in hex_digest_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pointer = pointer_for_key(&key, name, version, content_hash);

        let encoded = match pointer.encode() {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "valid pointer failed to encode: {err}");
                return Ok(());
            }
        };

        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        prop_assert!(encoded.starts_with("v=1;author="));

        let decoded = match GalleryPkarrPointer::decode(&encoded) {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "encoded pointer failed to decode: {err}");
                return Ok(());
            }
        };

        prop_assert_eq!(&decoded, &pointer);
        prop_assert_eq!(decoded.identity(), pointer.identity());
    }

    #[test]
    fn prop_decode_refuses_malformed_and_separator_names(
        seed in any::<[u8; 32]>(),
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        version in any::<u64>(),
        content_hash in hex_digest_strategy(),
        bad_ver in 2u32..=99u32,
        sep in prop_oneof![Just(';'), Just('=')],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let bad_name = format!("{prefix}{sep}{suffix}");
        let bad_pointer = pointer_for_key(&key, bad_name, version, content_hash.clone());
        prop_assert!(bad_pointer.encode().is_err());

        let valid_pointer = pointer_for_key(&key, prefix, version, content_hash);
        let encoded = match valid_pointer.encode() {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "valid pointer failed to encode: {err}");
                return Ok(());
            }
        };

        let with_extra = format!("{encoded};extra=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_extra).is_err());

        let with_dup_v = format!("{encoded};v=1");
        prop_assert!(GalleryPkarrPointer::decode(&with_dup_v).is_err());

        let wrong_version = encoded.replacen("v=1;", &format!("v={bad_ver};"), 1);
        prop_assert!(GalleryPkarrPointer::decode(&wrong_version).is_err());

        let missing_version = encoded.strip_prefix("v=1;").unwrap_or("");
        prop_assert!(GalleryPkarrPointer::decode(missing_version).is_err());
    }

    #[test]
    fn prop_sign_and_resolve_roundtrip_and_author_binding(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        base_name in "[a-z][a-z0-9]{0,15}",
        version_a in any::<u64>(),
        version_b in any::<u64>(),
        hash_a in hex_digest_strategy(),
        hash_b in hex_digest_strategy(),
        timestamp_us in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let p1 = pointer_for_key(&key_a, format!("{base_name}-one"), version_a, hash_a);
        let p2 = pointer_for_key(&key_a, format!("{base_name}-two"), version_b, hash_b);

        let item = match sign_pointers(&key_a, &[p1.clone(), p2.clone()], timestamp_us) {
            Ok(signed) => signed,
            Err(err) => {
                prop_assert!(false, "sign_pointers failed for valid pointers: {err}");
                return Ok(());
            }
        };

        let payload = item.to_relay_payload();
        let resolved = match resolve_pointers(&key_a.verifying_key().to_bytes(), &payload) {
            Ok(res) => res,
            Err(err) => {
                prop_assert!(false, "resolve_pointers failed for own key: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(resolved.0, timestamp_us);
        prop_assert_eq!(resolved.1, vec![p1.clone(), p2]);

        // Wrong author key must fail verification.
        prop_assert!(resolve_pointers(&key_b.verifying_key().to_bytes(), &payload).is_err());

        // Duplicate program name in one packet must be refused.
        prop_assert!(sign_pointers(&key_a, &[p1.clone(), p1.clone()], timestamp_us).is_err());

        // Signing another author's pointer must be refused.
        prop_assert!(sign_pointers(&key_b, &[p1], timestamp_us).is_err());
    }

    #[test]
    fn prop_from_manifest_and_check_fetched_identity_binding(
        seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{0,20}",
        version in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let bundle = match export(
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
        ) {
            Ok(exported) => exported,
            Err(err) => {
                prop_assert!(false, "bundle export failed: {err}");
                return Ok(());
            }
        };

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert!(check_fetched(&pointer, &bundle).is_ok());

        let mut wrong_version = pointer.clone();
        wrong_version.version = version.wrapping_add(1);
        prop_assert!(check_fetched(&wrong_version, &bundle).is_err());

        let mut wrong_name = pointer.clone();
        wrong_name.name = format!("{name}-alt");
        prop_assert!(check_fetched(&wrong_name, &bundle).is_err());

        let mut wrong_hash = pointer;
        let replacement = if wrong_hash.content_hash.starts_with('0') {
            "1"
        } else {
            "0"
        };
        wrong_hash.content_hash.replace_range(0..1, replacement);
        prop_assert!(check_fetched(&wrong_hash, &bundle).is_err());
    }
}

#[test]
fn empty_pointer_slice_and_oversized_txt_refused() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    assert_eq!(GALLERY_RECORD_LABEL, "_idg");
    assert!(sign_pointers(&key, &[], 0).is_err());
    assert!(resolve_pointers(&key.verifying_key().to_bytes(), &[]).is_err());

    let oversized = "a".repeat(PKARR_MAX_PACKET_BYTES + 1);
    assert!(GalleryPkarrPointer::decode(&oversized).is_err());
}

#[test]
fn max_name_len_and_u64_max_version_fit_packet_budget() -> Result<(), Box<dyn std::error::Error>> {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let pointer = GalleryPkarrPointer {
        author: encode_hex(key.verifying_key().as_bytes()),
        name: "n".repeat(MAX_NAME_BYTES),
        version: u64::MAX,
        content_hash: "ab".repeat(32),
    };

    let encoded = pointer.encode()?;
    assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
    let decoded = GalleryPkarrPointer::decode(&encoded)?;
    assert_eq!(decoded, pointer);

    let item = sign_pointers(&key, std::slice::from_ref(&pointer), u64::MAX)?;
    let (ts, resolved) =
        resolve_pointers(&key.verifying_key().to_bytes(), &item.to_relay_payload())?;
    assert_eq!(ts, u64::MAX);
    assert_eq!(resolved, vec![pointer]);
    Ok(())
}
