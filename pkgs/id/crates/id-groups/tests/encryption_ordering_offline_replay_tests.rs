//! Offline-replay verification tests for [`id_groups::encryption::ordering`]
//! (Refs #187, Refs #4407).
//!
//! Exercises duplicate-queue idempotency, welcome causal-past gating over
//! concurrent siblings, application-message head isolation, postcard
//! cold-restart persistence of stalled waiters, `MAX_PARENTS` refusal and
//! merge truncation, and `Envelope::application_bundle` structural guards.

use std::error::Error;
use std::slice;

use id_groups::encryption::SCHEME_V1;
use id_groups::encryption::ordering::{Envelope, MAX_PARENTS, Orderer, OrdererError, OrdererState};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use p2panda_encryption::data_scheme::ControlMessage;
use p2panda_encryption::traits::{GroupMessage, Ordering};

type TestResult = Result<(), Box<dyn Error>>;

fn verifying_key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

fn drain_ids(mut state: OrdererState) -> Result<(OrdererState, Vec<Hash>), OrdererError> {
    let mut ids = Vec::new();
    loop {
        let (updated, maybe_env) = Orderer::next_ready_message(state)?;
        state = updated;
        let Some(env) = maybe_env else {
            break;
        };
        ids.push(env.id());
    }
    Ok((state, ids))
}

#[test]
fn offline_replay_duplicate_queueing_is_idempotent_before_and_after_delivery() -> TestResult {
    let alice = verifying_key(1);
    let bob = verifying_key(2);

    let sender = Orderer::init(alice, SCHEME_V1);
    let (sender, m1) = Orderer::next_control_message(
        sender,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )?;
    let (sender, m2) = Orderer::next_control_message(sender, &ControlMessage::Update, &[])?;
    let (_sender, app1) =
        Orderer::next_application_message(sender, [7_u8; 32], [9_u8; 24], b"cipher".to_vec())?;

    let recv = Orderer::init(bob, SCHEME_V1);
    let recv = Orderer::queue(recv, &m2)?;
    let recv = Orderer::queue(recv, &m2)?;
    assert_eq!(recv.waiting_count(), 1);
    assert_eq!(recv.deliverable_count(), 0);

    let recv = Orderer::queue(recv, &m1)?;
    let recv = Orderer::queue(recv, &m1)?;
    let recv = Orderer::queue(recv, &app1)?;
    let recv = Orderer::queue(recv, &app1)?;
    let recv = Orderer::set_welcome(recv, &m1)?;

    let (recv, delivered) = drain_ids(recv)?;
    assert_eq!(delivered, vec![m1.id(), m2.id(), app1.id()]);
    assert_eq!(recv.waiting_count(), 0);
    assert_eq!(recv.deliverable_count(), 0);

    // Re-queueing already-delivered envelopes must remain a strict no-op.
    let recv = Orderer::queue(recv, &m1)?;
    let recv = Orderer::queue(recv, &m2)?;
    let recv = Orderer::queue(recv, &app1)?;
    let (_recv, extra) = drain_ids(recv)?;
    assert!(extra.is_empty());
    Ok(())
}

#[test]
fn offline_replay_welcome_delivers_causal_past_before_welcome_and_before_concurrent_siblings()
-> TestResult {
    let alice = verifying_key(10);
    let bob = verifying_key(11);
    let charlie = verifying_key(12);

    let a_state = Orderer::init(alice, SCHEME_V1);
    let (a_state, m1) = Orderer::next_control_message(
        a_state,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )?;
    let (a_state, m2) = Orderer::next_control_message(a_state, &ControlMessage::Update, &[])?;
    let (_a_state, welcome_m3) =
        Orderer::next_control_message(a_state, &ControlMessage::Update, &[])?;

    // Bob observes only m1 and publishes a concurrent sibling update.
    let b_state = Orderer::init(bob, SCHEME_V1);
    let b_state = Orderer::queue(b_state, &m1)?;
    let b_state = Orderer::set_welcome(b_state, &m1)?;
    let (b_state, _) = drain_ids(b_state)?;
    let (_b_state, b_concurrent) =
        Orderer::next_control_message(b_state, &ControlMessage::Update, &[])?;

    // Charlie receives the concurrent sibling before the welcome's causal chain.
    let c_state = Orderer::init(charlie, SCHEME_V1);
    let c_state = Orderer::queue(c_state, &b_concurrent)?;
    let c_state = Orderer::queue(c_state, &welcome_m3)?;
    let c_state = Orderer::queue(c_state, &m2)?;
    let c_state = Orderer::queue(c_state, &m1)?;
    let c_state = Orderer::set_welcome(c_state, &welcome_m3)?;

    let (_c_state, delivered) = drain_ids(c_state)?;
    assert_eq!(
        delivered,
        vec![m1.id(), m2.id(), welcome_m3.id(), b_concurrent.id()]
    );
    Ok(())
}

#[test]
fn offline_replay_application_messages_never_advance_heads_or_block_subsequent_control()
-> TestResult {
    let alice = verifying_key(20);
    let bob = verifying_key(21);

    let sender = Orderer::init(alice, SCHEME_V1);
    let (sender, m1) = Orderer::next_control_message(
        sender,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )?;
    let (sender, app1) =
        Orderer::next_application_message(sender, [1_u8; 32], [2_u8; 24], b"payload".to_vec())?;
    let (_sender, m2) = Orderer::next_control_message(sender, &ControlMessage::Update, &[])?;

    assert_eq!(app1.parents(), &[m1.id()]);
    assert_eq!(m2.parents(), &[m1.id()]);

    // Bob skips app1 completely; m2 must still deliver with zero stalled waiters.
    let recv = Orderer::init(bob, SCHEME_V1);
    let recv = Orderer::queue(recv, &m2)?;
    let recv = Orderer::queue(recv, &m1)?;
    let recv = Orderer::set_welcome(recv, &m1)?;
    let (recv, delivered) = drain_ids(recv)?;
    assert_eq!(delivered, vec![m1.id(), m2.id()]);
    assert_eq!(recv.waiting_count(), 0);
    Ok(())
}

#[test]
fn offline_replay_cold_restart_preserves_stalled_waiters_and_drains_on_recovery() -> TestResult {
    let alice = verifying_key(30);
    let bob = verifying_key(31);

    let sender = Orderer::init(alice, SCHEME_V1);
    let (sender, m1) = Orderer::next_control_message(
        sender,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )?;
    let (sender, m2) = Orderer::next_control_message(sender, &ControlMessage::Update, &[])?;
    let (_sender, m3) = Orderer::next_control_message(sender, &ControlMessage::Update, &[])?;

    let recv = Orderer::init(bob, SCHEME_V1);
    let recv = Orderer::queue(recv, &m3)?;
    let recv = Orderer::queue(recv, &m2)?;
    assert_eq!(recv.waiting_count(), 2);
    assert!(!recv.is_welcomed());

    // Simulate cold restart via postcard persistence.
    let bytes = postcard::to_allocvec(&recv)?;
    let restored: OrdererState = postcard::from_bytes(&bytes)?;
    assert_eq!(restored.waiting_count(), 2);
    assert!(!restored.is_welcomed());

    let restored = Orderer::queue(restored, &m1)?;
    let restored = Orderer::set_welcome(restored, &m1)?;
    let (restored, delivered) = drain_ids(restored)?;
    assert_eq!(delivered, vec![m1.id(), m2.id(), m3.id()]);
    assert_eq!(restored.waiting_count(), 0);
    Ok(())
}

#[test]
fn offline_replay_parent_cap_refuses_non_merge_without_consuming_seq_and_merge_truncates()
-> TestResult {
    let observer = verifying_key(40);
    let mut state = Orderer::init(observer, SCHEME_V1);
    let mut first_env: Option<Envelope> = None;

    // 33 distinct root control messages yield MAX_PARENTS + 1 concurrent heads.
    for seed in 50_u8..83_u8 {
        let peer = verifying_key(seed);
        let peer_state = Orderer::init(peer, SCHEME_V1);
        let (_peer_state, env) = Orderer::next_control_message(
            peer_state,
            &ControlMessage::Create {
                initial_members: vec![peer, observer],
            },
            &[],
        )?;
        if first_env.is_none() {
            first_env = Some(env.clone());
        }
        state = Orderer::queue(state, &env)?;
    }

    let welcome = first_env.ok_or("expected at least one root envelope")?;
    let welcomed = Orderer::set_welcome(state, &welcome)?;
    let (mut state, delivered) = drain_ids(welcomed)?;
    assert_eq!(delivered.len(), MAX_PARENTS + 1);
    assert_eq!(state.head_count(), MAX_PARENTS + 1);
    assert_eq!(state.parent_count(), MAX_PARENTS + 1);

    // Non-merge publish above MAX_PARENTS is refused without mutating heads.
    let refused = Orderer::next_control_message(state.clone(), &ControlMessage::Update, &[]);
    assert!(matches!(
        refused,
        Err(OrdererError::TooManyParents { count, cap })
            if count == MAX_PARENTS + 1 && cap == MAX_PARENTS
    ));
    assert_eq!(state.head_count(), MAX_PARENTS + 1);

    // Enabling merge_next truncates parents to MAX_PARENTS and reduces heads to 2.
    state.begin_merge();
    let (merged_state, merge_env) =
        Orderer::next_control_message(state, &ControlMessage::Update, &[])?;
    assert_eq!(merge_env.parents().len(), MAX_PARENTS);
    assert_eq!(merged_state.head_count(), 2);
    Ok(())
}

#[test]
fn offline_replay_application_bundle_rejects_mixed_sender_wrong_scheme_or_non_update_control()
-> TestResult {
    let alice = verifying_key(90);
    let bob = verifying_key(91);

    let a_state = Orderer::init(alice, SCHEME_V1);
    let (a_state, create_a) = Orderer::next_control_message(
        a_state,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )?;
    let (a_state, update_a) = Orderer::next_control_message(a_state, &ControlMessage::Update, &[])?;
    let (_a_state, app_a) =
        Orderer::next_application_message(a_state, [3_u8; 32], [4_u8; 24], b"doc".to_vec())?;

    let b_state = Orderer::init(bob, SCHEME_V1);
    let (_b_state, update_b) =
        Orderer::next_control_message(b_state, &ControlMessage::Update, &[])?;

    let bad_scheme_state = Orderer::init(alice, SCHEME_V1 + 1);
    let (_bad_scheme_state, bad_scheme_app) = Orderer::next_application_message(
        bad_scheme_state,
        [5_u8; 32],
        [6_u8; 24],
        b"wrong-scheme".to_vec(),
    )?;

    assert!(Envelope::application_bundle(
        &[update_a.clone(), app_a.clone()],
        alice.as_bytes()
    ));
    assert!(!Envelope::application_bundle(
        &[update_a.clone(), app_a.clone()],
        bob.as_bytes()
    ));
    assert!(!Envelope::application_bundle(&[], alice.as_bytes()));
    assert!(!Envelope::application_bundle(
        slice::from_ref(&update_a),
        alice.as_bytes()
    ));
    assert!(!Envelope::application_bundle(
        &[create_a, app_a.clone()],
        alice.as_bytes()
    ));
    assert!(!Envelope::application_bundle(
        &[update_b, app_a],
        alice.as_bytes()
    ));
    assert!(!Envelope::application_bundle(
        &[update_a, bad_scheme_app],
        alice.as_bytes()
    ));
    Ok(())
}
