//! Property-based tests for `id_store::admission` (`OperationId`, `HookId`,
//! `AdmissionClaims::bridge` canonical key sorting/deduplication, and
//! `Annotation` label validation).

use std::collections::BTreeSet;

use id_core::admission_gate::MAX_CONTEXT_BYTES;
use id_store::admission::{
    AdmissionClaims, Annotation, HookId, LifecycleRejection, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, OperationId,
};
use proptest::prelude::*;

fn is_valid_label(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_CONTEXT_BYTES && s.bytes().all(|b| b.is_ascii_graphic())
}

fn arb_valid_label() -> impl Strategy<Value = String> {
    "[!-~]{1,32}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OperationId::new` and `HookId::new` must accept a string iff it is
    /// 1..=MAX_CONTEXT_BYTES visible ASCII graphic bytes, and reject all other
    /// inputs with `LifecycleRejection::InvalidLabel`.
    #[test]
    fn prop_operation_and_hook_id_label_validation(
        raw in any::<String>(),
    ) {
        let valid = is_valid_label(&raw);
        let op_res = OperationId::new(raw.clone());
        let hook_res = HookId::new(raw.clone());

        if valid {
            let Ok(op_id) = op_res else {
                return Err(TestCaseError::fail("valid OperationId rejected"));
            };
            let Ok(hook_id) = hook_res else {
                return Err(TestCaseError::fail("valid HookId rejected"));
            };
            prop_assert_eq!(op_id.as_str(), raw.as_str());
            prop_assert_eq!(op_id.to_string(), raw.clone());
            prop_assert_eq!(hook_id.as_str(), raw.as_str());
            prop_assert_eq!(hook_id.to_string(), raw);
        } else {
            prop_assert!(matches!(
                op_res,
                Err(LifecycleRejection::InvalidLabel { field: "operation_id", .. })
            ), "expected Err");
            prop_assert!(matches!(
                hook_res,
                Err(LifecycleRejection::InvalidLabel { field: "hook_id", .. })
            ), "expected Err");
        }
    }

    /// `OperationId::new` and `HookId::new` must accept length `MAX_CONTEXT_BYTES`
    /// and reject `MAX_CONTEXT_BYTES + 1`.
    #[test]
    fn prop_label_exact_length_boundary(ch in b'!'..=b'~') {
        let exact = std::iter::repeat_n(ch as char, MAX_CONTEXT_BYTES).collect::<String>();
        let over = std::iter::repeat_n(ch as char, MAX_CONTEXT_BYTES + 1).collect::<String>();

        prop_assert!(OperationId::new(exact.clone()).is_ok());
        prop_assert!(HookId::new(exact).is_ok());
        prop_assert!(matches!(
            OperationId::new(over.clone()),
            Err(LifecycleRejection::InvalidLabel { .. })
        ), "expected Err");
        prop_assert!(matches!(
            HookId::new(over),
            Err(LifecycleRejection::InvalidLabel { .. })
        ), "expected Err");
    }

    /// `AdmissionClaims::bridge` must sort and deduplicate `author_keys`
    /// canonically while preserving validated labels and optional `peer_key`.
    #[test]
    fn prop_admission_claims_bridge_canonical_author_keys(
        peer_id in arb_valid_label(),
        binding_id in arb_valid_label(),
        topic in arb_valid_label(),
        peer_key in proptest::option::of(any::<[u8; 32]>()),
        author_keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=16),
    ) {
        let expected_keys: Vec<[u8; 32]> = author_keys
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let Ok(claims) = AdmissionClaims::bridge(
            peer_id.clone(),
            binding_id.clone(),
            topic.clone(),
            peer_key,
            author_keys,
        ) else {
            return Err(TestCaseError::fail("valid bridge claims rejected"));
        };

        prop_assert_eq!(claims.peer_id(), peer_id.as_str());
        prop_assert_eq!(claims.binding_id(), binding_id.as_str());
        prop_assert_eq!(claims.topic(), topic.as_str());
        prop_assert_eq!(claims.peer_key(), peer_key.as_ref());
        prop_assert_eq!(claims.author_keys(), expected_keys.as_slice());
    }

    /// `Annotation::new` must validate both `namespace` and `key` as visible
    /// ASCII labels while preserving arbitrary binary value bytes verbatim.
    #[test]
    fn prop_annotation_validation_and_payload_preservation(
        ns in any::<String>(),
        key in any::<String>(),
        val in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let res = Annotation::new(ns.clone(), key.clone(), val.clone());
        if is_valid_label(&ns) && is_valid_label(&key) {
            let Ok(ann) = res else {
                return Err(TestCaseError::fail("valid Annotation rejected"));
            };
            prop_assert_eq!(ann.namespace(), ns.as_str());
            prop_assert_eq!(ann.key(), key.as_str());
            prop_assert_eq!(ann.value(), val.as_slice());
        } else {
            prop_assert!(matches!(res, Err(LifecycleRejection::InvalidLabel { .. })), "expected Err");
        }
    }
}

#[test]
fn admission_budget_constants_are_positive_and_consistent() {
    assert_eq!(MAX_ANNOTATIONS_PER_HOOK, 8);
    assert_eq!(MAX_ANNOTATION_BYTES_PER_HOOK, 1024);
    assert_eq!(MAX_ANNOTATIONS_TOTAL, 64);
    assert!(MAX_ANNOTATIONS_TOTAL >= MAX_ANNOTATIONS_PER_HOOK);
}
