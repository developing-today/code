#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Additive audit property-based test suite for `id_store::admission`
//! (slice 9110-06; Refs #10192, #17179, #20568, #20411, #5884, #4405).
//!
//! Validates boundary and fail-closed invariants complementary to existing
//! admission tests:
//! - Exact 255-byte vs 256-byte length boundaries, control-byte, whitespace,
//!   and non-ASCII rejection on `OperationId` and `HookId`
//! - `Annotation` namespace/key label validation with arbitrary binary payloads
//! - `AdmissionClaims::bridge` author-key permutation/dedup invariance and
//!   rejection of empty `peer_id`, `binding_id`, or `topic`
//! - `LifecycleRejection` stage/class taxonomy and non-empty `Display`
//!   formatting across lifecycle variants
//! - `FilePolicyEpochSource` corrupt-file fail-closed detection, cross-reopen
//!   durability, and strict monotonic regression rejection

use id_store::admission::{
    AdmissionClaims, Annotation, FilePolicyEpochSource, HookId, LifecycleRejection,
    MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, OperationId,
    POLICY_EPOCH_UNREADABLE, PolicyEpochError, PolicyEpochSource,
};
use proptest::prelude::*;
use tempfile::TempDir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_operation_id_and_hook_id_exact_length_and_control_boundaries(
        prefix in "[a-zA-Z0-9._-]{0,16}",
        suffix in "[a-zA-Z0-9._-]{0,16}",
        bad_byte in prop_oneof![
            0x00u8..=0x20u8,
            Just(0x7Fu8),
            0x80u8..=0xFFu8,
        ],
        extra_len in 1usize..=32usize,
    ) {
        // Exact 255 visible ASCII bytes must succeed and round-trip Display/as_str.
        let exact_255 = "k".repeat(255);
        let op_255 = OperationId::new(exact_255.clone()).unwrap();
        let hook_255 = HookId::new(exact_255.clone()).unwrap();
        prop_assert_eq!(op_255.as_str(), exact_255.as_str());
        prop_assert_eq!(op_255.to_string(), exact_255.clone());
        prop_assert_eq!(hook_255.as_str(), exact_255.as_str());
        prop_assert_eq!(hook_255.to_string(), exact_255);

        // 256+ bytes must fail with InvalidLabel (stage "input", class "malformed").
        let over_255 = "k".repeat(255 + extra_len);
        let op_over_err = OperationId::new(over_255.clone()).unwrap_err();
        let hook_over_err = HookId::new(over_255).unwrap_err();
        prop_assert_eq!(op_over_err.stage(), "input");
        prop_assert_eq!(op_over_err.class(), "malformed");
        prop_assert_eq!(hook_over_err.stage(), "input");
        prop_assert_eq!(hook_over_err.class(), "malformed");

        // Any control, whitespace, or non-ASCII character must fail.
        let bad_char = char::from(bad_byte);
        let tainted = format!("{prefix}{bad_char}{suffix}");
        prop_assert!(OperationId::new(tainted.clone()).is_err());
        prop_assert!(HookId::new(tainted).is_err());
    }

    #[test]
    fn prop_annotation_validates_labels_and_preserves_binary_payloads(
        ns in "[a-zA-Z0-9._/-]{1,48}",
        key in "[a-zA-Z0-9._/-]{1,48}",
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        ws_char in prop_oneof![Just(' '), Just('\t'), Just('\n'), Just('\r')],
    ) {
        prop_assert!(MAX_ANNOTATIONS_TOTAL >= MAX_ANNOTATIONS_PER_HOOK);
        prop_assert!(MAX_ANNOTATION_BYTES_PER_HOOK >= 256);

        let ann = Annotation::new(ns.clone(), key.clone(), payload.clone()).unwrap();
        prop_assert_eq!(ann.namespace(), ns.as_str());
        prop_assert_eq!(ann.key(), key.as_str());
        prop_assert_eq!(ann.value(), payload.as_slice());

        // Whitespace in namespace or key must be rejected with InvalidLabel.
        let bad_ns = format!("{ns}{ws_char}x");
        let ns_err = Annotation::new(bad_ns, key.clone(), payload.clone()).unwrap_err();
        prop_assert_eq!(ns_err.stage(), "input");
        prop_assert_eq!(ns_err.class(), "malformed");
        prop_assert!(!ns_err.to_string().is_empty());

        let bad_key = format!("{key}{ws_char}y");
        let key_err = Annotation::new(ns, bad_key, payload).unwrap_err();
        prop_assert_eq!(key_err.stage(), "input");
        prop_assert_eq!(key_err.class(), "malformed");
        prop_assert!(!key_err.to_string().is_empty());
    }

    #[test]
    fn prop_admission_claims_bridge_is_order_and_dup_invariant_and_rejects_empty_fields(
        peer in "[a-z0-9._-]{1,24}",
        binding in "[a-z0-9._-]{1,24}",
        topic in "[a-z0-9/._-]{1,24}",
        peer_key in prop::option::of(any::<[u8; 32]>()),
        author_keys in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
    ) {
        let claims_a = AdmissionClaims::bridge(
            peer.clone(),
            binding.clone(),
            topic.clone(),
            peer_key,
            author_keys.clone(),
        )
        .unwrap();

        let mut rev_dup = author_keys;
        rev_dup.reverse();
        rev_dup.extend(claims_a.author_keys().iter().copied());
        let claims_b = AdmissionClaims::bridge(
            peer.clone(),
            binding.clone(),
            topic.clone(),
            peer_key,
            rev_dup,
        )
        .unwrap();

        prop_assert_eq!(claims_a.author_keys(), claims_b.author_keys());
        prop_assert_eq!(claims_a.peer_key(), peer_key.as_ref());

        // Empty peer_id, binding_id, or topic must fail with InvalidLabel.
        let empty_peer = AdmissionClaims::bridge("", binding.clone(), topic.clone(), peer_key, vec![])
            .unwrap_err();
        prop_assert_eq!(empty_peer.stage(), "input");
        prop_assert_eq!(empty_peer.class(), "malformed");

        let empty_binding = AdmissionClaims::bridge(peer.clone(), "", topic.clone(), peer_key, vec![])
            .unwrap_err();
        prop_assert_eq!(empty_binding.stage(), "input");
        prop_assert_eq!(empty_binding.class(), "malformed");

        let empty_topic = AdmissionClaims::bridge(peer, binding, "", peer_key, vec![]).unwrap_err();
        prop_assert_eq!(empty_topic.stage(), "input");
        prop_assert_eq!(empty_topic.class(), "malformed");
    }

    #[test]
    fn prop_lifecycle_rejection_taxonomy_and_display_are_stable(
        op_raw in "[a-zA-Z0-9._-]{1,24}",
        hook_raw in "[a-zA-Z0-9._-]{1,24}",
        msg in "[a-zA-Z0-9 _.-]{1,40}",
    ) {
        let op = OperationId::new(op_raw).unwrap();
        let hook = HookId::new(hook_raw).unwrap();

        let cases = [
            (
                LifecycleRejection::Replay {
                    operation_id: op.clone(),
                    problem: msg.clone(),
                },
                "replay",
                "replay",
            ),
            (
                LifecycleRejection::ReentrantOperation {
                    operation_id: op,
                },
                "replay",
                "reentrant",
            ),
            (
                LifecycleRejection::Vetoed {
                    hook: hook.clone(),
                    reason: msg.clone(),
                },
                "prepare",
                "vetoed",
            ),
            (
                LifecycleRejection::HookContract {
                    hook,
                    problem: msg.clone(),
                },
                "prepare",
                "hook_contract",
            ),
            (
                LifecycleRejection::CommitFailed {
                    problem: msg.clone(),
                },
                "commit",
                "commit_failed",
            ),
            (
                LifecycleRejection::OutboxUnavailable { problem: msg },
                "outbox",
                "outbox_unavailable",
            ),
        ];

        for (rejection, expected_stage, expected_class) in cases {
            prop_assert_eq!(rejection.stage(), expected_stage);
            prop_assert_eq!(rejection.class(), expected_class);
            prop_assert!(!rejection.to_string().is_empty());
        }
    }

    #[test]
    fn prop_file_policy_epoch_source_persists_across_reopen_and_rejects_corrupt_content(
        initial in 0u64..1_000_000_000u64,
        step in 1u64..10_000u64,
        corrupt in "[a-zA-Z!@#$%^&*()_+=]{1,32}",
    ) {
        prop_assert_eq!(POLICY_EPOCH_UNREADABLE, u64::MAX);

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("audit_policy.epoch");

        // Advance and verify durability across a fresh FilePolicyEpochSource handle.
        let src1 = FilePolicyEpochSource::new(&path);
        prop_assert_eq!(src1.current_epoch(), Err(PolicyEpochError::Missing));
        prop_assert_eq!(src1.advance_to(initial), Ok(initial));

        let next = initial.saturating_add(step);
        prop_assert_eq!(src1.advance_to(next), Ok(next));

        let src2 = FilePolicyEpochSource::new(&path);
        prop_assert_eq!(src2.current_epoch(), Ok(next));
        prop_assert_eq!(
            src2.advance_to(initial),
            Err(PolicyEpochError::Regression {
                current: next,
                attempted: initial,
            })
        );

        // Overwriting the epoch file with non-numeric bytes must fail closed as Corrupt.
        std::fs::write(&path, corrupt.as_bytes()).unwrap();
        prop_assert!(matches!(
            src2.current_epoch(),
            Err(PolicyEpochError::Corrupt { .. })
        ), "assertion failed");
    }
}
