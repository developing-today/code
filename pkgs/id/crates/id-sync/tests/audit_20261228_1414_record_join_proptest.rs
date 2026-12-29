//! Property-based audit suite for `id_sync::federation::record_join`
//! (`Refs #4406`, `Refs #25105`, `Refs #12279`).
//!
//! Covers:
//! - `is_joined_record()` detection for BLAKE3 content-addressed non-envelopes
//!   vs unrelated event IDs (`JoinRefusal::BodyNotEnvelope`).
//! - End-to-end signed `GraphRecord` admission through `check_join()` (`Ok(())`)
//!   and fail-closed refusal for every join-break dimension (`EventIdMismatch`,
//!   `ObjectMismatch`, `SignerMismatch`, and tampered signature bytes).
//! - Panic-free behavior of `is_joined_record()` and `check_join()` on arbitrary
//!   byte slices.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn non_envelope_body_claims_join_iff_event_id_matches_blake3_digest(
        body in prop::collection::vec(any::<u8>(), 1..96),
        wrong_event in prop::array::uniform32(any::<u8>()),
        key in prop::array::uniform32(any::<u8>()),
        graph in prop::array::uniform32(any::<u8>()),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assume!(wrong_event != digest);

        // When event_id equals blake3(body), it always claims the join.
        prop_assert!(is_joined_record(&digest, &body));

        // Plain non-envelope ASCII prefix fails closed with BodyNotEnvelope.
        let mut plain = b"not-an-envelope:".to_vec();
        plain.extend_from_slice(&body);
        let plain_digest = *blake3::hash(&plain).as_bytes();
        prop_assert!(is_joined_record(&plain_digest, &plain));
        prop_assert_eq!(
            check_join(&plain_digest, &key, &graph, &plain),
            Err(JoinRefusal::BodyNotEnvelope)
        );
        if wrong_event != plain_digest {
            prop_assert!(!is_joined_record(&wrong_event, &plain));
        }
    }

    #[test]
    fn signed_graph_record_passes_check_join_and_rejects_every_mismatch(
        seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        graph_id in prop::array::uniform32(any::<u8>()),
        other_graph in prop::array::uniform32(any::<u8>()),
        namespace in arb_ident(),
        author in arb_ident(),
        payload_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(vk != other_vk);
        prop_assume!(graph_id != other_graph);

        let record = GraphRecord::new(
            LogicalGraphId::new(graph_id),
            vec![Triple::new(
                Term::typed(1, b"urn:audit:1".to_vec()),
                Term::typed(2, b"payload".to_vec()),
                Term::typed(3, payload_bytes),
            )],
        );
        let Ok(signed) = record.sign(&namespace, &author, &sk) else {
            return Ok(());
        };
        let Ok(bytes) = signed.envelope.canonical_bytes() else {
            return Ok(());
        };
        let event_id = *blake3::hash(&bytes).as_bytes();

        // Valid join passes cleanly.
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));

        // 1. Wrong event_id -> EventIdMismatch (still recognized as joined by envelope shape).
        let mut bad_event = event_id;
        bad_event[0] ^= 0x01;
        prop_assert!(is_joined_record(&bad_event, &bytes));
        prop_assert_eq!(
            check_join(&bad_event, &vk, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // 2. Wrong object_id -> ObjectMismatch.
        prop_assert_eq!(
            check_join(&event_id, &vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // 3. Wrong verifying_key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // 4. Tampered canonical bytes (even with recomputed BLAKE3 event_id) never pass.
        if let Some(last) = bytes.last() {
            let mut tampered = bytes.clone();
            let last_idx = tampered.len() - 1;
            tampered[last_idx] = last ^ 0xFF;
            let tampered_event = *blake3::hash(&tampered).as_bytes();
            let res = check_join(&tampered_event, &vk, &graph_id, &tampered);
            prop_assert!(matches!(
                res,
                Err(JoinRefusal::BodyNotValidRecord | JoinRefusal::BodyNotEnvelope)
            ));
        }
    }

    #[test]
    fn check_join_and_is_joined_record_are_panic_free_on_arbitrary_bytes(
        event_id in prop::array::uniform32(any::<u8>()),
        vk in prop::array::uniform32(any::<u8>()),
        obj_id in prop::array::uniform32(any::<u8>()),
        body in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = is_joined_record(&event_id, &body);
        let _ = check_join(&event_id, &vk, &obj_id, &body);
    }
}
