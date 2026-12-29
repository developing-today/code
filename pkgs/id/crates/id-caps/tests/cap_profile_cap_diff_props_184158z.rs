//! Property-based tests for `cap_profile` and `cap_diff` invariants.
//!
//! Run tag: 184158z | Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX,
    CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES, CLASS_NET_OUT,
    CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause,
};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    "net.host.example.com",
    "net.host.api.internal",
];

fn arb_class() -> impl Strategy<Value = &'static str> {
    (0..KNOWN_CLASSES.len()).prop_map(|idx| KNOWN_CLASSES[idx])
}

fn arb_registry_idx() -> impl Strategy<Value = usize> {
    0..PROVIDER_REGISTRY.len()
}

proptest! {
    #[test]
    fn cap_name_parse_round_trips_registry_and_rejects_unknown(
        idx in arb_registry_idx(),
        suffix in "[a-z0-9_]{1,12}",
    ) {
        let entry = &PROVIDER_REGISTRY[idx];
        let Ok(parsed) = CapName::parse(entry.name) else {
            return Err(TestCaseError::fail("registry capability name must parse"));
        };
        prop_assert_eq!(parsed.as_str(), entry.name);
        prop_assert_eq!(parsed.manifest().name, entry.name);

        let unknown = format!("unregistered.cap.{suffix}");
        prop_assert_eq!(
            CapName::parse(&unknown),
            Err(CapProfileError::UnknownCap(unknown))
        );
    }

    #[test]
    fn typed_cap_profile_doc_round_trip_and_subset_algebra(
        req_idxs in prop::collection::vec(arb_registry_idx(), 1..5),
        opt_idxs in prop::collection::vec(arb_registry_idx(), 0..4),
    ) {
        let req_atoms: Vec<CapExpr> = req_idxs
            .iter()
            .map(|&i| CapExpr::atom(PROVIDER_REGISTRY[i].name))
            .collect();
        let mut optional = Vec::new();
        for (pos, &i) in opt_idxs.iter().enumerate() {
            optional.push(OptionalClause {
                id: format!("opt_{pos}"),
                expr: CapExpr::atom(PROVIDER_REGISTRY[i].name),
                degrade_note: Some(format!("degrade {pos}")),
            });
        }

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(req_atoms),
            optional,
        };
        let Ok(profile) = TypedCapProfile::from_doc(&doc) else {
            return Err(TestCaseError::fail("valid registry doc must build TypedCapProfile"));
        };
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert!(profile.is_subset_of(&profile));
        prop_assert!(profile.names_not_in(&profile).is_empty());
        prop_assert!(profile.required_names_not_in(&profile).is_empty());
        prop_assert_eq!(profile.has_optional(), !opt_idxs.is_empty());

        let union_names: BTreeSet<CapName> = profile
            .required_names()
            .union(&profile.optional_names())
            .copied()
            .collect();
        prop_assert_eq!(profile.names(), union_names);
        for name in profile.names() {
            prop_assert!(profile.contains(name));
        }
    }

    #[test]
    fn cap_diff_subsumes_net_host_validation_and_bottom_element(
        host in "[a-z0-9.-]{1,24}",
        cls in arb_class(),
    ) {
        // Reflexivity and CLASS_NONE bottom element.
        prop_assert!(subsumes(cls, cls));
        prop_assert!(subsumes(cls, CLASS_NONE));

        // Valid net.host.<host> is subsumed by net.out, never vice versa.
        let narrow = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &narrow));
        prop_assert!(!subsumes(&narrow, CLASS_NET_OUT));

        // Wildcard, empty, or whitespace hosts are never subsumed by net.out.
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        let wild = format!("net.host.*.{host}");
        prop_assert!(!subsumes(CLASS_NET_OUT, &wild));
        let ws = format!("net.host.{host} bad");
        prop_assert!(!subsumes(CLASS_NET_OUT, &ws));
    }

    #[test]
    fn cap_diff_maximal_classes_idempotent_and_compare_duality(
        base_vec in prop::collection::vec(arb_class(), 0..6),
        new_vec in prop::collection::vec(arb_class(), 0..6),
    ) {
        let baseline: BTreeSet<&str> = base_vec.into_iter().collect();
        let new_set: BTreeSet<&str> = new_vec.into_iter().collect();

        let max_b = maximal_classes(&baseline);
        prop_assert_eq!(maximal_classes(&max_b), max_b.clone());
        for &c in &baseline {
            prop_assert!(covered_by(&max_b, c));
        }

        let diff = compare(&baseline, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.len(), diff.new_classes.len());
        // Comparing a set against itself is always silent.
        let self_diff = compare(&baseline, &baseline);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());

        // Uncomputable diff always fails closed with CLASS_UNKNOWN.
        let fail_closed = uncomputable_diff();
        prop_assert!(fail_closed.triggers());
        prop_assert!(fail_closed.has_unknown());
        prop_assert!(fail_closed.contains(CLASS_UNKNOWN));
    }
}
