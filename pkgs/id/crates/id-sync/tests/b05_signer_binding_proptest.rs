//! Property-based tests for `b05_signer_binding` (Refs #10208, Refs #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn ascii_ident() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 1..=16)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let fp_a = key_fingerprint(&key_a);
        prop_assert_eq!(fp_a.len(), 64);
        prop_assert!(
            fp_a.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        prop_assert_eq!(fp_a == key_fingerprint(&key_b), key_a == key_b);
    }

    #[test]
    fn binding_registry_idempotency_conflict_and_retirement(
        id_a in ascii_ident(),
        id_b in ascii_ident(),
        key_1 in any::<[u8; 32]>(),
        key_2 in any::<[u8; 32]>(),
        key_3 in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(key_1 != key_2 && key_1 != key_3 && key_2 != key_3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        prop_assert!(reg.bind(&id_a, key_1).is_ok());
        prop_assert!(reg.bind(&id_a, key_1).is_ok());
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert!(reg.is_bound(&id_a, &key_1));
        prop_assert_eq!(reg.identity_for(&key_1), Some(id_a.as_str()));

        let hijack = reg.bind(&id_b, key_1);
        prop_assert_eq!(
            &hijack,
            &Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&key_1),
            })
        );
        if let Err(err) = hijack {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "identity_mismatch");
        }

        prop_assert!(reg.bind(&id_a, key_2).is_ok());
        prop_assert!(reg.bind(&id_b, key_3).is_ok());
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.key_count_for(&id_b), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 2);

        let removed = reg.retire_identity(&id_a);
        prop_assert_eq!(removed, 2);
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert!(reg.has_identity(&id_b));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
    }

    #[test]
    fn bound_signature_enforces_registry_before_crypto_and_rejects_tamper(
        seed in any::<[u8; 32]>(),
        id_owner in ascii_ident(),
        id_other in ascii_ident(),
        preimage in proptest::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(id_owner != id_other);

        let signing_key = SigningKey::from_bytes(&seed);
        let pk = signing_key.verifying_key().to_bytes();
        let sig = signing_key.sign(&preimage).to_bytes();

        prop_assert!(verify_signature_presence(&pk, &preimage, &sig).is_ok());

        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &id_owner, &pk, &preimage, &sig);
        prop_assert_eq!(
            &unbound,
            &Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pk),
            })
        );
        if let Err(err) = unbound {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "unbound_key");
        }

        prop_assert!(reg.bind(&id_owner, pk).is_ok());

        let verified = verify_bound_signature(&reg, &id_owner, &pk, &preimage, &sig);
        match verified {
            Ok(v) => {
                prop_assert_eq!(&v.identity, &id_owner);
                prop_assert_eq!(v.key_fingerprint, key_fingerprint(&pk));
            }
            Err(err) => {
                prop_assert!(false, "bound signature must verify, got {err}");
                return Ok(());
            }
        }

        let mismatch = verify_bound_signature(&reg, &id_other, &pk, &preimage, &sig);
        prop_assert_eq!(
            &mismatch,
            &Err(BindingError::IdentityMismatch {
                claimed: id_other,
                bound_to: id_owner.clone(),
                key_fingerprint: key_fingerprint(&pk),
            })
        );

        let mut bad_sig = sig;
        if let Some(byte) = bad_sig.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        let bad_res = verify_bound_signature(&reg, &id_owner, &pk, &preimage, &bad_sig);
        prop_assert_eq!(&bad_res, &Err(BindingError::BadSignature));
        if let Err(err) = bad_res {
            prop_assert!(!err.is_identity_failure());
            prop_assert_eq!(err.label(), "bad_signature");
        }
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_and_omits_empty_after(
        author in ascii_ident(),
        seq in any::<u64>(),
        prev in ascii_ident(),
        kind in ascii_ident(),
        val in any::<i64>(),
        after in proptest::collection::vec(ascii_ident(), 0..=4),
    ) {
        let body_json = serde_json::json!({ "n": val });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_json,
            after: &after,
        };
        let Ok(bytes_a) = legacy_preimage_v1(&legacy) else {
            prop_assert!(false, "legacy preimage serialization must succeed");
            return Ok(());
        };
        let Ok(bytes_b) = legacy_preimage_v1(&legacy) else {
            prop_assert!(false, "legacy preimage serialization must succeed");
            return Ok(());
        };
        prop_assert_eq!(&bytes_a, &bytes_b);

        let Ok(text) = std::str::from_utf8(&bytes_a) else {
            prop_assert!(false, "JSON preimage must be valid UTF-8");
            return Ok(());
        };
        prop_assert_eq!(text.contains("\"after\":"), !after.is_empty());
    }
}
