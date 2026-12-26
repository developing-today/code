//! Property-based tests for [`id_worlds::program_publish_state`] and
//! [`id_worlds::world::signed`] (Wave 62 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey as BundleSigningKey;
use id_worlds::chain::ChainError;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;
use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use p2panda_core::SigningKey as ChainSigningKey;
use proptest::prelude::*;

fn make_bundle(
    key_seed: u8,
    name: &str,
    version: u64,
    payload: &[u8],
) -> id_worlds::program_bundle::ProgramBundle {
    let key = BundleSigningKey::from_bytes(&[key_seed; 32]);
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn publish_state_draft_published_roundtrip_and_key_escaping(
        name in "[a-z0-9][a-z0-9/_%-]{0,20}",
        version in 1u64..=1_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        key_seed in 1u8..=250,
    ) {
        let bundle = make_bundle(key_seed, &name, version, &payload);
        let identity = bundle.identity();
        let other_bundle = make_bundle(key_seed, &name, version + 1, &payload);

        // Key starts with prefix and escapes '%' before '/'.
        let key = record_key(&identity);
        prop_assert!(key.starts_with(RECORD_KEY_PREFIX));
        let escaped_name = name.replace('%', "%25").replace('/', "%2F");
        prop_assert!(key.contains(&escaped_name));

        // Absence defaults to Draft without mutating records.
        let mut records = Records::new();
        prop_assert_eq!(fact_in(&records, &identity).unwrap(), None);
        prop_assert_eq!(state_in(&records, &identity).unwrap(), ProgramPublishState::Draft);

        // Draft fact round-trips cleanly.
        let draft = ProgramPublishFact::draft(identity.clone());
        record_fact(&mut records, &draft).unwrap();
        prop_assert_eq!(fact_in(&records, &identity).unwrap(), Some(draft.clone()));
        prop_assert_eq!(state_in(&records, &identity).unwrap(), ProgramPublishState::Draft);

        // Published fact keyed to its own BundleRecord validates and round-trips.
        let published =
            ProgramPublishFact::published(identity.clone(), bundle.record().clone()).unwrap();
        record_fact(&mut records, &published).unwrap();
        let stored = fact_in(&records, &identity).unwrap().unwrap();
        prop_assert_eq!(stored.clone(), published);
        prop_assert_eq!(
            state_in(&records, &identity).unwrap(),
            ProgramPublishState::Published
        );
        let reparsed = parse_fact(records.get(&key).unwrap()).unwrap();
        prop_assert_eq!(reparsed, stored);

        // Mismatched BundleRecord (different version) is refused.
        prop_assert!(
            ProgramPublishFact::published(identity.clone(), other_bundle.record().clone()).is_err()
        );

        // Inconsistent state/publication pairs fail validation.
        let bad_draft = ProgramPublishFact {
            program: identity.clone(),
            state: ProgramPublishState::Draft,
            publication: Some(bundle.record().clone()),
        };
        prop_assert!(bad_draft.validate().is_err());

        let bad_published = ProgramPublishFact {
            program: identity,
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(bad_published.validate().is_err());
    }

    #[test]
    fn signed_move_chain_verifies_sequence_and_rejects_tampering(
        world_id in "[a-z][a-z0-9-]{1,16}",
        other_world in "[a-z][a-z0-9-]{1,16}",
        key_seed in 1u8..=250,
        moves in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..=5),
    ) {
        prop_assume!(world_id != other_world);
        let key = ChainSigningKey::from_bytes(&[key_seed; 32]);
        let author = *key.verifying_key().as_bytes();
        let wrong_author = *ChainSigningKey::from_bytes(&[key_seed.wrapping_add(1); 32])
            .verifying_key()
            .as_bytes();

        prop_assert_ne!(world_group(&world_id), world_group(&other_world));

        let mut chain = MoveChain::new();
        let mut journal_chain = MoveChain::new();
        for (idx, input) in moves.iter().enumerate() {
            let seq = u32::try_from(idx).unwrap();
            prop_assert_eq!(chain.next_seq(), seq);
            let event = sign_move(&key, &world_id, seq, chain.frontier(), input).unwrap();
            prop_assert_eq!(event.header.extensions.kind, MOVE_KIND);

            // Wrong world, wrong author, or mutated payload must fail without advancing chain.
            prop_assert!(chain.verify(&event.bytes, &other_world, input, &author).is_err());
            prop_assert!(chain.verify(&event.bytes, &world_id, input, &wrong_author).is_err());
            let mut tampered = input.clone();
            tampered[0] ^= 0xff;
            prop_assert!(chain.verify(&event.bytes, &world_id, &tampered, &author).is_err());
            prop_assert_eq!(chain.next_seq(), seq);

            // Journal replay verification succeeds without payload bytes.
            let j_ev = journal_chain
                .verify_journaled(&event.bytes, &world_id, &author)
                .unwrap();
            journal_chain.accept(&j_ev);

            // Live verification and acceptance advances sequence and frontier.
            let accepted = chain
                .verify_and_accept(&event.bytes, &world_id, input, &author)
                .unwrap();
            prop_assert_eq!(accepted.id, event.id);
            prop_assert_eq!(chain.next_seq(), seq + 1);
            prop_assert_eq!(chain.frontier(), Some(event.id));

            // Replaying the same move fails.
            prop_assert!(chain.verify(&event.bytes, &world_id, input, &author).is_err());
        }
    }

    #[test]
    fn sign_move_rejects_blank_world_id_and_empty_input(
        spaces in 0usize..8,
        key_seed in 1u8..=250,
    ) {
        let key = ChainSigningKey::from_bytes(&[key_seed; 32]);
        let blank = " ".repeat(spaces);
        prop_assert!(matches!(
            sign_move(&key, &blank, 0, None, b"move"),
            Err(ChainError::BlankWorldId)
        ));
        prop_assert!(matches!(
            sign_move(&key, "valid-world", 0, None, b""),
            Err(ChainError::EmptyInput)
        ));
    }
}
