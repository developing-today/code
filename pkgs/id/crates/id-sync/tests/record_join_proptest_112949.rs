//! Property-based tests for `id_sync::federation::record_join` covering
//! `is_joined_record`, `check_join`, and strict `JoinRefusal` precedence (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    namespace: &str,
    signer: &str,
    triples: Vec<(String, String, String)>,
) -> (Vec<u8>, [u8; 32], [u8; 32]) {
    let key = SigningKey::from_bytes(&key_seed);
    let graph_triples = triples
        .into_iter()
        .map(|(s, p, o)| {
            Triple::new(
                Term::typed(1, s.into_bytes()),
                Term::typed(2, p.into_bytes()),
                Term::typed(3, o.into_bytes()),
            )
        })
        .collect();
    let record = GraphRecord::new(LogicalGraphId::new(graph_id), graph_triples);
    let signed = record.sign(namespace, signer, &key).unwrap();
    let bytes = signed.envelope.canonical_bytes().unwrap();
    let event_id = *blake3::hash(&bytes).as_bytes();
    (bytes, event_id, key.verifying_key().to_bytes())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Valid joined records are recognized by `is_joined_record` (whether the
    /// event id matches or not, since the body decodes as a RecordEnvelope)
    /// and accepted by `check_join` with exact four-field binding.
    #[test]
    fn valid_joined_record_accepts_and_enforces_precedence(
        key_seed in any::<[u8; 32]>(),
        other_key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        other_graph_id in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
        namespace in "ns/[a-z0-9_-]{1,12}",
        signer in "[a-z][a-z0-9_-]{1,12}",
        triples in prop::collection::vec(
            ("urn:s:[a-z0-9]{1,8}", "[a-z]{1,8}", "[a-z0-9_-]{1,12}"),
            1..=4,
        ),
    ) {
        let (bytes, event_id, vk) =
            build_signed_record(key_seed, graph_id, &namespace, &signer, triples);
        let other_vk = SigningKey::from_bytes(&other_key_seed)
            .verifying_key()
            .to_bytes();

        prop_assume!(wrong_event_id != event_id);
        prop_assume!(other_graph_id != graph_id);
        prop_assume!(other_vk != vk);

        // Both matching and non-matching event_id still claim the join because
        // `bytes` decodes as a `RecordEnvelope`.
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert!(is_joined_record(&wrong_event_id, &bytes));

        // Exact match succeeds.
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));

        // Precedence 1: EventIdMismatch wins even when object and signer also mismatch.
        prop_assert_eq!(
            check_join(&wrong_event_id, &other_vk, &other_graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Precedence 2: ObjectMismatch wins before SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &other_graph_id, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Precedence 3: SignerMismatch when event_id and object_id match.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    /// Arbitrary non-envelope bytes addressed by their own BLAKE3 digest claim
    /// the join (`is_joined_record == true`) and fail closed with
    /// `BodyNotEnvelope`; mismatched event ids fail with `EventIdMismatch`
    /// before decoding is attempted.
    #[test]
    fn non_envelope_bytes_fail_closed_with_expected_precedence(
        body in prop::collection::vec(any::<u8>(), 0..=96),
        other_event_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
    ) {
        // Prefix with bytes that cannot decode as a valid CBOR RecordEnvelope.
        let mut non_env = vec![0xffu8, 0xfe, 0xfd, 0xfc];
        non_env.extend_from_slice(&body);
        let digest = *blake3::hash(&non_env).as_bytes();
        prop_assume!(other_event_id != digest);

        prop_assert!(is_joined_record(&digest, &non_env));
        prop_assert!(!is_joined_record(&other_event_id, &non_env));

        prop_assert_eq!(
            check_join(&digest, &vk, &object_id, &non_env),
            Err(JoinRefusal::BodyNotEnvelope)
        );
        prop_assert_eq!(
            check_join(&other_event_id, &vk, &object_id, &non_env),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    /// Flipping a byte in the signature tail of a valid envelope and
    /// recomputing the event_id digest passes decode (or fails decode if
    /// structural) and never admits a tampered record.
    #[test]
    fn tampered_envelope_with_recomputed_digest_never_admits(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (mut bytes, _orig_id, vk) = build_signed_record(
            key_seed,
            graph_id,
            "ns/tamper",
            "signer-a",
            vec![("urn:s:1".to_owned(), "pred".to_owned(), "val".to_owned())],
        );
        let last = bytes.len() - 1;
        bytes[last] ^= flip_mask;
        let recomputed_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&recomputed_id, &bytes));
        let res = check_join(&recomputed_id, &vk, &graph_id, &bytes);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotValidRecord | JoinRefusal::BodyNotEnvelope)
        ));
    }
}
