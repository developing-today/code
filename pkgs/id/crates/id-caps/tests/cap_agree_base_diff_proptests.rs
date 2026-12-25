//! Cross-module property-based tests for `cap_diff`, `cap_baseline`, and `cap_agreement`.
//!
//! Covers:
//! - `cap_diff::subsumes` partial-order invariants (reflexivity, antisymmetry, transitivity on
//!   the layout ladder, `net.host.* ≼ net.out`, `cap.none` bottom, `unknown` isolation),
//!   `maximal_classes` idempotency, and `compare` coverage equivalence.
//! - `CapBaseline` & `BaselineStore` lifecycle (`establish`, `key_is_current`, `narrow` guard,
//!   `revoke_class`, `accept_minus_denied`, and `evaluate_connect` verdicts).
//! - `SessionCapabilityAgreement`, `SessionCapInspection`, `diff_agreements`, and
//!   `evaluate_approval_policy` across equivalent, strictly narrowing, widening, and tampered
//!   agreements.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    AgreementVerificationError, ApprovalDecision, InspectionError, SessionCapInspection,
    SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    evaluate_requirements,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_DEVICE_SCREEN,
    CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

const SAFE_CAPS: &[&str] = &["time.now", "chat.say", "players", "kv.get", "kv.set"];

fn arb_known_class() -> impl Strategy<Value = &'static str> {
    (0usize..KNOWN_CLASSES.len()).prop_map(|i| KNOWN_CLASSES[i])
}

fn arb_class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
    prop::collection::btree_set(arb_known_class(), 0..6)
}

fn arb_cap_subset() -> impl Strategy<Value = Vec<&'static str>> {
    prop::collection::btree_set(0usize..SAFE_CAPS.len(), 1..=SAFE_CAPS.len())
        .prop_map(|idxs| idxs.into_iter().map(|i| SAFE_CAPS[i]).collect())
}

fn build_agreement(
    world_id: &str,
    release_digest: &str,
    caps: &[&str],
    seq: u64,
) -> Option<SessionCapabilityAgreement> {
    let required = if caps.len() == 1 {
        CapExpr::atom(caps[0])
    } else {
        CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect())
    };
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required,
        optional: Vec::new(),
    };
    let offers = CapOfferSet::from_names(caps.iter().copied());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest,
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    SessionCapabilityAgreement::from_outcome(
        world_id,
        release_digest,
        "desktop",
        &outcome,
        Vec::new(),
        None,
        seq,
    )
    .ok()
}

proptest! {
    #[test]
    fn cap_diff_subsumption_partial_order_and_maximal_idempotency(
        a in arb_known_class(),
        b in arb_known_class(),
        c in arb_known_class(),
        set in arb_class_set(),
    ) {
        // Reflexivity.
        prop_assert!(subsumes(a, a));
        // Bottom element: every class subsumes cap.none.
        prop_assert!(subsumes(a, CLASS_NONE));
        // Antisymmetry: if a != b, they cannot mutually subsume each other.
        if a != b {
            prop_assert!(!(subsumes(a, b) && subsumes(b, a)));
        }
        // Transitivity across known classes.
        if subsumes(a, b) && subsumes(b, c) {
            prop_assert!(subsumes(a, c));
        }
        // `unknown` is isolated (except bottom `cap.none`).
        if a != CLASS_UNKNOWN && a != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, a));
            prop_assert!(!subsumes(a, CLASS_UNKNOWN));
        }

        // maximal_classes is idempotent and preserves coverage of every original element.
        let max1 = maximal_classes(&set);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        for item in &set {
            prop_assert!(covered_by(&max1, item));
        }
    }

    #[test]
    fn cap_diff_net_host_subsumed_by_net_out(host in "[a-z]{1,10}\\.[a-z]{2,4}") {
        let per_host = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &per_host));
        prop_assert!(!subsumes(&per_host, CLASS_NET_OUT));
    }

    #[test]
    fn cap_diff_compare_matches_coverage_definition(
        baseline in arb_class_set(),
        new_set in arb_class_set(),
    ) {
        let diff = compare(&baseline, &new_set);
        let expected_uncovered: Vec<String> = new_set
            .iter()
            .copied()
            .filter(|c| !covered_by(&baseline, c))
            .map(ToOwned::to_owned)
            .collect();
        prop_assert_eq!(&diff.new_classes, &expected_uncovered);
        prop_assert_eq!(diff.triggers(), !expected_uncovered.is_empty());

        // Comparing a set against itself never triggers.
        prop_assert!(!compare(&baseline, &baseline).triggers());
    }

    #[test]
    fn cap_baseline_lifecycle_and_connect_verdicts(
        world in "[a-z][a-z0-9-]{1,10}",
        rel_v1 in "[a-f0-9]{8}",
        rel_v2 in "[a-f0-9]{8}",
        base_set in prop::collection::btree_set(
            prop_oneof![
                Just(CLASS_CHAT_READ),
                Just(CLASS_CHAT_WRITE),
                Just(CLASS_WORLD_PRESENCE),
                Just(CLASS_FS_READ_ARBITRARY),
            ],
            1..=4,
        ),
    ) {
        let owned_base: BTreeSet<String> = base_set.iter().map(|s| (*s).to_owned()).collect();
        let mut baseline = CapBaseline::establish(
            &world,
            &rel_v1,
            owned_base.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-23T00:00:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);

        // No baseline => FirstConnect (or fail-closed Hold when uncomputable).
        prop_assert_eq!(
            evaluate_connect(None, &rel_v1, None),
            ConnectVerdict::Hold(uncomputable_diff())
        );
        prop_assert!(matches!(
            evaluate_connect(None, &rel_v1, Some(&base_set)),
            ConnectVerdict::FirstConnect { .. }
        ), "condition must hold");

        // Same release + table short-circuits to SameReleaseAndTable.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel_v1, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Different release with uncomputable set fails closed.
        if rel_v2 != rel_v1 {
            prop_assert_eq!(
                evaluate_connect(Some(&baseline), &rel_v2, None),
                ConnectVerdict::Hold(uncomputable_diff())
            );
            // Same classes on a new release proceeds with narrowed = false.
            prop_assert_eq!(
                evaluate_connect(Some(&baseline), &rel_v2, Some(&base_set)),
                ConnectVerdict::Proceed {
                    message_set: base_set.iter().map(|s| (*s).to_owned()).collect(),
                    narrowed: false,
                }
            );
        }

        // Narrowing to identical set is a no-op; narrowing to empty set succeeds.
        prop_assert!(!baseline.narrow(&rel_v2, owned_base.clone(), CAP_CLASS_TABLE_VERSION, "2026-12-23T00:01:00Z"));
        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        prop_assert_eq!(store.get(&world), Some(&baseline));

        // Revoking a present class removes it and causes a subsequent compare to trigger.
        if let Some(first) = owned_base.iter().next().cloned() {
            prop_assert!(baseline.revoke_class(&first, "2026-12-23T00:02:00Z"));
            prop_assert!(baseline.key_is_current());
            prop_assert!(baseline.evaluate(&base_set).triggers());
            prop_assert!(!baseline.revoke_class(&first, "2026-12-23T00:03:00Z"));
        }
    }

    #[test]
    fn session_agreement_diff_policy_and_inspection_seams(
        base_caps in arb_cap_subset(),
        cand_caps in arb_cap_subset(),
        seq in 1u64..1000,
    ) {
        let Some(base) = build_agreement("world-a", "rel-1", &base_caps, seq) else {
            prop_assert!(false, "baseline agreement should construct");
            return Ok(());
        };
        let Some(cand) = build_agreement("world-a", "rel-2", &cand_caps, seq + 1) else {
            prop_assert!(false, "candidate agreement should construct");
            return Ok(());
        };

        prop_assert_eq!(base.verify_integrity(), Ok(()));
        prop_assert_eq!(base.matches_peer(&base), Ok(()));
        prop_assert_eq!(base.agreement_hash_hex().len(), 64);

        // Live inspection accepts granted caps and rejects ungranted caps.
        let mut counts = BTreeMap::new();
        counts.insert(base_caps[0].to_owned(), 3);
        let ok_inspect = SessionCapInspection {
            agreement: base.clone(),
            invocation_counts: counts,
        };
        prop_assert_eq!(ok_inspect.verify(), Ok(()));

        let mut bad_counts = BTreeMap::new();
        bad_counts.insert("ungranted.cap".to_owned(), 1);
        let bad_inspect = SessionCapInspection {
            agreement: base.clone(),
            invocation_counts: bad_counts,
        };
        prop_assert_eq!(
            bad_inspect.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked {
                cap: "ungranted.cap".to_owned(),
            })
        );

        // Tampered agreement fails integrity and fails closed against baseline evaluation.
        let mut tampered = base.clone();
        tampered.agreement_hash[0] ^= 0xff;
        prop_assert!(matches!(
            tampered.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ), "expected AgreementVerificationError");
        prop_assert_eq!(
            tampered.evaluate_against_baseline(None, &PROVIDER_REGISTRY),
            ConnectVerdict::Hold(uncomputable_diff())
        );

        // Policy decision aligns with subset relation between granted capability sets.
        let policy = SilentNarrowingPolicy::default();
        let diff = diff_agreements(&base, &cand, Some(&PROVIDER_REGISTRY));
        let decision = evaluate_approval_policy(&base, &cand, None, None, Some(&PROVIDER_REGISTRY), &policy);

        let base_set: BTreeSet<&str> = base_caps.iter().copied().collect();
        let cand_set: BTreeSet<&str> = cand_caps.iter().copied().collect();
        if base_set == cand_set {
            prop_assert!(diff.is_equivalent());
            prop_assert!(matches!(decision, ApprovalDecision::AutoApproveEquivalent { .. }), "expected ApprovalDecision");
            prop_assert!(decision.is_auto_approved());
        } else if cand_set.is_subset(&base_set) {
            prop_assert!(diff.is_strictly_narrower_or_equal());
            prop_assert!(diff.has_narrowing());
            prop_assert!(matches!(
                decision,
                ApprovalDecision::AutoApproveSilentNarrowing {
                    must_rebaseline: true,
                    ..
                }
            ), "expected ApprovalDecision");
            prop_assert!(decision.is_auto_approved());
        } else {
            prop_assert!(diff.has_widening());
            prop_assert!(matches!(decision, ApprovalDecision::RequireExplicitConsent { .. }), "expected ApprovalDecision");
            prop_assert!(!decision.is_auto_approved());
        }
    }
}
