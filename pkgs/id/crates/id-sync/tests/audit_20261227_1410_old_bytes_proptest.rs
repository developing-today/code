//! Property-based tests for `id_sync::old_bytes` (#4406, #25105).
//!
//! Covers `verify_record`, `VerifiedRecord`, `DerivedView`, and `OldBytesError`
//! across `LegacyArtifactJson` and `SignedEnvelopeCbor` profiles, exact BLAKE3
//! digest preservation, immutable original bytes, tamper refusal, and the
//! `MAX_RECORD_BYTES` ceiling.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::LogicalGraphId;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn arb_ascii_ident() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

proptest! {
    #[test]
    fn legacy_artifact_verifies_preserves_original_and_derives_view(
        seed in any::<[u8; 32]>(),
        seq in 1_u64..=10_000,
        kind in arb_ascii_ident(),
        title in arb_ascii_ident(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            seq,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        ) else {
            return Err(TestCaseError::fail("SignedArtifact::sign should succeed"));
        };
        let Ok(bytes) = serde_json::to_vec(&artifact) else {
            return Err(TestCaseError::fail("SignedArtifact should serialize to JSON"));
        };

        let dispatch = ProfileDispatch::default();
        let Ok(record) = verify_record(&bytes, &dispatch) else {
            return Err(TestCaseError::fail("valid SignedArtifact should verify"));
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let Ok(view) = record.derive("artifact-len/v1", |profile, orig| {
            Ok::<(RecordProfile, usize), ()>((profile, orig.len()))
        }) else {
            return Err(TestCaseError::fail("derive should succeed"));
        };
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.derivation, "artifact-len/v1");
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes.len()));
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Truncating valid JSON bytes refuses with Malformed (or Profile if empty).
        let cut = (bytes.len() / 2).max(1);
        prop_assert!(matches!(
            verify_record(&bytes[..cut], &dispatch),
            Err(OldBytesError::Malformed(_))
        ));
    }

    #[test]
    fn signed_envelope_cbor_verifies_and_rejects_tampering(
        seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        ns in arb_ascii_ident(),
        author in arb_ascii_ident(),
        subj in prop::collection::vec(any::<u8>(), 1..=16),
        pred in prop::collection::vec(any::<u8>(), 1..=16),
        obj in prop::collection::vec(any::<u8>(), 1..=24),
        pos_seed in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let graph_record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, subj),
                Term::typed(2, pred),
                Term::typed(3, obj),
            )],
        );
        let Ok(signed) = graph_record.sign(&format!("namespace/{ns}"), &author, &key) else {
            return Err(TestCaseError::fail("GraphRecord::sign should succeed"));
        };
        let Ok(bytes) = signed.envelope.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes should succeed"));
        };

        let dispatch = ProfileDispatch::default();
        let Ok(record) = verify_record(&bytes, &dispatch) else {
            return Err(TestCaseError::fail("valid CBOR envelope should verify"));
        };
        prop_assert_eq!(record.profile(), RecordProfile::SignedEnvelopeCbor);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let mut tampered = bytes;
        let idx = pos_seed % tampered.len();
        tampered[idx] ^= flip_mask;
        prop_assert!(verify_record(&tampered, &dispatch).is_err());
    }

    #[test]
    fn empty_and_leading_whitespace_bytes_fail_profile_detection(
        spaces in 1_usize..=8,
    ) {
        let dispatch = ProfileDispatch::default();
        prop_assert!(matches!(
            verify_record(&[], &dispatch),
            Err(OldBytesError::Profile(_))
        ));
        let mut padded = vec![b' '; spaces];
        padded.extend_from_slice(b"{}");
        prop_assert!(matches!(
            verify_record(&padded, &dispatch),
            Err(OldBytesError::Profile(_))
        ));
    }
}

#[test]
fn oversized_record_is_rejected_before_parsing() {
    let oversized = vec![0_u8; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );
}
