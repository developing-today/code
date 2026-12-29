//! Property-based invariants for `id_sync::federation::slices::b05_signer_binding`
//! (Refs #10208, #9110, #4406).
//!
//! Strictly additive integration test suite with zero fallible-aborting helpers.
//! Covers `key_fingerprint` lowercase hex bijectivity, `BindingRegistry`
//! idempotence/conflict/multi-key rotation and retirement, `verify_signature_presence`
//! vs `verify_bound_signature` fail-closed separation, identity-before-crypto
//! precedence, `BindingError` metadata, `legacy_preimage_v1` wire stability,
//! and randomized registry trace invariants.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, VerifiedIdentity, key_fingerprint,
    legacy_preimage_v1, verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let fp1 = key_fingerprint(&k1);
        let fp2 = key_fingerprint(&k2);

        prop_assert_eq!(fp1.len(), 64);
        prop_assert!(fp1.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        prop_assert_eq!(k1 == k2, fp1 == fp2);

        let bytes = fp1.as_bytes();
        for (i, &expected) in k1.iter().enumerate() {
            let hi = bytes.get(i.saturating_mul(2)).copied().and_then(hex_nibble);
            let lo = bytes
                .get(i.saturating_mul(2).saturating_add(1))
                .copied()
                .and_then(hex_nibble);
            prop_assert_eq!(hi.zip(lo).map(|(h, l)| (h << 4) | l), Some(expected));
        }
    }

    #[test]
    fn prop_registry_bind_idempotence_conflict_and_multi_key_rotation(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
    ) {
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.is_empty());
        prop_assert_eq!(reg.len(), 0);
        prop_assert_eq!(reg.distinct_identity_count(), 0);

        prop_assert_eq!(reg.bind("alice", k1), Ok(()));
        // Idempotent re-bind.
        prop_assert_eq!(reg.bind("alice", k1), Ok(()));
        prop_assert_eq!(reg.len(), 1);

        // Multi-key rotation for same identity.
        prop_assert_eq!(reg.bind("alice", k2), Ok(()));
        prop_assert_eq!(reg.key_count_for("alice"), 2);
        prop_assert_eq!(reg.distinct_identity_count(), 1);
        prop_assert!(reg.is_bound("alice", &k1));
        prop_assert!(reg.is_bound("alice", &k2));

        // Conflicting bind of k1 to bob fails closed.
        prop_assert_eq!(
            reg.bind("bob", k1),
            Err(BindingError::IdentityMismatch {
                claimed: "bob".to_string(),
                bound_to: "alice".to_string(),
                key_fingerprint: key_fingerprint(&k1),
            })
        );
        prop_assert_eq!(reg.identity_for(&k1), Some("alice"));
        prop_assert!(!reg.is_bound("bob", &k1));

        // Distinct key binds cleanly to bob.
        prop_assert_eq!(reg.bind("bob", k3), Ok(()));
        prop_assert_eq!(reg.len(), 3);
        prop_assert_eq!(reg.distinct_identity_count(), 2);
        prop_assert_eq!(reg.identity_for(&k3), Some("bob"));
    }

    #[test]
    fn prop_retire_identity_removes_only_target_and_allows_rebind(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
    ) {
        prop_assume!(k1 != k2 && k1 != k3 && k2 != k3);

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("alice", k1).is_ok());
        prop_assert!(reg.bind("alice", k2).is_ok());
        prop_assert!(reg.bind("bob", k3).is_ok());

        prop_assert_eq!(reg.retire_identity("alice"), 2);
        prop_assert_eq!(reg.retire_identity("alice"), 0);
        prop_assert!(!reg.has_identity("alice"));
        prop_assert_eq!(reg.key_count_for("alice"), 0);
        prop_assert_eq!(reg.identity_for(&k1), None);
        prop_assert_eq!(reg.identity_for(&k2), None);

        // Bob unaffected.
        prop_assert!(reg.has_identity("bob"));
        prop_assert!(reg.is_bound("bob", &k3));
        prop_assert_eq!(reg.len(), 1);

        // Retired key can be freshly bound to carol.
        prop_assert_eq!(reg.bind("carol", k1), Ok(()));
        prop_assert_eq!(reg.identity_for(&k1), Some("carol"));
    }

    #[test]
    fn prop_verify_signature_presence_vs_bound_signature_fail_closed(
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..64,
    ) {
        let (sk, vk) = key_from_seed(seed);
        let sig = sk.sign(&preimage).to_bytes();

        // Presence check succeeds for valid Ed25519 signature.
        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        // Bound verification on empty registry rejects with UnboundKey.
        let empty = BindingRegistry::new();
        let unbound = verify_bound_signature(&empty, "alice", &vk, &preimage, &sig);
        prop_assert_eq!(
            unbound.clone(),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            })
        );
        if let Err(err) = unbound {
            prop_assert_eq!(err.label(), "unbound_key");
            prop_assert!(err.is_identity_failure());
            prop_assert!(!err.to_string().is_empty());
        }

        // Tampered signature fails presence check with BadSignature.
        let mut bad_sig = sig;
        if let Some(slot) = bad_sig.get_mut(flip_idx) {
            *slot ^= 0xFF;
        }
        let bad = verify_signature_presence(&vk, &preimage, &bad_sig);
        prop_assert_eq!(bad.clone(), Err(BindingError::BadSignature));
        if let Err(err) = bad {
            prop_assert_eq!(err.label(), "bad_signature");
            prop_assert!(!err.is_identity_failure());
        }
    }

    #[test]
    fn prop_verify_bound_signature_impersonation_and_bad_signature_precedence(
        seed in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 1..=96),
        flip_idx in 0usize..64,
    ) {
        let (sk, vk) = key_from_seed(seed);
        let sig = sk.sign(&preimage).to_bytes();
        let mut bad_sig = sig;
        if let Some(slot) = bad_sig.get_mut(flip_idx) {
            *slot ^= 0x01;
        }

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("alice", vk).is_ok());

        // Matching identity + valid signature -> VerifiedIdentity.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: "alice".to_string(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        // Wrong claimed identity fails with IdentityMismatch EVEN when signature is invalid
        // (proving identity binding runs before crypto verification).
        for candidate_sig in [&sig, &bad_sig] {
            let res = verify_bound_signature(&reg, "bob", &vk, &preimage, candidate_sig);
            prop_assert_eq!(
                res.clone(),
                Err(BindingError::IdentityMismatch {
                    claimed: "bob".to_string(),
                    bound_to: "alice".to_string(),
                    key_fingerprint: key_fingerprint(&vk),
                })
            );
            if let Err(err) = res {
                prop_assert_eq!(err.label(), "identity_mismatch");
                prop_assert!(err.is_identity_failure());
            }
        }

        // Right identity + bad signature -> BadSignature.
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // After retiring alice, previously valid signature fails closed as UnboundKey.
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk, &preimage, &sig),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            })
        );
    }

    #[test]
    fn prop_binding_error_labels_display_and_classification(
        id1 in "[a-z0-9_-]{1,12}",
        id2 in "[a-z0-9_-]{1,12}",
        key in any::<[u8; 32]>(),
    ) {
        let fp = key_fingerprint(&key);
        let variants = [
            (BindingError::UnknownIdentity(id1.clone()), "unknown_identity", true),
            (
                BindingError::UnboundKey {
                    key_fingerprint: fp.clone(),
                },
                "unbound_key",
                true,
            ),
            (
                BindingError::IdentityMismatch {
                    claimed: id1,
                    bound_to: id2,
                    key_fingerprint: fp,
                },
                "identity_mismatch",
                true,
            ),
            (BindingError::BadSignature, "bad_signature", false),
        ];

        for (err, expected_label, expected_id_fail) in variants {
            prop_assert_eq!(err.label(), expected_label);
            prop_assert_eq!(err.is_identity_failure(), expected_id_fail);
            prop_assert!(!err.to_string().is_empty());
        }
    }

    #[test]
    fn prop_legacy_preimage_v1_deterministic_and_after_omission(
        seed in any::<[u8; 32]>(),
        seq in 1u64..100_000,
        prev in "[a-f0-9]{0,16}",
        kind in "[a-z_]{1,16}",
        msg in "[a-zA-Z0-9 _-]{0,24}",
        after in prop::collection::vec("[a-f0-9]{4,12}", 0..=4),
    ) {
        let (sk, vk) = key_from_seed(seed);
        let author = key_fingerprint(&vk);
        let body_val = serde_json::json!({ "msg": msg });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_val,
            after: &after,
        };

        let bytes1 = legacy_preimage_v1(&legacy);
        let bytes2 = legacy_preimage_v1(&legacy);
        prop_assert!(bytes1.is_ok());
        if let (Ok(b1), Ok(b2)) = (bytes1, bytes2) {
            prop_assert_eq!(&b1, &b2);
            let text = String::from_utf8(b1.clone());
            prop_assert!(text.is_ok());
            if let Ok(s) = text {
                prop_assert!(s.starts_with("{\"author\":"), "legacy preimage must start with the author field");
                prop_assert_eq!(s.contains("\"after\":"), !after.is_empty());
            }

            // Legacy preimage signs and verifies cleanly through verify_bound_signature.
            let mut reg = BindingRegistry::new();
            prop_assert!(reg.bind(&author, vk).is_ok());
            let sig = sk.sign(&b1).to_bytes();
            prop_assert_eq!(
                verify_bound_signature(&reg, &author, &vk, &b1, &sig),
                Ok(VerifiedIdentity {
                    identity: author,
                    key_fingerprint: key_fingerprint(&vk),
                })
            );
        }
    }

    #[test]
    fn prop_random_registry_trace_invariants(
        ops in prop::collection::vec((0u8..3, 0u8..5, 0u8..8), 1..=40),
    ) {
        let mut reg = BindingRegistry::new();
        for (op, id_tag, key_tag) in ops {
            let id = format!("id-{id_tag}");
            let key = [key_tag; 32];
            if op < 2 {
                let _ = reg.bind(&id, key);
            } else {
                let _ = reg.retire_identity(&id);
            }

            prop_assert_eq!(reg.is_empty(), reg.len() == 0);
            let mut seen_keys: BTreeSet<[u8; 32]> = BTreeSet::new();
            let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
            for b in reg.bindings() {
                prop_assert!(seen_keys.insert(b.verifying_key));
                seen_ids.insert(b.identity.as_str());
                prop_assert_eq!(reg.identity_for(&b.verifying_key), Some(b.identity.as_str()));
                prop_assert!(reg.is_bound(&b.identity, &b.verifying_key));
                prop_assert!(reg.has_identity(&b.identity));
            }
            prop_assert_eq!(reg.distinct_identity_count(), seen_ids.len());
            let total_by_id: usize = seen_ids
                .iter()
                .map(|id_name| reg.key_count_for(id_name))
                .fold(0usize, usize::saturating_add);
            prop_assert_eq!(total_by_id, reg.len());
        }
    }
}
