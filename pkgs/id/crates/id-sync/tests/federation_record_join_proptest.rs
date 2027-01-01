//! Property-based tests for `id_sync::federation::record_join` covering
//! `is_joined_record`, `check_join`, and all `JoinRefusal` error paths.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    namespace: &str,
    signer: &str,
    subject: &str,
    predicate: &str,
    object: &str,
) -> Result<(Vec<u8>, [u8; 32], [u8; 32]), String> {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subject.as_bytes().to_vec()),
            Term::typed(2, predicate.as_bytes().to_vec()),
            Term::typed(3, object.as_bytes().to_vec()),
        )],
    );
    let signed = record
        .sign(namespace, signer, &key)
        .map_err(|e| e.to_string())?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|e| e.to_string())?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    Ok((bytes, event_id, key.verifying_key().to_bytes()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_signed_record_passes_join_checks_and_detects_mismatches(
        key_seed in any::<[u8; 32]>(),
        other_key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        other_graph_id in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
        namespace in "namespace/[a-z0-9_-]{1,16}",
        signer in "[a-z][a-z0-9_-]{1,16}",
        subject in "urn:item:[a-z0-9]{1,16}",
        predicate in "[a-z]{1,12}",
        object in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let Ok((bytes, event_id, vk)) = build_signed_record(
            key_seed,
            graph_id,
            &namespace,
            &signer,
            &subject,
            &predicate,
            &object,
        ) else {
            prop_assert!(false, "valid GraphRecord must sign and serialize");
            return Ok(());
        };

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));

        if wrong_event_id != event_id {
            prop_assert!(is_joined_record(&wrong_event_id, &bytes));
            prop_assert_eq!(
                check_join(&wrong_event_id, &vk, &graph_id, &bytes),
                Err(JoinRefusal::EventIdMismatch)
            );
        }

        if other_graph_id != graph_id {
            prop_assert_eq!(
                check_join(&event_id, &vk, &other_graph_id, &bytes),
                Err(JoinRefusal::ObjectMismatch)
            );
        }

        let other_vk = SigningKey::from_bytes(&other_key_seed)
            .verifying_key()
            .to_bytes();
        if other_vk != vk {
            prop_assert_eq!(
                check_join(&event_id, &other_vk, &graph_id, &bytes),
                Err(JoinRefusal::SignerMismatch)
            );
        }
    }

    #[test]
    fn non_envelope_bytes_classify_by_digest_and_fail_body_not_envelope(
        body in prop::collection::vec(any::<u8>(), 0..256),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        unrelated_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());
        let digest = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &verifying_key, &object_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        if unrelated_id != digest {
            prop_assert!(!is_joined_record(&unrelated_id, &body));
            prop_assert_eq!(
                check_join(&unrelated_id, &verifying_key, &object_id, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }
    }

    #[test]
    fn mutated_signed_envelope_is_refused_even_with_recomputed_event_id(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let Ok((mut bytes, _orig_id, vk)) = build_signed_record(
            key_seed,
            graph_id,
            "namespace/test",
            "alice",
            "urn:item:1",
            "body",
            "payload",
        ) else {
            prop_assert!(false, "valid GraphRecord must sign and serialize");
            return Ok(());
        };
        prop_assume!(!bytes.is_empty());
        let idx = flip_idx % bytes.len();
        bytes[idx] ^= flip_mask;
        let recomputed_id = *blake3::hash(&bytes).as_bytes();

        let outcome = check_join(&recomputed_id, &vk, &graph_id, &bytes);
        prop_assert!(
            matches!(
                outcome,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "mutated signed envelope must not pass check_join: got {outcome:?}"
        );
    }
}
