//! Spec-derived test table: Local Graph Deletion State Machine (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/deletion.rs`.
//!
//! - `DeletionStateMachine` starts in `Available` and records independently
//!   verifiable Ed25519 `DeletionEvidence` for every state transition and
//!   deferred GC sweep.
//! - `Request -> Queue -> Hide -> ClearHide` preserves the prior state across
//!   projection hides and treats duplicate actions as `TransitionOutcome::Idempotent`.
//! - `RequestReasoned` requires a valid delivery attestation signed by the
//!   configured `delivery_authority`; `Grant` and `Decline` require an
//!   authenticated actor (`authenticated_actor_id`) present in `delivered_to`.
//! - `gc_sweep` defers (`TransitionOutcome::Deferred`) whenever references
//!   remain or the retention horizon has not elapsed, and deletes when both
//!   conditions clear.
//! - `TrueDeletedOnThisServer` is terminal (`AlreadyDeleted` on subsequent
//!   mutating actions) and `apply_batch` is atomic and idempotent by `batch_id`.
//!
//! Coverage statement: covers `DeletionState`, `DeletionAction`,
//! `TransitionOutcome`, `DeletionError`, `DeletionEvidence::verify`,
//! `authenticated_actor_id`, `sign_request_delivery`, `DeletionStateMachine`,
//! `apply`, `apply_batch`, and `gc_sweep`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::deletion::{
    DELETION_DOMAIN, DeletionAction, DeletionError, DeletionState, DeletionStateMachine,
    TransitionOutcome, authenticated_actor_id, sign_request_delivery,
};
use p2panda_core::SigningKey;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn request_queue_hide_clear_hide_lifecycle_and_evidence_verification() {
    assert_eq!(DELETION_DOMAIN, "id.graph-deletion/v1");
    let obj = [0x42; 32];
    let mod_key = key(1);
    let mut sm = DeletionStateMachine::new(obj);
    assert_eq!(sm.object(), obj);
    assert_eq!(sm.state(), &DeletionState::Available);

    assert_eq!(
        sm.apply(
            "author",
            DeletionAction::Request { request_id: 10 },
            &mod_key
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::DeleteRequested { request_id: 10 }
    );

    // Repeating same Request is idempotent
    assert_eq!(
        sm.apply(
            "author",
            DeletionAction::Request { request_id: 10 },
            &mod_key
        )
        .unwrap(),
        TransitionOutcome::Idempotent
    );

    // Queue -> Hide -> ClearHide restores ModerationQueued
    assert_eq!(
        sm.apply(
            "mod",
            DeletionAction::Queue {
                request_id: 10,
                ticket_id: 99,
            },
            &mod_key,
        )
        .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::ModerationQueued {
            request_id: 10,
            ticket_id: 99,
        }
    );

    assert_eq!(
        sm.apply("mod", DeletionAction::Hide { ticket_id: 99 }, &mod_key)
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert!(matches!(
        sm.state(),
        DeletionState::HiddenInProjection { ticket_id: 99, .. }
    ));

    assert_eq!(
        sm.apply("mod", DeletionAction::ClearHide { ticket_id: 99 }, &mod_key,)
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.state(),
        &DeletionState::ModerationQueued {
            request_id: 10,
            ticket_id: 99,
        }
    );

    // Every appended evidence item verifies independently with monotonic sequences
    assert!(!sm.evidence().is_empty());
    for (idx, ev) in sm.evidence().iter().enumerate() {
        assert_eq!(ev.sequence, (idx as u64) + 1);
        ev.verify().unwrap();
    }
}

#[test]
fn reasoned_request_authority_authentication_grant_and_decline_table() {
    let obj = [0x77; 32];
    let delivery_key = key(2);
    let authority_key = key(3);
    let rogue_key = key(4);
    let delivery_vk = delivery_key.verifying_key();
    let authority_vk = authority_key.verifying_key();
    let rogue_vk = rogue_key.verifying_key();

    let delivered_to = vec![*authority_vk.as_bytes()];
    let sig =
        sign_request_delivery(obj, 50, "privacy request", &delivered_to, &delivery_key).unwrap();

    // Decline path
    let mut sm_decline = DeletionStateMachine::with_delivery_authority(obj, &delivery_vk);
    assert_eq!(
        sm_decline
            .apply(
                "requester",
                DeletionAction::RequestReasoned {
                    request_id: 50,
                    reason: "privacy request".to_owned(),
                    delivered_to: delivered_to.clone(),
                    delivery_signature: sig,
                },
                &delivery_key,
            )
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(sm_decline.deliveries().len(), 1);

    // Rogue signer refused with UnauthorizedAuthority
    let rogue_actor = authenticated_actor_id(&rogue_vk);
    assert_eq!(
        sm_decline.apply(
            &rogue_actor,
            DeletionAction::Decline {
                request_id: 50,
                reason: "nope".to_owned(),
            },
            &rogue_key,
        ),
        Err(DeletionError::UnauthorizedAuthority)
    );

    // Delivered authority can decline
    let auth_actor = authenticated_actor_id(&authority_vk);
    assert_eq!(
        sm_decline
            .apply(
                &auth_actor,
                DeletionAction::Decline {
                    request_id: 50,
                    reason: "public archive".to_owned(),
                },
                &authority_key,
            )
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm_decline.state(),
        &DeletionState::DeleteDeclined { request_id: 50 }
    );

    // Grant path leads to terminal TrueDeletedOnThisServer
    let mut sm_grant = DeletionStateMachine::with_delivery_authority(obj, &delivery_vk);
    sm_grant
        .apply(
            "requester",
            DeletionAction::RequestReasoned {
                request_id: 50,
                reason: "privacy request".to_owned(),
                delivered_to,
                delivery_signature: sig,
            },
            &delivery_key,
        )
        .unwrap();
    assert_eq!(
        sm_grant
            .apply(
                &auth_actor,
                DeletionAction::Grant {
                    request_id: 50,
                    policy_id: "gdpr-erasure".to_owned(),
                },
                &authority_key,
            )
            .unwrap(),
        TransitionOutcome::Applied
    );
    assert!(matches!(
        sm_grant.state(),
        DeletionState::TrueDeletedOnThisServer { .. }
    ));

    // Terminal state refuses subsequent Request
    assert_eq!(
        sm_grant.apply(
            "author",
            DeletionAction::Request { request_id: 51 },
            &authority_key
        ),
        Err(DeletionError::AlreadyDeleted)
    );
}

#[test]
fn gc_sweep_deferral_and_apply_batch_idempotence() {
    let obj = [0x99; 32];
    let k = key(5);
    let mut sm = DeletionStateMachine::new(obj);

    // Empty batch rejected
    assert_eq!(
        sm.apply_batch(1, "ops", &[], &k),
        Err(DeletionError::EmptyBatch)
    );

    // Batch applied once, then replayed idempotently
    let batch = [
        DeletionAction::Request { request_id: 7 },
        DeletionAction::Queue {
            request_id: 7,
            ticket_id: 70,
        },
    ];
    assert_eq!(
        sm.apply_batch(1, "ops", &batch, &k).unwrap(),
        TransitionOutcome::Applied
    );
    assert_eq!(
        sm.apply_batch(1, "ops", &batch, &k).unwrap(),
        TransitionOutcome::BatchAlreadyApplied
    );

    // GC sweep defers while references remain or horizon has not elapsed
    for (refs_remain, horizon_elapsed) in [(true, true), (false, false), (true, false)] {
        assert_eq!(
            sm.gc_sweep("gc", "retain-30d", refs_remain, horizon_elapsed, &k)
                .unwrap(),
            TransitionOutcome::Deferred
        );
        assert!(!matches!(
            sm.state(),
            DeletionState::TrueDeletedOnThisServer { .. }
        ));
    }

    // Once references are gone and horizon elapsed, GC completes true deletion
    assert_eq!(
        sm.gc_sweep("gc", "retain-30d", false, true, &k).unwrap(),
        TransitionOutcome::Applied
    );
    assert!(matches!(
        sm.state(),
        DeletionState::TrueDeletedOnThisServer { .. }
    ));
    assert_eq!(
        sm.gc_sweep("gc", "retain-30d", false, true, &k).unwrap(),
        TransitionOutcome::Idempotent
    );
}
