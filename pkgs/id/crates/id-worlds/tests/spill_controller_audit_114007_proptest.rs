//! Property-based audit tests for `id_worlds::world::spill_controller`
//! (Run 114007, Refs #20785).
//!
//! Covers invariants not already exercised by the module's inline tests:
//! 1. `SignedCursorAuthenticator` key rotation, `pin`/`unpin` return semantics,
//!    and roster count/emptiness invariants across arbitrary operation streams.
//! 2. Strict rejection of over-long (`>= 65` byte) proofs and trailing-byte
//!    extensions of valid 64-byte Ed25519 signatures.
//! 3. Domain separation against `SPILL_CURSOR_DOMAIN` (raw and mutated-domain
//!    signatures signed by the pinned key are rejected).
//! 4. Exact triple preservation and agreement between
//!    `AuthenticatedReplayCursor::authenticate` and
//!    `SpillController::authenticate` across empty, unicode, and `u64` boundary
//!    inputs.
//! 5. Mutual exclusivity and label stability of `SpillDispatchRefusal`
//!    classification helpers.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, CursorAuthenticator, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator,
    SpillController, SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

struct DenyAllAuthenticator;

impl CursorAuthenticator for DenyAllAuthenticator {
    fn authenticate_cursor(
        &self,
        _holder: &str,
        _epoch: u64,
        _replayed_position: u64,
        _proof: &[u8],
    ) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
enum RosterOp {
    Pin { holder: String, seed: [u8; 32] },
    Unpin { holder: String },
}

fn roster_op_strategy() -> impl Strategy<Value = RosterOp> {
    let holder = prop_oneof![
        Just("node-a".to_owned()),
        Just("node-b".to_owned()),
        Just("node-c".to_owned()),
        Just("".to_owned()),
        Just("peer:01".to_owned()),
    ];
    prop_oneof![
        (holder.clone(), any::<[u8; 32]>())
            .prop_map(|(holder, seed)| RosterOp::Pin { holder, seed }),
        holder.prop_map(|holder| RosterOp::Unpin { holder }),
    ]
}

fn boundary_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

proptest! {
    #[test]
    fn pin_unpin_rotation_and_counts_stay_consistent(
        ops in prop::collection::vec(roster_op_strategy(), 1..32),
        epoch in boundary_u64(),
        replayed_position in boundary_u64(),
    ) {
        let mut auth = SignedCursorAuthenticator::new();
        let mut model: BTreeMap<String, (SigningKey, VerifyingKey)> = BTreeMap::new();

        for op in ops {
            match op {
                RosterOp::Pin { holder, seed } => {
                    let prev = model.get(&holder).map(|(k, _)| k.clone());
                    let new_key = SigningKey::from_bytes(&seed);
                    let new_vk = new_key.verifying_key();

                    auth.pin(holder.clone(), new_vk);
                    model.insert(holder.clone(), (new_key.clone(), new_vk));

                    prop_assert!(auth.is_pinned(&holder));
                    let new_proof = sign_cursor_proof(&new_key, &holder, epoch, replayed_position);
                    prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &new_proof));

                    if let Some(old_key) = prev {
                        if old_key.verifying_key() != new_vk {
                        let old_proof = sign_cursor_proof(&old_key, &holder, epoch, replayed_position);
                            prop_assert!(
                                !auth.authenticate_cursor(&holder, epoch, replayed_position, &old_proof)
                            );
                        }
                    }
                }
                RosterOp::Unpin { holder } => {
                    let expected_vk = model.remove(&holder).map(|(_, vk)| vk);
                    let removed = auth.unpin(&holder);
                    prop_assert_eq!(removed, expected_vk);
                    prop_assert!(!auth.is_pinned(&holder));
                    prop_assert_eq!(auth.unpin(&holder), None);
                }
            }

            prop_assert_eq!(auth.pinned_count(), model.len());
            prop_assert_eq!(auth.is_empty(), model.is_empty());
        }
    }

    #[test]
    fn overlong_and_trailing_byte_proofs_are_rejected(
        key_bytes in any::<[u8; 32]>(),
        holder in ".{0,24}",
        epoch in boundary_u64(),
        replayed_position in boundary_u64(),
        extra in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());
        let mut proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert_eq!(proof.len(), 64);

        proof.extend_from_slice(&extra);
        prop_assert!(proof.len() > 64);
        prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &proof));

        let res = AuthenticatedReplayCursor::authenticate(
            &auth,
            holder.clone(),
            epoch,
            replayed_position,
            &proof,
        );
        prop_assert_eq!(
            res,
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder,
                epoch,
                replayed_position,
            })
        );
    }

    #[test]
    fn domain_separation_rejects_raw_or_mutated_domain_signatures(
        key_bytes in any::<[u8; 32]>(),
        holder in ".{0,24}",
        epoch in boundary_u64(),
        replayed_position in boundary_u64(),
        flip_idx in 0usize..SPILL_CURSOR_DOMAIN.len(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let auth = SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key());

        if let Ok(raw_bytes) = postcard::to_allocvec(&(holder.as_str(), epoch, replayed_position)) {
            let raw_sig = key.sign(&raw_bytes).to_bytes();
            prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &raw_sig));
        }

        let mut wrong_domain = SPILL_CURSOR_DOMAIN.to_vec();
        wrong_domain[flip_idx] ^= flip_mask;
        if let Ok(wrong_bytes) =
            postcard::to_allocvec(&(wrong_domain.as_slice(), holder.as_str(), epoch, replayed_position))
        {
            let wrong_sig = key.sign(&wrong_bytes).to_bytes();
            prop_assert!(!auth.authenticate_cursor(&holder, epoch, replayed_position, &wrong_sig));
        }

        let valid_sig = sign_cursor_proof(&key, &holder, epoch, replayed_position);
        prop_assert!(auth.authenticate_cursor(&holder, epoch, replayed_position, &valid_sig));
    }

    #[test]
    fn controller_and_cursor_authenticate_agree_on_unicode_and_boundary_triples(
        key_bytes in any::<[u8; 32]>(),
        holder in ".{0,32}",
        presented_holder in ".{0,32}",
        epoch in boundary_u64(),
        replayed_position in boundary_u64(),
        pin_holder in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let auth = if pin_holder {
            SignedCursorAuthenticator::new().with_pinned(holder.clone(), key.verifying_key())
        } else {
            SignedCursorAuthenticator::new()
        };
        let controller = SpillController::new(&auth);
        let proof = sign_cursor_proof(&key, &holder, epoch, replayed_position);

        let via_cursor = AuthenticatedReplayCursor::authenticate(
            &auth,
            presented_holder.clone(),
            epoch,
            replayed_position,
            &proof,
        );
        let via_controller = controller.authenticate(
            presented_holder.clone(),
            epoch,
            replayed_position,
            &proof,
        );

        prop_assert_eq!(&via_cursor, &via_controller);

        let expected_ok = pin_holder && holder == presented_holder;
        prop_assert_eq!(via_cursor.is_ok(), expected_ok);

        match via_cursor {
            Ok(cursor) => {
                prop_assert_eq!(cursor.holder(), presented_holder.as_str());
                prop_assert_eq!(cursor.epoch(), epoch);
                prop_assert_eq!(cursor.replayed_position(), replayed_position);
            }
            Err(err) => {
                prop_assert_eq!(
                    err,
                    SpillDispatchRefusal::UnauthenticatedCursor {
                        holder: presented_holder,
                        epoch,
                        replayed_position,
                    }
                );
            }
        }
    }

    #[test]
    fn refusal_classification_predicates_are_mutually_exclusive(
        variant in 0_u8..3_u8,
        holder in ".{0,24}",
        epoch in boundary_u64(),
        replayed_position in boundary_u64(),
        reason in ".{0,32}",
    ) {
        let refusal = match variant {
            0 => SpillDispatchRefusal::UnauthenticatedCursor {
                holder,
                epoch,
                replayed_position,
            },
            1 => SpillDispatchRefusal::Residency(Vec::new()),
            _ => SpillDispatchRefusal::Authority(reason),
        };

        let flags = [
            refusal.is_unauthenticated(),
            refusal.is_residency(),
            refusal.is_authority(),
        ];
        let true_count = flags.iter().filter(|&&f| f).count();
        prop_assert_eq!(true_count, 1);

        let expected_kind = match variant {
            0 => "unauthenticated_cursor",
            1 => "residency",
            _ => "authority",
        };
        prop_assert_eq!(refusal.kind(), expected_kind);
    }
}

#[test]
fn deny_all_authenticator_and_controller_debug_are_clean() {
    let controller = SpillController::new(&DenyAllAuthenticator);
    let dbg_str = format!("{controller:?}");
    assert!(dbg_str.contains("SpillController"));

    let res = controller.authenticate("peer-1", 0, 0, &[0_u8; 64]);
    assert_eq!(
        res,
        Err(SpillDispatchRefusal::UnauthenticatedCursor {
            holder: "peer-1".to_owned(),
            epoch: 0,
            replayed_position: 0,
        })
    );
}
