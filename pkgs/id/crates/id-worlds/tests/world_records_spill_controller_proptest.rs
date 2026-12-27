//! Property-based invariants for `world::spill_controller` and `world_records::program_publish_facts`.

use ed25519_dalek::SigningKey;
use id_worlds::program_publish_state::RECORD_KEY_PREFIX;
use id_worlds::world::Records;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SignedCursorAuthenticator, SpillDispatchRefusal, sign_cursor_proof,
};
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;

fn holder_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_cursor_authenticator_binds_exact_holder_epoch_and_position(
        key_seed in proptest::array::uniform32(any::<u8>()),
        other_seed in proptest::array::uniform32(any::<u8>()),
        holder in holder_strategy(),
        other_holder in holder_strategy(),
        epoch in 0u64..100_000u64,
        position in 0u64..1_000_000u64,
    ) {
        prop_assume!(key_seed != other_seed);
        prop_assume!(holder != other_holder);

        let signing_key = SigningKey::from_bytes(&key_seed);
        let wrong_key = SigningKey::from_bytes(&other_seed);
        let proof = sign_cursor_proof(&signing_key, &holder, epoch, position);
        prop_assert_eq!(proof.len(), 64);

        let empty_auth = SignedCursorAuthenticator::new();
        prop_assert!(empty_auth.is_empty());
        prop_assert!(matches!(
            AuthenticatedReplayCursor::authenticate(&empty_auth, &holder, epoch, position, &proof),
            Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })
        ), "expected UnauthenticatedCursor");

        let mut auth = SignedCursorAuthenticator::new()
            .with_pinned(&holder, signing_key.verifying_key());
        prop_assert!(auth.is_pinned(&holder));
        prop_assert_eq!(auth.pinned_count(), 1);

        let ok = AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, position, &proof);
        prop_assert!(ok.is_ok());
        if let Ok(cursor) = ok {
            prop_assert_eq!(cursor.holder(), holder.as_str());
            prop_assert_eq!(cursor.epoch(), epoch);
            prop_assert_eq!(cursor.replayed_position(), position);
        }

        // Proof must not transfer across holder, epoch, position, or signer.
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &other_holder, epoch, position, &proof)
                .is_err()
        );
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(
                &auth,
                &holder,
                epoch.wrapping_add(1),
                position,
                &proof
            )
            .is_err()
        );
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(
                &auth,
                &holder,
                epoch,
                position.wrapping_add(1),
                &proof
            )
            .is_err()
        );
        let wrong_proof = sign_cursor_proof(&wrong_key, &holder, epoch, position);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, position, &wrong_proof)
                .is_err()
        );

        let removed = auth.unpin(&holder);
        prop_assert!(removed.is_some());
        prop_assert!(auth.is_empty());
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, position, &proof)
                .is_err()
        );
    }

    #[test]
    fn signed_cursor_authenticator_rejects_bit_flipped_or_truncated_proofs(
        key_seed in proptest::array::uniform32(any::<u8>()),
        holder in holder_strategy(),
        epoch in 0u64..100_000u64,
        position in 0u64..1_000_000u64,
        flip_idx in 0usize..64usize,
        trunc_len in 0usize..64usize,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(&holder, signing_key.verifying_key());
        let proof = sign_cursor_proof(&signing_key, &holder, epoch, position);

        let mut flipped = proof.clone();
        flipped[flip_idx] ^= 0x01;
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, position, &flipped)
                .is_err()
        );

        let truncated = &proof[..trunc_len];
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder, epoch, position, truncated)
                .is_err()
        );
    }

    #[test]
    fn world_records_program_publish_facts_ignores_unrelated_and_rejects_malformed(
        unrelated_keys in proptest::collection::vec("[a-z][a-z0-9._-]{1,12}", 0..8),
        bad_suffix in "[a-z][a-z0-9._-]{1,12}",
        bad_num in any::<i64>(),
    ) {
        let mut records = Records::new();
        for key in &unrelated_keys {
            if !key.starts_with(RECORD_KEY_PREFIX) {
                records.insert(key.clone(), serde_json::json!({ "ok": true }));
            }
        }
        let empty = program_publish_facts(&records);
        prop_assert!(empty.is_ok());
        if let Ok(facts) = empty {
            prop_assert!(facts.is_empty());
        }

        let bad_key = format!("{RECORD_KEY_PREFIX}{bad_suffix}");
        records.insert(bad_key, serde_json::json!(bad_num));
        prop_assert!(program_publish_facts(&records).is_err());
    }
}
