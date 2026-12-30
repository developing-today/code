//! Property-based audit tests for `id_worlds::world::signed`
//! (`pkgs/id/crates/id-worlds/src/world/signed.rs`, Refs #20785).
//!
//! Exercises player-signed move domain guards, sequential `MoveChain`
//! verification/acceptance and journaled replay, cross-world and wrong-author
//! rejection, and extraneous chain extension refusal.

#![allow(missing_docs)]

use id_store::tag_claims::TagOp;
use id_worlds::chain::{self, ChainError, ChainExt};
use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn author_bytes(key: &SigningKey) -> [u8; 32] {
    *key.verifying_key().as_bytes()
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,14}"
}

fn arb_blank() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![Just(' '), Just('\t'), Just('\n')], 0..=6)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=48)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `sign_move` rejects blank world IDs and empty inputs; `world_group` is
    /// deterministic and distinguishes distinct world IDs.
    #[test]
    fn sign_move_rejects_blank_world_and_empty_input(
        seed in any::<u8>(),
        blank in arb_blank(),
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        payload in arb_payload(),
    ) {
        let key = make_key(seed);
        prop_assert_eq!(MOVE_KIND, "world.move");

        let blank_res = sign_move(&key, &blank, 0, None, &payload);
        prop_assert!(matches!(blank_res, Err(ChainError::BlankWorldId)));

        let empty_res = sign_move(&key, &world_a, 0, None, &[]);
        prop_assert!(matches!(empty_res, Err(ChainError::EmptyInput)));

        prop_assert_eq!(world_group(&world_a), world_group(&world_a));
        if world_a != world_b {
            prop_assert_ne!(world_group(&world_a), world_group(&world_b));
        }
    }

    /// A valid sequence of signed moves advances `MoveChain` monotonically,
    /// rejects replays and tampered inputs without mutating state, and passes
    /// `verify_journaled` on an independent replay chain.
    #[test]
    fn move_chain_sequential_verify_and_journaled_replay(
        seed in any::<u8>(),
        world_id in arb_world_id(),
        inputs in prop::collection::vec(arb_payload(), 1..=6),
    ) {
        let key = make_key(seed);
        let author = author_bytes(&key);

        let mut live = MoveChain::new();
        let mut replay = MoveChain::new();
        let mut backlink: Option<Hash> = None;

        for (idx, input) in inputs.iter().enumerate() {
            let seq = u32::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("idx to u32: {err}")))?;
            prop_assert_eq!(live.next_seq(), seq);
            prop_assert_eq!(live.frontier(), backlink);

            let event = sign_move(&key, &world_id, seq, backlink, input)
                .map_err(|err| TestCaseError::fail(format!("sign_move seq {seq}: {err}")))?;
            let bytes = event.bytes.clone();

            // Tampering with input bytes must fail without advancing the chain.
            let mut tampered = input.clone();
            if let Some(first) = tampered.first_mut() {
                *first ^= 0xff;
            }
            prop_assert!(live.verify_and_accept(&bytes, &world_id, &tampered, &author).is_err());
            prop_assert_eq!(live.next_seq(), seq);
            prop_assert_eq!(live.frontier(), backlink);

            // Live verify_and_accept succeeds and advances.
            let accepted = live
                .verify_and_accept(&bytes, &world_id, input, &author)
                .map_err(|err| TestCaseError::fail(format!("verify_and_accept seq {seq}: {err}")))?;
            prop_assert_eq!(accepted.id, event.id);
            prop_assert_eq!(live.next_seq(), seq.saturating_add(1));
            prop_assert_eq!(live.frontier(), Some(event.id));

            // Replaying the same move again at the advanced position must fail.
            prop_assert!(live.verify(&bytes, &world_id, input, &author).is_err());

            // Journaled replay accepts the same sequence without payload bytes.
            let replayed = replay
                .verify_journaled(&bytes, &world_id, &author)
                .map_err(|err| TestCaseError::fail(format!("verify_journaled seq {seq}: {err}")))?;
            prop_assert_eq!(replayed.id, event.id);
            replay.accept(&replayed);
            prop_assert_eq!(&replay, &live);

            backlink = Some(event.id);
        }
    }

    /// Moves signed for one world or by another author are refused and leave
    /// `MoveChain` completely unchanged.
    #[test]
    fn cross_world_and_wrong_author_moves_are_rejected(
        seed_a in any::<u8>(),
        delta in 1_u8..=255_u8,
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        input in arb_payload(),
    ) {
        let key_a = make_key(seed_a);
        let key_b = make_key(seed_a.wrapping_add(delta));
        let author_a = author_bytes(&key_a);
        let author_b = author_bytes(&key_b);

        let event = sign_move(&key_a, &world_a, 0, None, &input)
            .map_err(|err| TestCaseError::fail(format!("sign_move: {err}")))?;

        let mut chain = MoveChain::new();
        // Wrong author must fail.
        prop_assert!(chain.verify_and_accept(&event.bytes, &world_a, &input, &author_b).is_err());
        prop_assert!(chain.verify_journaled(&event.bytes, &world_a, &author_b).is_err());
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert_eq!(chain.frontier(), None);

        // Wrong world must fail.
        if world_a != world_b {
            prop_assert!(chain.verify_and_accept(&event.bytes, &world_b, &input, &author_a).is_err());
            prop_assert!(chain.verify_journaled(&event.bytes, &world_b, &author_a).is_err());
            prop_assert_eq!(chain.next_seq(), 0);
            prop_assert_eq!(chain.frontier(), None);
        }
    }

    /// A `world.move` event carrying extraneous `ChainExt` fields (such as a
    /// `tag`) is rejected by both `MoveChain::verify` and `verify_journaled`.
    /// On current production the refusal happens even earlier than receipt:
    /// `chain::sign` itself validates the extension (ChainExt::check,
    /// id-store chain.rs:371-378 — a non-tag kind carrying a tag operation
    /// is refused at construction), so the sign call is the first
    /// assertion; a hand-forged encoding of the same extension (built
    /// without chain::sign's check) is then refused by both verify paths.
    #[test]
    fn extraneous_chain_extensions_are_rejected(
        seed in any::<u8>(),
        world_id in arb_world_id(),
        input in arb_payload(),
        tag in "[a-z]{2,8}",
    ) {
        let key = make_key(seed);
        let author = author_bytes(&key);
        let ext = ChainExt {
                kind: MOVE_KIND.to_owned(),
                group: Some(world_group(&world_id)),
                after: Vec::new(),
                // ChainExt.tag is Option<TagOp> on current production
                // (id-store chain.rs:128); the extraneous extension this
                // test exercises is a tag SET claim carrying the drawn
                // name (subject/value are not what the rejection keys on).
                tag: Some(TagOp::Set {
                    subject: Hash::from([0_u8; 32]),
                    name: tag,
                    value: None,
                }),
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
        };

        // Construction-time refusal: chain::sign validates the extension
        // first (chain.rs:593 ext.validate()).
        prop_assert!(chain::sign(&key, 0, None, Some(&input), ext.clone()).is_err());

        // Receipt-time refusal: the same extension hand-encoded into a
        // header (Header::builder applies no ChainExt check) and signed
        // directly, then presented to both verify paths.
        let header = p2panda_core::Header::<ChainExt> {
            version: 1,
            public_key: key.verifying_key(),
            signature: None,
            payload_size: u64::try_from(input.len()).unwrap_or(u64::MAX),
            payload_hash: Some(p2panda_core::Hash::new(&input)),
            seq_num: 0,
            backlink: None,
            previous: Vec::new(),
            extensions: Some(ext),
        };
        let mut header = header;
        header.sign(&key);
        let forged_bytes = header.to_bytes();

        let chain = MoveChain::new();
        prop_assert!(chain.verify(&forged_bytes, &world_id, &input, &author).is_err());
        prop_assert!(chain.verify_journaled(&forged_bytes, &world_id, &author).is_err());
    }
}
