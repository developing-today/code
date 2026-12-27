// ABI scope: host-side Rust property-based integration test for
// `id_worlds::world_session::{module_hash, module_signing_message, secret_eq}`
// and `id_worlds::world::signed`; defines no C/WASM FFI exports or Roc
// platform shims.

use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use id_worlds::world_session::{module_hash, module_signing_message, secret_eq};
use p2panda_core::SigningKey;
use proptest::prelude::*;

const MODULE_SIGNING_PREFIX: &[u8] = b"developing-today/id-world-module/v1\0";

fn non_blank_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn module_hash_and_signing_message_domain_separation(
        wasm_a in prop::collection::vec(any::<u8>(), 0..256),
        wasm_b in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let hash_a1 = module_hash(&wasm_a);
        let hash_a2 = module_hash(&wasm_a);
        prop_assert_eq!(&hash_a1, &hash_a2);
        prop_assert_eq!(&hash_a1, &iroh_blobs::Hash::new(&wasm_a).to_string());

        let msg_a = module_signing_message(&wasm_a);
        prop_assert_eq!(msg_a.len(), MODULE_SIGNING_PREFIX.len() + 32);
        prop_assert!(msg_a.starts_with(MODULE_SIGNING_PREFIX));
        let blake3_digest = blake3::hash(&wasm_a);
        prop_assert_eq!(&msg_a[MODULE_SIGNING_PREFIX.len()..], blake3_digest.as_bytes());

        let msg_b = module_signing_message(&wasm_b);
        if wasm_a != wasm_b {
            prop_assert_ne!(hash_a1, module_hash(&wasm_b));
            prop_assert_ne!(msg_a, msg_b);
        } else {
            prop_assert_eq!(msg_a, msg_b);
        }
    }

    #[test]
    fn secret_eq_reflexive_symmetric_and_bit_sensitive(
        a in prop::collection::vec(any::<u8>(), 0..96),
        b in prop::collection::vec(any::<u8>(), 0..96),
        bit_pos in 0_usize..8,
    ) {
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));

        if !a.is_empty() {
            let mut flipped = a.clone();
            flipped[0] ^= 1_u8 << bit_pos;
            prop_assert!(!secret_eq(&a, &flipped));

            let mut extended = a.clone();
            extended.push(0);
            prop_assert!(!secret_eq(&a, &extended));
        }
    }

    #[test]
    fn signed_move_chain_sequential_live_and_journal_replay_match(
        key_seed in any::<u8>(),
        world_id in non_blank_world_id(),
        moves in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..48), 1..=6),
    ) {
        prop_assert_eq!(MOVE_KIND, "world.move");
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let author = *key.verifying_key().as_bytes();

        let mut live_chain = MoveChain::new();
        let mut replay_chain = MoveChain::new();
        prop_assert_eq!(live_chain.next_seq(), 0);
        prop_assert!(live_chain.frontier().is_none());

        for (idx, input) in moves.iter().enumerate() {
            let Ok(seq) = u32::try_from(idx) else {
                return Err(TestCaseError::fail("sequence overflow"));
            };
            let Ok(ev) = sign_move(&key, &world_id, seq, live_chain.frontier(), input) else {
                return Err(TestCaseError::fail("sign_move failed on valid inputs"));
            };
            let Ok(accepted_live) = live_chain.verify_and_accept(&ev.bytes, &world_id, input, &author) else {
                return Err(TestCaseError::fail("live verify_and_accept failed"));
            };
            let Ok(verified_replay) = replay_chain.verify_journaled(&ev.bytes, &world_id, &author) else {
                return Err(TestCaseError::fail("journal replay verification failed"));
            };
            replay_chain.accept(&verified_replay);

            prop_assert_eq!(accepted_live.id, verified_replay.id);
            prop_assert_eq!(live_chain.next_seq(), seq + 1);
            prop_assert_eq!(live_chain.next_seq(), replay_chain.next_seq());
            prop_assert_eq!(live_chain.frontier(), Some(accepted_live.id));
            prop_assert_eq!(live_chain.frontier(), replay_chain.frontier());
        }
    }

    #[test]
    fn signed_move_chain_fails_closed_on_domain_and_tamper_mismatches(
        seed_a in any::<u8>(),
        seed_delta in 1_u8..=255,
        world_a in non_blank_world_id(),
        input_a in prop::collection::vec(any::<u8>(), 1..48),
        whitespace_len in 0_usize..6,
    ) {
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_a.wrapping_add(seed_delta); 32]);
        let author_a = *key_a.verifying_key().as_bytes();
        let author_b = *key_b.verifying_key().as_bytes();
        let world_b = format!("{world_a}-other");
        prop_assert_ne!(world_group(&world_a), world_group(&world_b));

        // Blank world ID and empty input are refused at signing time.
        let blank_world = " ".repeat(whitespace_len);
        prop_assert!(sign_move(&key_a, &blank_world, 0, None, &input_a).is_err());
        prop_assert!(sign_move(&key_a, &world_a, 0, None, b"").is_err());

        let Ok(ev0) = sign_move(&key_a, &world_a, 0, None, &input_a) else {
            return Err(TestCaseError::fail("sign_move failed"));
        };
        let mut chain = MoveChain::new();

        // Wrong world, wrong author, tampered input, and wrong sequence all fail closed.
        prop_assert!(chain.verify(&ev0.bytes, &world_b, &input_a, &author_a).is_err());
        prop_assert!(chain.verify(&ev0.bytes, &world_a, &input_a, &author_b).is_err());
        let mut input_tampered = input_a.clone();
        input_tampered[0] ^= 0x01;
        prop_assert!(chain.verify(&ev0.bytes, &world_a, &input_tampered, &author_a).is_err());
        prop_assert!(chain.verify(&ev0.bytes, &blank_world, &input_a, &author_a).is_err());
        prop_assert!(chain.verify(&ev0.bytes, &world_a, b"", &author_a).is_err());

        // Corrupted encoded bytes fail closed.
        if !ev0.bytes.is_empty() {
            let mut bad_bytes = ev0.bytes.clone();
            let last = bad_bytes.len() - 1;
            bad_bytes[last] ^= 0xFF;
            prop_assert!(chain.verify(&bad_bytes, &world_a, &input_a, &author_a).is_err());
        }

        // Chain state remained untouched across all refusals.
        prop_assert_eq!(chain.next_seq(), 0);
        prop_assert!(chain.frontier().is_none());

        // Valid event still verifies and advances after refusals; replay at seq 0 fails.
        prop_assert!(chain.verify_and_accept(&ev0.bytes, &world_a, &input_a, &author_a).is_ok());
        prop_assert_eq!(chain.next_seq(), 1);
        prop_assert!(chain.verify(&ev0.bytes, &world_a, &input_a, &author_a).is_err());
    }
}
