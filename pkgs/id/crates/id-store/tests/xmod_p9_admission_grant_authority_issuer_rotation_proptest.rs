//! Cross-module property-based tests for `admission`, `grant_authority`,
//! and `issuer_rotation` (Phase 9 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::waiting::AuthorKey;
use id_grants::GrantSet;
use id_store::admission::{HookId, LifecycleRejection};
use id_store::grant_authority::{identity_key, requester_for};
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationMode, check_rotation, is_rotation_kind,
    issuer_id, recovery_commitment, references_rotation,
};
use id_store::note_checkpoints::GroupRoles;
use p2panda_core::Hash;
use proptest::prelude::*;

/// Current production rotation API takes `p2panda_core::SigningKey`; the other
/// APIs in these tests take the ed25519-dalek key. Same secret bytes, converted here.
fn panda(key: &SigningKey) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&key.to_bytes())
}

proptest! {
    #[test]
    fn prop_admission_hook_id_validation_and_grant_authority_identity_key(
        valid_hook in "[a-zA-Z0-9._-]{1,32}",
        author_bytes in any::<[u8; 32]>(),
    ) {
        // Valid visible-ASCII hook IDs succeed; empty and control-char IDs fail.
        let hid = HookId::new(valid_hook.clone()).unwrap();
        prop_assert_eq!(hid.as_str(), valid_hook.as_str());
        prop_assert_eq!(hid.to_string(), valid_hook);
        prop_assert!(matches!(
            HookId::new(""),
            Err(LifecycleRejection::InvalidLabel { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            HookId::new("bad\nid"),
            Err(LifecycleRejection::InvalidLabel { .. })
        ), "assertion failed");

        // grant_authority::identity_key is deterministic 64-char lowercase hex.
        let author: AuthorKey = author_bytes;
        let id_hex = identity_key(author);
        prop_assert_eq!(id_hex.len(), 64);
        prop_assert_eq!(&id_hex, &hex::encode(author));

        let req = requester_for(author, &GroupRoles::default(), &GrantSet::new());
        prop_assert_eq!(req.identity, id_hex);
        prop_assert!(req.groups.is_empty(), "assertion failed");
    }

    #[test]
    fn prop_issuer_rotation_successor_proof_and_json_roundtrip(
        issuer_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
        from_gen in 0u64..=10_000,
        is_routine in any::<bool>(),
    ) {
        prop_assume!(succ_seed != wrong_seed);
        prop_assume!(issuer_seed != succ_seed);

        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND), "assertion failed");
        prop_assert!(!is_rotation_kind("note.create"), "assertion failed");

        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let succ_key = SigningKey::from_bytes(&succ_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let iss_id = issuer_id(&panda(&issuer_key));
        let succ_id = issuer_id(&panda(&succ_key));
        let currency = Hash::from_bytes(currency_bytes);

        let mode = if is_routine {
            RotationMode::Routine
        } else {
            RotationMode::CompromiseRecovery
        };

        let mut rot = IssuerRotation::unsigned(
            mode,
            iss_id,
            currency,
            from_gen,
            None,
            succ_id,
            None,
        );
        prop_assert_eq!(rot.to_generation, from_gen + 1);
        prop_assert!(!rot.verify_successor_proof(), "assertion failed");

        // Proving with the wrong key fails verification.
        rot.prove_successor(&panda(&wrong_key)).unwrap();
        prop_assert!(!rot.verify_successor_proof(), "assertion failed");

        // Proving with the matching successor key verifies and round-trips via JSON.
        rot.prove_successor(&panda(&succ_key)).unwrap();
        prop_assert!(rot.verify_successor_proof(), "assertion failed");
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_ok(), "assertion failed");
        prop_assert!(check_rotation("other.kind", &rot).is_err(), "assertion failed");

        let json = serde_json::to_string(&rot).unwrap();
        let decoded: IssuerRotation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &rot);
        prop_assert!(decoded.verify_successor_proof(), "assertion failed");

        // Recovery commitment and references_rotation invariants.
        let c1 = recovery_commitment(&succ_id);
        let c2 = recovery_commitment(&succ_id);
        prop_assert_eq!(c1, c2);
        prop_assert!(references_rotation(&[currency], &currency), "assertion failed");
        prop_assert!(!references_rotation(&[], &currency), "assertion failed");
    }
}
