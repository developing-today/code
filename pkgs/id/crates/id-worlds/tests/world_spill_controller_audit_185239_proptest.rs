//! Property-based audit tests for `id_worlds::world::spill_controller`.
//!
//! Exercises Ed25519 cursor proof determinism and triple binding, refusal on
//! bit-flips/truncations/extensions/wrong keys/mutated fields, roster pin/unpin
//! and key-rotation invariants, `SpillController::authenticate` parity, and
//! `SpillDispatchRefusal` stage predicate disjointness.

use std::collections::BTreeMap;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, CursorAuthenticator, SPILL_CURSOR_DOMAIN,
    SignedCursorAuthenticator, SpillController, SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn holder_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "node-alpha".to_owned(),
        "node-beta".to_owned(),
        "node-gamma".to_owned(),
        "node-delta".to_owned(),
        "holder:us-east-1/a".to_owned(),
        String::new(),
    ])
}

proptest! {
    #[test]
    fn sign_cursor_proof_is_deterministic_64_bytes_and_authenticates_exact_triple(
        seed in any::<[u8; 32]>(),
        holder in "[a-z0-9:._/-]{0,32}",
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        let key = signing_key_from_seed(seed);
        let proof_a = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        let proof_b = sign_cursor_proof(&key, &holder, epoch, replayed_position);

        prop_assert_eq!(proof_a.len(), 64);
        prop_assert_eq!(&proof_a, &proof_b);

        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &proof_a));

        let controller = SpillController::new(&auth);
        let cursor = controller
            .authenticate(holder.clone(), epoch, replayed_position, &proof_a)
            .map_err(|err| TestCaseError::fail(format!("expected authenticated cursor, got {err:?}")))?;

        prop_assert_eq!(cursor.holder(), holder.as_str());
        prop_assert_eq!(cursor.epoch(), epoch);
        prop_assert_eq!(cursor.replayed_position(), replayed_position);

        let direct = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder,
            epoch,
            replayed_position,
            &proof_a,
        )
        .map_err(|err| TestCaseError::fail(format!("expected direct auth, got {err:?}")))?;
        prop_assert_eq!(direct, cursor);
    }

    #[test]
    fn mutated_triple_or_wrong_key_refuses_with_exact_unauthenticated_triple(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        holder in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        let key_a = signing_key_from_seed(seed_a);
        let key_b = signing_key_from_seed(seed_b);
        let proof = sign_cursor_proof(&key_a, &holder, epoch, replayed_position);

        let other_holder = format!("{holder}-other");
        let other_epoch = epoch.wrapping_add(1);
        let other_pos = replayed_position.wrapping_add(1);

        let auth = SignedCursorAuthenticator::new()
            .with_pinned(holder.clone(), key_a.verifying_key())
            .with_pinned(other_holder.clone(), key_a.verifying_key());
        let controller = SpillController::new(&auth);

        for (h, e, p) in [
            (other_holder, epoch, replayed_position),
            (holder.clone(), other_epoch, replayed_position),
            (holder.clone(), epoch, other_pos),
        ] {
            let err = controller.authenticate(h.clone(), e, p, &proof);
            prop_assert_eq!(
                err,
                Err(SpillDispatchRefusal::UnauthenticatedCursor {
                    holder: h,
                    epoch: e,
                    replayed_position: p,
                })
            );
        }

        if key_a.verifying_key() != key_b.verifying_key() {
            let wrong_key_auth =
                SignedCursorAuthenticator::new().with_pinned(holder.clone(), key_b.verifying_key());
            let wrong_ctrl = SpillController::new(&wrong_key_auth);
            let err = wrong_ctrl.authenticate(holder.clone(), epoch, replayed_position, &proof);
            prop_assert_eq!(
                err,
                Err(SpillDispatchRefusal::UnauthenticatedCursor {
                    holder,
                    epoch,
                    replayed_position,
                })
            );
        }
    }

    #[test]
    fn proof_bit_flip_truncation_or_extension_always_refuses(
        seed in any::<[u8; 32]>(),
        holder in "[a-z0-9_-]{1,20}",
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        flip_byte in 0usize..64usize,
        flip_bit in 0u8..8u8,
        trunc_len in 0usize..64usize,
        extra_bytes in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = signing_key_from_seed(seed);
        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());

        let mut flipped = proof.clone();
        if let Some(slot) = flipped.get_mut(flip_byte) {
            *slot ^= 1u8 << flip_bit;
        }
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &flipped));

        let truncated = proof.get(..trunc_len).unwrap_or(&[]);
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, truncated));

        let mut extended = proof;
        extended.extend_from_slice(&extra_bytes);
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &extended));
    }

    #[test]
    fn roster_pin_unpin_rotation_and_isolation_match_reference_map(
        ops in prop::collection::vec((any::<bool>(), holder_strategy(), any::<u8>()), 1..=25),
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
    ) {
        let mut auth = SignedCursorAuthenticator::new();
        let mut model: BTreeMap<String, (SigningKey, VerifyingKey)> = BTreeMap::new();

        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);

        for (is_pin, holder, seed_byte) in ops {
            if is_pin {
                let new_key = signing_key_from_seed([seed_byte; 32]);
                let new_vk = new_key.verifying_key();
                let prev = model.insert(holder.clone(), (new_key.clone(), new_vk));
                auth.pin(holder.clone(), new_vk);

                let new_proof = sign_cursor_proof(&new_key, &holder, epoch, replayed_position);
                prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &new_proof));

                if let Some((old_key, old_vk)) = prev
                    && old_vk != new_vk
                {
                    let old_proof = sign_cursor_proof(&old_key, &holder, epoch, replayed_position);
                    prop_assert!(!auth.authenticate_cursor(
                        &holder,
                        epoch,
                        replayed_position,
                        &old_proof
                    ));
                }
            } else {
                let expected_vk = model.remove(&holder).map(|(_, vk)| vk);
                let removed_vk = auth.unpin(&holder);
                prop_assert_eq!(removed_vk, expected_vk);
                prop_assert_eq!(auth.unpin(&holder), None);
                prop_assert!(!auth.is_pinned(&holder));
            }

            prop_assert_eq!(auth.pinned_count(), model.len());
            prop_assert_eq!(auth.is_empty(), model.is_empty());
            for (h, (sk, _)) in &model {
                prop_assert!(auth.is_pinned(h));
                let p = sign_cursor_proof(sk, h, epoch, replayed_position);
                prop_assert!(auth.authenticate_cursor(h, epoch, replayed_position, &p));
            }
        }
    }
}

#[test]
fn refusal_predicates_kind_labels_domain_tag_and_debug_invariants() {
    assert!(!SPILL_CURSOR_DOMAIN.is_empty());
    assert_eq!(SPILL_CURSOR_DOMAIN.last(), Some(&0u8));

    let unauth = SpillDispatchRefusal::UnauthenticatedCursor {
        holder: "node-a".to_owned(),
        epoch: 1,
        replayed_position: 42,
    };
    assert_eq!(unauth.kind(), "unauthenticated_cursor");
    assert!(unauth.is_unauthenticated());
    assert!(!unauth.is_residency());
    assert!(!unauth.is_authority());

    let residency = SpillDispatchRefusal::Residency(Vec::new());
    assert_eq!(residency.kind(), "residency");
    assert!(!residency.is_unauthenticated());
    assert!(residency.is_residency());
    assert!(!residency.is_authority());

    let authority = SpillDispatchRefusal::Authority("stale epoch".to_owned());
    assert_eq!(authority.kind(), "authority");
    assert!(!authority.is_unauthenticated());
    assert!(!authority.is_residency());
    assert!(authority.is_authority());

    let empty_auth = SignedCursorAuthenticator::new();
    let controller = SpillController::new(&empty_auth);
    let dbg_str = format!("{controller:?}");
    assert!(dbg_str.contains("SpillController"));
}
