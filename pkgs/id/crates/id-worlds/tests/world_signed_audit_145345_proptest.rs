//! Property-based and fail-closed verification tests for `id_worlds::world::signed`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/signed.rs` (Refs #20785).

use id_worlds::world::signed::{
    MOVE_KIND, MoveChain, SignedMoveRecord, sign_move, world_group,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn non_blank_world_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}"
}

fn blank_world_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[ \t\n\r]{1,8}",
    ]
}

fn non_empty_input() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 1..=64)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_world_group_is_deterministic_and_distinct(
        world_a in non_blank_world_id(),
        world_b in non_blank_world_id(),
    ) {
        prop_assert_eq!(world_group(&world_a), world_group(&world_a));
        if world_a != world_b {
            prop_assert_ne!(world_group(&world_a), world_group(&world_b));
        }
    }

    #[test]
    fn prop_move_chain_advances_and_rejects_replays_and_forks(
        seed in any::<[u8; 32]>(),
        world_id in non_blank_world_id(),
        inputs in proptest::collection::vec(non_empty_input(), 1..=6),
        fork_input in non_empty_input(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();
        let mut chain = MoveChain::new();
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert_eq!(chain.frontier(), None);

        let mut accepted_bytes: Vec<(u32, Vec<u8>, Vec<u8>)> = Vec::new();
        for (idx, input) in inputs.iter().enumerate() {
            let expected_seq = u32::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("index overflow: {err}")))?;
            let prior_frontier = chain.frontier();
            prop_assert_eq!(chain.next_seq(), expected_seq);

            let event = sign_move(&key, &world_id, expected_seq, prior_frontier, input)
                .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err:?}")))?;

            // Read-only verify and verify_journaled must succeed without advancing state.
            let verified = chain
                .verify(&event.bytes, &world_id, input, &author)
                .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
            prop_assert_eq!(verified.id, event.id);
            prop_assert_eq!(chain.next_seq(), expected_seq);
            prop_assert_eq!(chain.frontier(), prior_frontier);

            let journaled = chain
                .verify_journaled(&event.bytes, &world_id, &author)
                .map_err(|err| TestCaseError::fail(format!("verify_journaled failed: {err}")))?;
            prop_assert_eq!(journaled.id, event.id);
            prop_assert_eq!(chain.next_seq(), expected_seq);
            prop_assert_eq!(chain.frontier(), prior_frontier);

            // verify_and_accept commits and advances sequence + frontier.
            let accepted = chain
                .verify_and_accept(&event.bytes, &world_id, input, &author)
                .map_err(|err| TestCaseError::fail(format!("verify_and_accept failed: {err}")))?;
            prop_assert_eq!(accepted.id, event.id);
            prop_assert_eq!(chain.next_seq(), expected_seq.saturating_add(1));
            prop_assert_eq!(chain.frontier(), Some(event.id));

            // Replaying the just-accepted move must fail without mutating chain state.
            let saved_seq = chain.next_seq();
            let saved_frontier = chain.frontier();
            prop_assert!(chain.verify(&event.bytes, &world_id, input, &author).is_err());
            prop_assert!(chain.verify_journaled(&event.bytes, &world_id, &author).is_err());
            prop_assert!(chain.verify_and_accept(&event.bytes, &world_id, input, &author).is_err());
            prop_assert_eq!(chain.next_seq(), saved_seq);
            prop_assert_eq!(chain.frontier(), saved_frontier);

            // A competing fork signed at the already-accepted sequence must also be rejected.
            let fork = sign_move(&key, &world_id, expected_seq, prior_frontier, &fork_input)
                .map_err(|err| TestCaseError::fail(format!("fork sign_move failed: {err:?}")))?;
            prop_assert!(chain.verify(&fork.bytes, &world_id, &fork_input, &author).is_err());
            prop_assert!(chain.verify_journaled(&fork.bytes, &world_id, &author).is_err());
            prop_assert_eq!(chain.next_seq(), saved_seq);
            prop_assert_eq!(chain.frontier(), saved_frontier);

            accepted_bytes.push((expected_seq, event.bytes, input.clone()));
        }

        // Full replay from a fresh chain using verify_journaled + accept must match final state.
        let mut replay = MoveChain::new();
        for (seq, bytes, _) in &accepted_bytes {
            let ev = replay
                .verify_journaled(bytes, &world_id, &author)
                .map_err(|err| TestCaseError::fail(format!("replay verify_journaled failed at {seq}: {err}")))?;
            prop_assert_eq!(ev.header.seq_num, *seq);
            replay.accept(&ev);
        }
        prop_assert_eq!(replay, chain);
    }

    #[test]
    fn prop_verify_rejects_wrong_world_author_or_tampered_input_fail_closed(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        world_a in non_blank_world_id(),
        world_b in non_blank_world_id(),
        input_a in non_empty_input(),
        input_b in non_empty_input(),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(world_a != world_b);
        prop_assume!(input_a != input_b);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let author_a = *key_a.verifying_key().as_bytes();
        let author_b = *key_b.verifying_key().as_bytes();

        let event = sign_move(&key_a, &world_a, 0, None, &input_a)
            .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err:?}")))?;

        let mut chain = MoveChain::new();

        // Cross-world rejection.
        prop_assert!(chain.verify(&event.bytes, &world_b, &input_a, &author_a).is_err());
        prop_assert!(chain.verify_journaled(&event.bytes, &world_b, &author_a).is_err());
        prop_assert!(chain.verify_and_accept(&event.bytes, &world_b, &input_a, &author_a).is_err());

        // Wrong bound author rejection.
        prop_assert!(chain.verify(&event.bytes, &world_a, &input_a, &author_b).is_err());
        prop_assert!(chain.verify_journaled(&event.bytes, &world_a, &author_b).is_err());
        prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &input_a, &author_b).is_err());

        // Tampered / substituted input payload rejection.
        prop_assert!(chain.verify(&event.bytes, &world_a, &input_b, &author_a).is_err());
        prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &input_b, &author_a).is_err());

        // Chain state must remain completely untouched after all rejections.
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert_eq!(chain.frontier(), None);
    }

    #[test]
    fn prop_verify_rejects_corrupted_or_truncated_bytes(
        seed in any::<[u8; 32]>(),
        world_id in non_blank_world_id(),
        input in non_empty_input(),
        flip_index in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();
        let event = sign_move(&key, &world_id, 0, None, &input)
            .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err:?}")))?;

        let mut chain = MoveChain::new();

        // Single-byte bit-flip corruption must fail decode or signature verification.
        let mut corrupted = event.bytes.clone();
        if let Some(len) = corrupted.len().checked_sub(0).filter(|l| *l > 0) {
            let pos = flip_index % len;
            corrupted[pos] ^= flip_mask;
            prop_assert!(chain.verify(&corrupted, &world_id, &input, &author).is_err());
            prop_assert!(chain.verify_journaled(&corrupted, &world_id, &author).is_err());
        }

        // Truncated bytes must fail.
        let truncated_len = event.bytes.len() / 2;
        let truncated = &event.bytes[..truncated_len];
        prop_assert!(chain.verify(truncated, &world_id, &input, &author).is_err());
        prop_assert!(chain.verify_journaled(truncated, &world_id, &author).is_err());

        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert_eq!(chain.frontier(), None);
    }

    #[test]
    fn prop_rejects_blank_world_id_and_empty_input(
        seed in any::<[u8; 32]>(),
        blank in blank_world_id(),
        valid_world in non_blank_world_id(),
        valid_input in non_empty_input(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();

        prop_assert!(sign_move(&key, &blank, 0, None, &valid_input).is_err());
        prop_assert!(sign_move(&key, &valid_world, 0, None, b"").is_err());

        let valid_event = sign_move(&key, &valid_world, 0, None, &valid_input)
            .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err:?}")))?;
        let chain = MoveChain::new();
        prop_assert!(chain.verify(&valid_event.bytes, &blank, &valid_input, &author).is_err());
        prop_assert!(chain.verify_journaled(&valid_event.bytes, &blank, &author).is_err());
        prop_assert!(chain.verify(&valid_event.bytes, &valid_world, b"", &author).is_err());
    }
}

#[test]
fn signed_move_record_preserves_cross_reference_fields() -> Result<(), String> {
    if MOVE_KIND != "world.move" {
        return Err(format!("unexpected MOVE_KIND: {MOVE_KIND}"));
    }

    let key = SigningKey::from_bytes(&[42u8; 32]);
    let author = *key.verifying_key().as_bytes();
    let world_id = "world-audit-145345";
    let input = b"move-alpha";

    let event = sign_move(&key, world_id, 0, None, input)
        .map_err(|err| format!("sign_move failed: {err:?}"))?;
    let mut chain = MoveChain::new();
    let accepted = chain
        .verify_and_accept(&event.bytes, world_id, input, &author)
        .map_err(|err| format!("verify_and_accept failed: {err}"))?;

    let record = SignedMoveRecord {
        world_sequence: 17,
        participant_id: 3,
        author,
        author_seq: accepted.header.seq_num,
        event_id: accepted.id,
        bytes: accepted.bytes.clone(),
    };

    if record.world_sequence != 17
        || record.participant_id != 3
        || record.author != author
        || record.author_seq != 0
        || record.event_id != event.id
        || record.bytes != event.bytes
    {
        return Err("SignedMoveRecord fields did not match accepted move".to_owned());
    }

    Ok(())
}
