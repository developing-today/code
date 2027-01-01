//! Property-based tests for `id_sync::federation::slices::b05_signer_binding` (Refs #10208).
//!
//! Covers key fingerprint injectivity, `BindingRegistry` idempotence/conflict/rotation/retirement
//! invariants, `verify_bound_signature` identity-before-crypto precedence, and `legacy_preimage_v1`
//! wire determinism and empty-`after` omission.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn key_bytes_strategy() -> impl Strategy<Value = [u8; ED25519_PUBLIC_KEY_LEN]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_char_lowercase_hex_and_injective(
        k1 in key_bytes_strategy(),
        k2 in key_bytes_strategy(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(fp1 == fp2, k1 == k2);
    }

    #[test]
    fn registry_bind_idempotence_conflict_and_multi_key_rotation(
        id_a in ident_strategy(),
        id_b in ident_strategy(),
        k1 in key_bytes_strategy(),
        k2 in key_bytes_strategy(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(k1 != k2);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &k1));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));

        prop_assert_eq!(reg.bind(&id_a, k2), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        let conflict = reg.bind(&id_b, k1);
        prop_assert_eq!(
            conflict,
            Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(reg.len(), 2);
        prop_assert!(!reg.has_identity(&id_b));
        prop_assert_eq!(reg.identity_for(&k1), Some(id_a.as_str()));
    }

    #[test]
    fn registry_retire_identity_removes_all_keys_and_preserves_others(
        id_a in ident_strategy(),
        id_b in ident_strategy(),
        keys_a in prop::collection::hash_set(key_bytes_strategy(), 1..5),
        keys_b in prop::collection::hash_set(key_bytes_strategy(), 1..5),
    ) {
        prop_assume!(id_a != id_b);

        let mut reg = BindingRegistry::new();
        for &k in &keys_a {
            prop_assert_eq!(reg.bind(&id_a, k), Ok(()));
        }
        let mut bound_b = 0usize;
        for &k in &keys_b {
            if !keys_a.contains(&k) {
                prop_assert_eq!(reg.bind(&id_b, k), Ok(()));
                bound_b += 1;
            }
        }
        prop_assume!(bound_b > 0);

        prop_assert_eq!(reg.key_count_for(&id_a), keys_a.len());
        prop_assert_eq!(reg.key_count_for(&id_b), bound_b);
        prop_assert_eq!(reg.distinct_identity_count(), 2);

        let removed = reg.retire_identity(&id_a);
        prop_assert_eq!(removed, keys_a.len());
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.key_count_for(&id_a), 0);
        prop_assert_eq!(reg.key_count_for(&id_b), bound_b);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
    }

    #[test]
    fn verify_bound_signature_precedence_and_roundtrip(
        seed in key_bytes_strategy(),
        bound_id in ident_strategy(),
        other_id in ident_strategy(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_bit in 0u8..8u8,
    ) {
        prop_assume!(bound_id != other_id);

        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key().to_bytes();
        let signature = signing_key.sign(&preimage).to_bytes();
        let fp = key_fingerprint(&verifying_key);

        prop_assert_eq!(verify_signature_presence(&verifying_key, &preimage, &signature), Ok(()));

        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &bound_id, &verifying_key, &preimage, &signature);
        let expected_unbound = BindingError::UnboundKey {
            key_fingerprint: fp.clone(),
        };
        prop_assert_eq!(&unbound, &Err(expected_unbound));
        if let Err(err) = unbound {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "unbound_key");
        }

        prop_assert_eq!(reg.bind(&bound_id, verifying_key), Ok(()));

        let mut corrupted = signature;
        corrupted[flip_idx] ^= 1u8 << flip_bit;

        let mismatch = verify_bound_signature(&reg, &other_id, &verifying_key, &preimage, &corrupted);
        let expected_mismatch = BindingError::IdentityMismatch {
            claimed: other_id,
            bound_to: bound_id.clone(),
            key_fingerprint: fp.clone(),
        };
        prop_assert_eq!(&mismatch, &Err(expected_mismatch));
        if let Err(err) = mismatch {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "identity_mismatch");
        }

        let verified = verify_bound_signature(&reg, &bound_id, &verifying_key, &preimage, &signature);
        prop_assert_eq!(
            verified,
            Ok(VerifiedIdentity {
                identity: bound_id.clone(),
                key_fingerprint: fp,
            })
        );

        let bad_sig = verify_bound_signature(&reg, &bound_id, &verifying_key, &preimage, &corrupted);
        prop_assert_eq!(&bad_sig, &Err(BindingError::BadSignature));
        if let Err(err) = bad_sig {
            prop_assert!(!err.is_identity_failure());
            prop_assert_eq!(err.label(), "bad_signature");
        }
    }

    #[test]
    fn legacy_preimage_v1_determinism_and_after_omission(
        author in ident_strategy(),
        seq in any::<u64>(),
        prev in ident_strategy(),
        kind in ident_strategy(),
        body_text in ident_strategy(),
        after in prop::collection::vec(ident_strategy(), 0..4),
    ) {
        let body_val = serde_json::Value::String(body_text);
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes_first = legacy_preimage_v1(&legacy)
            .map_err(|err| TestCaseError::fail(format!("legacy_preimage_v1 failed: {err}")))?;
        let bytes_second = legacy_preimage_v1(&legacy)
            .map_err(|err| TestCaseError::fail(format!("legacy_preimage_v1 failed: {err}")))?;
        prop_assert_eq!(&bytes_first, &bytes_second);

        let parsed: serde_json::Value = serde_json::from_slice(&bytes_first)
            .map_err(|err| TestCaseError::fail(format!("invalid JSON preimage: {err}")))?;
        let Some(obj) = parsed.as_object() else {
            return Err(TestCaseError::fail("legacy_preimage_v1 did not serialize as JSON object"));
        };

        prop_assert_eq!(obj.get("author").and_then(serde_json::Value::as_str), Some(author.as_str()));
        prop_assert_eq!(obj.get("seq").and_then(serde_json::Value::as_u64), Some(seq));
        prop_assert_eq!(obj.get("prev").and_then(serde_json::Value::as_str), Some(prev.as_str()));
        prop_assert_eq!(obj.get("kind").and_then(serde_json::Value::as_str), Some(kind.as_str()));

        if after.is_empty() {
            prop_assert!(!obj.contains_key("after"));
        } else {
            let expected: Vec<serde_json::Value> =
                after.iter().cloned().map(serde_json::Value::String).collect();
            prop_assert_eq!(obj.get("after"), Some(&serde_json::Value::Array(expected)));
        }
    }
}
