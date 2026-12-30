//! Property-based tests for `id_sync::federation::slices::b05_signer_binding` (Refs #10208, #9110).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn arb_identity() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,12}"
}

proptest! {
    #[test]
    fn registry_bind_idempotence_collision_refusal_and_retire_invariants(
        id_a in arb_identity(),
        id_b in arb_identity(),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(key_a != key_b);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        // Bind key_a to id_a; re-binding the same pair is idempotent.
        prop_assert_eq!(reg.bind(&id_a, key_a), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, key_a), Ok(()));
        prop_assert_eq!(reg.len(), 1);
        prop_assert_eq!(reg.key_count_for(&id_a), 1);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.has_identity(&id_a));
        prop_assert!(reg.is_bound(&id_a, &key_a));
        prop_assert_eq!(reg.identity_for(&key_a), Some(id_a.as_str()));

        // Binding key_a to a different identity id_b is refused with IdentityMismatch.
        let collision = reg.bind(&id_b, key_a);
        // Result<_, BindingError> is not Copy; compare by reference so the
        // value remains usable below.
        prop_assert_eq!(
            &collision,
            &Err(BindingError::IdentityMismatch {
                claimed: id_b.clone(),
                bound_to: id_a.clone(),
                key_fingerprint: key_fingerprint(&key_a),
            })
        );
        if let Err(err) = collision {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "identity_mismatch");
        }

        // Binding a second key key_b to the same identity id_a supports rotation overlap.
        prop_assert_eq!(reg.bind(&id_a, key_b), Ok(()));
        prop_assert_eq!(reg.len(), 2);
        prop_assert_eq!(reg.key_count_for(&id_a), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);

        // Retiring id_a removes both keys and leaves registry empty.
        prop_assert_eq!(reg.retire_identity(&id_a), 2);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(reg.is_empty());
        prop_assert!(!reg.has_identity(&id_a));
        prop_assert_eq!(reg.identity_for(&key_a), None);
    }

    #[test]
    fn verify_bound_signature_accepts_bound_key_and_rejects_unbound_mismatch_and_tampering(
        id_a in arb_identity(),
        id_b in arb_identity(),
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(id_a != id_b);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();
        let fp = key_fingerprint(&vk);

        prop_assert_eq!(fp.len(), 64);
        prop_assert!(fp.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        // Empty registry fails closed with UnboundKey even for a valid signature.
        let mut reg = BindingRegistry::new();
        let unbound = verify_bound_signature(&reg, &id_a, &vk, &preimage, &sig);
        prop_assert_eq!(
            &unbound,
            &Err(BindingError::UnboundKey {
                key_fingerprint: fp.clone(),
            })
        );
        if let Err(err) = unbound {
            prop_assert!(err.is_identity_failure());
            prop_assert_eq!(err.label(), "unbound_key");
        }

        // Bind vk to id_a: claiming id_a succeeds, claiming id_b fails with IdentityMismatch.
        prop_assert_eq!(reg.bind(&id_a, vk), Ok(()));
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &vk, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: id_a.clone(),
                key_fingerprint: fp.clone(),
            })
        );
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_b, &vk, &preimage, &sig),
            Err(BindingError::IdentityMismatch {
                claimed: id_b,
                bound_to: id_a.clone(),
                key_fingerprint: fp,
            })
        );

        // Tampering with signature fails with BadSignature (not an identity failure).
        let mut bad_sig = sig;
        bad_sig[0] ^= 0xff;
        let bad = verify_bound_signature(&reg, &id_a, &vk, &preimage, &bad_sig);
        prop_assert_eq!(&bad, &Err(BindingError::BadSignature));
        if let Err(err) = bad {
            prop_assert!(!err.is_identity_failure());
            prop_assert_eq!(err.label(), "bad_signature");
        }
    }

    #[test]
    fn verify_signature_presence_accepts_valid_and_rejects_tampered_message(
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&preimage).to_bytes();

        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        let mut altered = preimage;
        altered[0] ^= 0x01;
        prop_assert_eq!(
            verify_signature_presence(&vk, &altered, &sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn legacy_preimage_v1_omits_empty_after_and_preserves_field_order(
        author in "[0-9a-f]{8,16}",
        seq in 1u64..10_000,
        prev in "[0-9a-f]{0,16}",
        kind in "[a-z_]{3,12}",
        after in prop::collection::vec("[0-9a-f]{8}", 0..4),
    ) {
        let payload = serde_json::json!({"ok": true});
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &payload,
            after: &after,
        };
        let bytes1 = legacy_preimage_v1(&legacy)
            .map_err(|err| TestCaseError::fail(format!("legacy_preimage_v1 failed: {err}")))?;
        let bytes2 = legacy_preimage_v1(&legacy)
            .map_err(|err| TestCaseError::fail(format!("legacy_preimage_v1 repeat failed: {err}")))?;
        prop_assert_eq!(&bytes1, &bytes2);

        let text = String::from_utf8(bytes1)
            .map_err(|err| TestCaseError::fail(format!("utf8 failed: {err}")))?;
        prop_assert_eq!(text.contains("\"after\":"), !after.is_empty());

        let i_author = text.find("\"author\":");
        let i_seq = text.find("\"seq\":");
        let i_prev = text.find("\"prev\":");
        let i_kind = text.find("\"kind\":");
        let i_body = text.find("\"body\":");
        prop_assert!(i_author < i_seq && i_seq < i_prev && i_prev < i_kind && i_kind < i_body);
    }
}
