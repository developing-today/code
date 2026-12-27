//! Property-based tests for `id_worlds::world::signed` (Refs #20785).

use id_worlds::world::signed::{MOVE_KIND, MoveChain, SignedMoveRecord, sign_move, world_group};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn valid_world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn non_empty_input_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=64)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn world_group_is_deterministic_and_distinct_for_different_world_ids(
        world_a in valid_world_id_strategy(),
        world_b in valid_world_id_strategy(),
    ) {
        prop_assert_eq!(world_group(&world_a), world_group(&world_a));
        prop_assert_eq!(world_group(&world_a), Hash::digest(world_a.as_bytes()));
        if world_a != world_b {
            prop_assert_ne!(world_group(&world_a), world_group(&world_b));
        }
    }

    #[test]
    fn move_chain_accepts_sequential_signed_moves_and_advances_frontier(
        seed in any::<[u8; 32]>(),
        world_id in valid_world_id_strategy(),
        moves in prop::collection::vec(non_empty_input_strategy(), 1..=8),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();
        let mut chain = MoveChain::new();

        for (idx, input) in moves.iter().enumerate() {
            let expected_seq = u32::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("seq overflow: {err}")))?;
            prop_assert_eq!(chain.next_seq(), expected_seq);

            let event = sign_move(&key, &world_id, chain.next_seq(), chain.frontier(), input)
                .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err}")))?;
            prop_assert_eq!(event.header.extensions.kind.as_str(), MOVE_KIND);
            prop_assert_eq!(event.header.extensions.group, Some(world_group(&world_id)));

            let prior_frontier = chain.frontier();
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

            let accepted = chain
                .verify_and_accept(&event.bytes, &world_id, input, &author)
                .map_err(|err| TestCaseError::fail(format!("verify_and_accept failed: {err}")))?;
            prop_assert_eq!(accepted.id, event.id);
            prop_assert_eq!(chain.next_seq(), expected_seq + 1);
            prop_assert_eq!(chain.frontier(), Some(event.id));

            let record = SignedMoveRecord {
                world_sequence: u64::from(expected_seq),
                participant_id: 1,
                author,
                author_seq: expected_seq,
                event_id: accepted.id,
                bytes: accepted.bytes,
            };
            prop_assert_eq!(record.author_seq, expected_seq);
            prop_assert_eq!(record.event_id, event.id);
        }
    }

    #[test]
    fn move_chain_rejects_cross_world_wrong_author_and_tampered_input(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        world_a in valid_world_id_strategy(),
        world_b in valid_world_id_strategy(),
        input in non_empty_input_strategy(),
        alt_input in non_empty_input_strategy(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let author_a = *key_a.verifying_key().as_bytes();
        let author_b = *key_b.verifying_key().as_bytes();

        let event = sign_move(&key_a, &world_a, 0, None, &input)
            .map_err(|err| TestCaseError::fail(format!("sign_move failed: {err}")))?;
        let mut chain = MoveChain::new();

        if world_a != world_b {
            prop_assert!(chain.verify_and_accept(&event.bytes, &world_b, &input, &author_a).is_err());
            prop_assert!(chain.verify_journaled(&event.bytes, &world_b, &author_a).is_err());
            prop_assert_eq!(chain.next_seq(), 0);
            prop_assert_eq!(chain.frontier(), None);
        }

        if author_a != author_b {
            prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &input, &author_b).is_err());
            prop_assert!(chain.verify_journaled(&event.bytes, &world_a, &author_b).is_err());
            prop_assert_eq!(chain.next_seq(), 0);
            prop_assert_eq!(chain.frontier(), None);
        }

        if input != alt_input {
            prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &alt_input, &author_a).is_err());
            prop_assert_eq!(chain.next_seq(), 0);
            prop_assert_eq!(chain.frontier(), None);
            prop_assert!(chain.verify_journaled(&event.bytes, &world_a, &author_a).is_ok());
        }
    }

    #[test]
    fn move_chain_rejects_replay_wrong_backlink_and_corrupted_bytes(
        seed in any::<[u8; 32]>(),
        world_id in valid_world_id_strategy(),
        input0 in non_empty_input_strategy(),
        input1 in non_empty_input_strategy(),
        flip_idx in 0usize..256usize,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();

        let event0 = sign_move(&key, &world_id, 0, None, &input0)
            .map_err(|err| TestCaseError::fail(format!("sign_move 0 failed: {err}")))?;

        let mut corrupted = event0.bytes.clone();
        if !corrupted.is_empty() {
            let idx = flip_idx % corrupted.len();
            corrupted[idx] ^= flip_mask;
            let mut probe = MoveChain::new();
            prop_assert!(probe.verify_and_accept(&corrupted, &world_id, &input0, &author).is_err());
            prop_assert!(probe.verify_journaled(&corrupted, &world_id, &author).is_err());
            prop_assert_eq!(probe.next_seq(), 0);
            prop_assert_eq!(probe.frontier(), None);
        }

        let mut chain = MoveChain::new();
        chain
            .verify_and_accept(&event0.bytes, &world_id, &input0, &author)
            .map_err(|err| TestCaseError::fail(format!("accept 0 failed: {err}")))?;

        // Replaying move 0 at seq 1 must be refused without advancing the chain.
        prop_assert!(chain.verify_and_accept(&event0.bytes, &world_id, &input0, &author).is_err());
        prop_assert_eq!(chain.next_seq(), 1);
        prop_assert_eq!(chain.frontier(), Some(event0.id));

        // Signing move 1 with a mismatched backlink must be refused at verify time.
        let wrong_backlink = Hash::digest(b"wrong-frontier");
        if wrong_backlink != event0.id {
            let forged = sign_move(&key, &world_id, 1, Some(wrong_backlink), &input1)
                .map_err(|err| TestCaseError::fail(format!("sign_move 1 failed: {err}")))?;
            prop_assert!(chain.verify_and_accept(&forged.bytes, &world_id, &input1, &author).is_err());
            prop_assert!(chain.verify_journaled(&forged.bytes, &world_id, &author).is_err());
            prop_assert_eq!(chain.next_seq(), 1);
            prop_assert_eq!(chain.frontier(), Some(event0.id));
        }
    }

    #[test]
    fn sign_move_and_verify_reject_blank_world_id_and_empty_input(
        seed in any::<[u8; 32]>(),
        blank in "[ \t\r\n]{0,8}",
        world_id in valid_world_id_strategy(),
        input in non_empty_input_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = *key.verifying_key().as_bytes();

        prop_assert!(sign_move(&key, &blank, 0, None, &input).is_err());
        prop_assert!(sign_move(&key, &world_id, 0, None, b"").is_err());

        let valid = sign_move(&key, &world_id, 0, None, &input)
            .map_err(|err| TestCaseError::fail(format!("valid sign_move failed: {err}")))?;
        let chain = MoveChain::new();
        prop_assert!(chain.verify(&valid.bytes, &blank, &input, &author).is_err());
        prop_assert!(chain.verify_journaled(&valid.bytes, &blank, &author).is_err());
        prop_assert!(chain.verify(&valid.bytes, &world_id, b"", &author).is_err());
    }
}
