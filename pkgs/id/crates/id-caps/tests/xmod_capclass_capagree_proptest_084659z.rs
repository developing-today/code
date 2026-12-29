//! Cross-module property tests for `cap_class` and `cap_agreement`.
//!
//! Telemetry: model=Gemini (generic), run_utc=2026-12-25T08:46:59Z,
//! run_chicago=2026-12-25T02:46:59-06:00,
//! seed=Gemini|2026-12-25T08:46:59Z|2026-12-25T02:46:59-06:00.

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    SESSION_AGREEMENT_SCHEMA_VERSION, SessionCapabilityAgreement, SilentNarrowingPolicy,
    diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    evaluate_requirements,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};
use proptest::prelude::*;

fn build_agreement(caps: &[String], seq: u64) -> Option<SessionCapabilityAgreement> {
    let expr = CapExpr::AllOf(caps.iter().cloned().map(CapExpr::atom).collect());
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: expr,
        optional: Vec::new(),
    };
    let offer = CapOfferSet::from_owned_names(caps.iter().cloned());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offer,
        client_offers: &offer,
        user_denied: &denied,
        release_digest: "sha256:rel-084659z",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    SessionCapabilityAgreement::from_outcome(
        "world-084659z",
        "sha256:rel-084659z",
        "desktop",
        &outcome,
        vec!["spec-a".to_owned()],
        None,
        seq,
    )
    .ok()
}

fn arb_default_ceiling_subset() -> impl Strategy<Value = Vec<String>> {
    let names: Vec<String> = default_ceiling_names().into_iter().collect();
    prop::collection::btree_set(prop::sample::select(names), 1..=4)
        .prop_map(|s| s.into_iter().collect())
}

proptest! {
    #[test]
    fn cap_class_table_and_registry_lookup_consistency(
        class_idx in 0usize..CAP_CLASSES.len(),
        entry_idx in 0usize..PROVIDER_REGISTRY.entries().len(),
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 1);
        let cls = &CAP_CLASSES[class_idx];
        prop_assert!(is_known_cap_class(cls.id));
        prop_assert_eq!(cap_class(cls.id), Some(cls));
        prop_assert_eq!(resolve_cap_class(cls.id), cls);
        if cls.id == CLASS_NONE {
            prop_assert!(!cls.disclosing());
            prop_assert!(cls.is_none());
        }

        let unknown_id = format!("nonexistent.capclass.{unknown_suffix}");
        prop_assert!(!is_known_cap_class(&unknown_id));
        prop_assert!(cap_class(&unknown_id).is_none());
        prop_assert_eq!(resolve_cap_class(&unknown_id), &UNKNOWN_CAP_CLASS);
        prop_assert!(UNKNOWN_CAP_CLASS.disclosing());
        prop_assert!(UNKNOWN_CAP_CLASS.is_unknown());

        let prov = &PROVIDER_REGISTRY.entries()[entry_idx];
        let resolved = PROVIDER_REGISTRY.class_for_name(prov.name);
        prop_assert_eq!(resolved, prov.cap_class());
        prop_assert_eq!(resolved.id, prov.class);
    }

    #[test]
    fn cap_agreement_integrity_diff_and_silent_narrowing_invariants(
        caps_a in arb_default_ceiling_subset(),
        caps_b in arb_default_ceiling_subset(),
        seq_a in 1u64..1_000,
        seq_b in 1u64..1_000,
    ) {
        let Some(ag_a) = build_agreement(&caps_a, seq_a) else {
            return Err(TestCaseError::fail("agreement A should construct"));
        };
        let Some(ag_b) = build_agreement(&caps_b, seq_b) else {
            return Err(TestCaseError::fail("agreement B should construct"));
        };

        prop_assert_eq!(ag_a.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
        prop_assert!(ag_a.verify_integrity().is_ok());
        prop_assert!(ag_a.matches_peer(&ag_a).is_ok());
        prop_assert_eq!(ag_a.agreement_hash_hex().len(), 64);

        // Self-diff is equivalent and has neither widening nor narrowing.
        let self_diff = diff_agreements(&ag_a, &ag_a, Some(&PROVIDER_REGISTRY));
        prop_assert!(self_diff.is_equivalent());
        prop_assert!(!self_diff.has_widening());
        prop_assert!(!self_diff.has_narrowing());
        prop_assert!(self_diff.is_strictly_narrower_or_equal());

        // Cross-check disclosure_message_set against cap_class::resolve_cap_class.
        // Current contract (cap_diff.rs `message_set`): the set carries
        // maximal capability *class ids*, not message text, and a class
        // drops out when a broader granted class subsumes it — so each
        // disclosing granted cap's class must be *covered by* the set.
        let disclosures = ag_a.disclosure_message_set(&PROVIDER_REGISTRY);
        for cap in &caps_a {
            let cls = PROVIDER_REGISTRY.class_for_name(cap);
            if cls.disclosing() {
                prop_assert!(id_caps::cap_diff::covered_by(&disclosures, cls.id));
            }
        }

        // Diff between A and B: subset relation implies no widening and auto-approval under default silent narrowing.
        let set_a: BTreeSet<&String> = caps_a.iter().collect();
        let set_b: BTreeSet<&String> = caps_b.iter().collect();
        let diff = diff_agreements(&ag_a, &ag_b, Some(&PROVIDER_REGISTRY));
        let policy = SilentNarrowingPolicy::default();
        let decision = evaluate_approval_policy(&ag_a, &ag_b, None, None, Some(&PROVIDER_REGISTRY), &policy);
        if set_b.is_subset(&set_a) {
            prop_assert!(!diff.has_widening());
            prop_assert!(diff.is_strictly_narrower_or_equal());
            prop_assert!(decision.is_auto_approved());
        } else {
            prop_assert!(diff.has_widening());
            prop_assert!(!decision.is_auto_approved());
        }
    }
}
