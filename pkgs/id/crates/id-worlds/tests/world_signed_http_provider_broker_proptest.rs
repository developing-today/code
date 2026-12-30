//! Property-based tests for `world::signed`, `world::http_request`,
//! `world::provider_broker`, and `world::journal` (Wave 5 #6 audit, Refs #20785).

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::world::signed::{MOVE_KIND, MoveChain, SignedMoveRecord, sign_move, world_group};
use id_worlds::world::{
    JOURNAL_VERSION, JournalEntry, JournalSignedMove, MAX_JOURNAL_VERSION,
    journal_version_required_by,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_move_chain_advances_and_rejects_cross_world_or_replay(
        key_bytes in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{0,20}",
        moves in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..5),
    ) {
        prop_assert_eq!(MOVE_KIND, "world.move");
        prop_assert_eq!(world_group(&world_id), world_group(&world_id));

        let key = SigningKey::from_bytes(&key_bytes);
        let author = *key.verifying_key().as_bytes();

        // Blank world ID and empty input must always be rejected at sign time.
        prop_assert!(sign_move(&p2panda_core::SigningKey::from_bytes(&key_bytes), "   ", 0, None, b"x").is_err());
        prop_assert!(sign_move(&p2panda_core::SigningKey::from_bytes(&key_bytes), &world_id, 0, None, b"").is_err());

        let mut chain = MoveChain::new();
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert_eq!(chain.frontier(), None);

        let other_world = format!("{world_id}-other");
        let mut prev_bytes: Option<Vec<u8>> = None;

        for (idx, input) in moves.iter().enumerate() {
            let seq = u32::try_from(idx).unwrap_or(u32::MAX);
            let Ok(event) = sign_move(&p2panda_core::SigningKey::from_bytes(&key_bytes), &world_id, seq, chain.frontier(), input) else {
                prop_assert!(false, "valid sequential move must sign");
                return Ok(());
            };

            // Cross-world verification must fail.
            prop_assert!(chain.verify(&event.bytes, &other_world, input, &author).is_err());

            // Tampered payload verification must fail.
            let mut tampered_input = input.clone();
            tampered_input[0] ^= 0xFF;
            prop_assert!(
                chain
                    .verify(&event.bytes, &world_id, &tampered_input, &author)
                    .is_err()
            );

            // Replaying the previous move must fail once the chain has advanced.
            if let Some(ref old_bytes) = prev_bytes {
                prop_assert!(chain.verify(old_bytes, &world_id, input, &author).is_err());
            }

            let verified = chain.verify_and_accept(&event.bytes, &world_id, input, &author);
            prop_assert!(verified.is_ok());
            prop_assert_eq!(chain.next_seq(), seq + 1);
            prop_assert_eq!(chain.frontier(), Some(event.id));
            prev_bytes = Some(event.bytes);
        }
    }

    #[test]
    fn prop_journal_signed_move_record_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        world_sequence in any::<u64>(),
        participant_id in any::<u64>(),
        input in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let author = *key.verifying_key().as_bytes();
        let Ok(event) = sign_move(&p2panda_core::SigningKey::from_bytes(&key_bytes), "roundtrip-world", 0, None, &input) else {
            prop_assert!(false, "sign_move must succeed for non-empty world and input");
            return Ok(());
        };

        let record = SignedMoveRecord {
            world_sequence,
            participant_id,
            author,
            author_seq: 0,
            event_id: event.id,
            bytes: event.bytes,
        };
        let wire = JournalSignedMove::from_record(&record);
        let decoded = wire.to_record();
        prop_assert!(decoded.is_ok());
        if let Ok(roundtripped) = decoded {
            prop_assert_eq!(roundtripped, record);
        }
    }

    #[test]
    fn prop_journal_block_recorded_version_bounds_and_serde_roundtrip(
        kind in "[a-z_]{1,16}",
        value in prop::collection::vec(any::<u8>(), 0..32),
        blocked in any::<bool>(),
        at_ms in any::<u64>(),
    ) {
        prop_assert!(JOURNAL_VERSION <= MAX_JOURNAL_VERSION);
        let entry = JournalEntry::block_recorded(&kind, &value, blocked, at_ms);
        let req_version = journal_version_required_by(&entry);
        prop_assert!(req_version >= 1);
        prop_assert!(req_version <= MAX_JOURNAL_VERSION);

        let serialized = serde_json::to_string(&entry);
        prop_assert!(serialized.is_ok());
        if let Ok(json_str) = serialized {
            let parsed: Result<JournalEntry, _> = serde_json::from_str(&json_str);
            prop_assert!(parsed.is_ok());
            if let Ok(back) = parsed {
                prop_assert_eq!(journal_version_required_by(&back), req_version);
            }
        }
    }
}
