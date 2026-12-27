#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, LegacyBodyV1,
    VerifiedIdentity, key_fingerprint, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_identity() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alice".to_string()),
        Just("bob".to_string()),
        Just("carol".to_string()),
        Just("dave".to_string()),
        Just("erin".to_string()),
    ]
}

fn arb_small_key() -> impl Strategy<Value = [u8; ED25519_PUBLIC_KEY_LEN]> {
    (0u8..12u8).prop_map(|b| {
        let mut k = [0u8; ED25519_PUBLIC_KEY_LEN];
        k[0] = b;
        k[31] = b.wrapping_mul(23).wrapping_add(5);
        k
    })
}

#[derive(Debug, Clone)]
enum RegOp {
    Bind(String, [u8; ED25519_PUBLIC_KEY_LEN]),
    Retire(String),
}

fn arb_reg_op() -> impl Strategy<Value = RegOp> {
    prop_oneof![
        (arb_identity(), arb_small_key()).prop_map(|(id, k)| RegOp::Bind(id, k)),
        arb_identity().prop_map(RegOp::Retire),
    ]
}

proptest! {
    #[test]
    fn key_fingerprint_is_64_lowercase_hex_and_injective(
        k1 in prop::array::uniform32(any::<u8>()),
        k2 in prop::array::uniform32(any::<u8>()),
    ) {
        let fp1 = key_fingerprint(&k1);
        prop_assert_eq!(fp1.len(), ED25519_PUBLIC_KEY_LEN * 2);
        prop_assert!(fp1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(&fp1, &key_fingerprint(&k1));

        if k1 != k2 {
            prop_assert_ne!(fp1, key_fingerprint(&k2));
        }
    }

    #[test]
    fn binding_registry_matches_reference_model(
        ops in vec(arb_reg_op(), 0..=32),
    ) {
        let mut reg = BindingRegistry::new();
        let mut model: BTreeMap<[u8; ED25519_PUBLIC_KEY_LEN], String> = BTreeMap::new();

        for op in ops {
            match op {
                RegOp::Bind(id, key) => {
                    let res = reg.bind(&id, key);
                    match model.get(&key) {
                        Some(existing) if existing == &id => {
                            prop_assert_eq!(res, Ok(()));
                        }
                        Some(existing) => {
                            prop_assert_eq!(
                                res,
                                Err(BindingError::IdentityMismatch {
                                    claimed: id.clone(),
                                    bound_to: existing.clone(),
                                    key_fingerprint: key_fingerprint(&key),
                                })
                            );
                        }
                        None => {
                            prop_assert_eq!(res, Ok(()));
                            model.insert(key, id);
                        }
                    }
                }
                RegOp::Retire(id) => {
                    let before = model.len();
                    model.retain(|_, owner| owner != &id);
                    let expected_removed = before - model.len();
                    prop_assert_eq!(reg.retire_identity(&id), expected_removed);
                }
            }

            prop_assert_eq!(reg.len(), model.len());
            prop_assert_eq!(reg.is_empty(), model.is_empty());
            let unique_ids: BTreeSet<&str> = model.values().map(String::as_str).collect();
            prop_assert_eq!(reg.distinct_identity_count(), unique_ids.len());

            for (key, owner) in &model {
                prop_assert_eq!(reg.identity_for(key), Some(owner.as_str()));
                prop_assert!(reg.is_bound(owner, key));
                prop_assert!(reg.has_identity(owner));
                let expected_count = model.values().filter(|v| *v == owner).count();
                prop_assert_eq!(reg.key_count_for(owner), expected_count);
            }
        }
    }

    #[test]
    fn verify_bound_signature_enforces_binding_before_crypto(
        seed in prop::array::uniform32(any::<u8>()),
        owner in arb_identity(),
        impostor in arb_identity(),
        preimage in vec(any::<u8>(), 0..=128),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_bit in 0u8..8u8,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let sig = signing.sign(&preimage).to_bytes();

        prop_assert_eq!(verify_signature_presence(&vk, &preimage, &sig), Ok(()));

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(
            verify_bound_signature(&reg, &owner, &vk, &preimage, &sig),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        prop_assert_eq!(reg.bind(&owner, vk), Ok(()));
        prop_assert_eq!(
            verify_bound_signature(&reg, &owner, &vk, &preimage, &sig),
            Ok(VerifiedIdentity {
                identity: owner.clone(),
                key_fingerprint: key_fingerprint(&vk),
            })
        );

        if impostor != owner {
            prop_assert_eq!(
                verify_bound_signature(&reg, &impostor, &vk, &preimage, &sig),
                Err(BindingError::IdentityMismatch {
                    claimed: impostor,
                    bound_to: owner.clone(),
                    key_fingerprint: key_fingerprint(&vk),
                })
            );
        }

        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 1u8 << flip_bit;
        prop_assert_eq!(
            verify_bound_signature(&reg, &owner, &vk, &preimage, &bad_sig),
            Err(BindingError::BadSignature)
        );
    }

    #[test]
    fn legacy_preimage_v1_is_deterministic_json_and_omits_empty_after(
        author in arb_identity(),
        seq in 1u64..100_000u64,
        prev in arb_identity(),
        kind in arb_identity(),
        after in vec(arb_identity(), 0..=4),
        val in any::<i64>(),
    ) {
        let body_json = serde_json::json!({ "v": val });
        let legacy = LegacyBodyV1 {
            author: &author,
            seq,
            prev: &prev,
            kind: &kind,
            body: &body_json,
            after: &after,
        };

        let bytes1 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let bytes2 = legacy_preimage_v1(&legacy)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&bytes1, &bytes2);

        let parsed: serde_json::Value = serde_json::from_slice(&bytes1)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let obj = parsed
            .as_object()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;

        prop_assert_eq!(obj.get("author").and_then(serde_json::Value::as_str), Some(author.as_str()));
        prop_assert_eq!(obj.get("seq").and_then(serde_json::Value::as_u64), Some(seq));
        prop_assert_eq!(obj.get("prev").and_then(serde_json::Value::as_str), Some(prev.as_str()));
        prop_assert_eq!(obj.get("kind").and_then(serde_json::Value::as_str), Some(kind.as_str()));
        prop_assert_eq!(obj.get("body"), Some(&body_json));
        prop_assert_eq!(obj.contains_key("after"), !after.is_empty());
    }

    #[test]
    fn binding_error_labels_flags_and_display_are_consistent(
        id1 in arb_identity(),
        id2 in arb_identity(),
        key in arb_small_key(),
    ) {
        let fp = key_fingerprint(&key);
        let variants = [
            BindingError::UnknownIdentity(id1.clone()),
            BindingError::UnboundKey {
                key_fingerprint: fp.clone(),
            },
            BindingError::IdentityMismatch {
                claimed: id1,
                bound_to: id2,
                key_fingerprint: fp,
            },
            BindingError::BadSignature,
        ];

        let mut labels = BTreeSet::new();
        for err in &variants {
            let label = err.label();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            prop_assert!(labels.insert(label));
            prop_assert!(!err.to_string().is_empty());
            prop_assert_eq!(
                err.is_identity_failure(),
                !matches!(err, BindingError::BadSignature)
            );
        }
    }

    #[test]
    fn retire_identity_frees_keys_for_rebind_without_affecting_others(
        k1 in arb_small_key(),
        k2 in arb_small_key(),
        k3 in arb_small_key(),
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);
        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind("alice", k1), Ok(()));
        prop_assert_eq!(reg.bind("alice", k2), Ok(()));
        prop_assert_eq!(reg.bind("bob", k3), Ok(()));

        prop_assert_eq!(reg.retire_identity("alice"), 2);
        prop_assert_eq!(reg.retire_identity("alice"), 0);
        prop_assert!(!reg.has_identity("alice"));
        prop_assert_eq!(reg.key_count_for("bob"), 1);
        prop_assert!(reg.is_bound("bob", &k3));

        prop_assert_eq!(reg.bind("carol", k1), Ok(()));
        prop_assert_eq!(reg.identity_for(&k1), Some("carol"));
    }
}
