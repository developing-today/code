//! Property-based tests for `cap_profile` and `cap_disclosure`
//! (Run 094349z; Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const SAMPLE_CAPS: [&str; 6] = [
    "layout.self",
    "embed.slot",
    "layout.inspect.page",
    "http.fetch",
    "clock.now",
    "storage.local",
];

fn valid_registry_cap_names() -> Vec<&'static str> {
    SAMPLE_CAPS
        .into_iter()
        .filter(|name| PROVIDER_REGISTRY.get(name).is_some())
        .collect()
}

fn certified_used_caps(caps: &BTreeSet<String>) -> Result<UsedCaps, String> {
    let record = serde_json::json!({
        "v": 1,
        "subject": "proptest-world-094349z",
        "used": caps.iter().collect::<Vec<_>>(),
        "certified": true,
        "entry_points": ["main"],
        "scope": "whole-world",
    });
    UsedCaps::parse_record(&record.to_string())
        .map(|(_, used)| used)
        .map_err(|err| format!("{err}"))
}

fn uncertified_used_caps(caps: BTreeSet<String>, partial: bool) -> Result<UsedCaps, String> {
    let entry_points: BTreeSet<String> = ["main".to_owned()].into_iter().collect();
    UsedCaps::new(caps, false, entry_points, partial, BTreeSet::new())
        .map_err(|err| format!("{err}"))
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = valid_registry_cap_names();
    prop::collection::vec(0..pool.len(), 0..=pool.len()).prop_map(move |indices| {
        indices
            .into_iter()
            .map(|idx| pool[idx].to_owned())
            .collect()
    })
}

proptest! {
    #[test]
    fn cap_name_parse_accepts_known_and_rejects_unknown_or_probe(
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
        prop_assert_eq!(
            CapName::parse("*"),
            Err(CapProfileError::UnknownCapability {
                name: "*".to_owned(),
            })
        );
        prop_assert_eq!(
            CapName::parse("<unknown>"),
            Err(CapProfileError::UnknownCapability {
                name: "<unknown>".to_owned(),
            })
        );
        let bogus = format!("bogus.cap.{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&bogus),
            Err(CapProfileError::UnknownCapability { name: bogus })
        );

        for name in valid_registry_cap_names() {
            let Ok(parsed) = CapName::parse(name) else {
                prop_assert!(false, "registered capability must parse: {}", name);
                return Ok(());
            };
            prop_assert_eq!(parsed.as_str(), name);
            prop_assert_eq!(format!("{parsed}"), name);
        }
    }

    #[test]
    fn typed_cap_profile_doc_round_trip_and_set_algebra(
        req_set in arb_cap_subset(),
        opt_set in arb_cap_subset(),
        other_set in arb_cap_subset(),
    ) {
        let req_expr = CapExpr::AllOf(
            req_set
                .iter()
                .map(|c| CapExpr::atom_with_params(c.clone(), BTreeMap::new()))
                .collect(),
        );
        let optional = if opt_set.is_empty() {
            Vec::new()
        } else {
            vec![OptionalClause {
                id: "opt-094349z".to_owned(),
                expr: CapExpr::AnyOf(
                    opt_set
                        .iter()
                        .map(|c| CapExpr::atom(c.clone()))
                        .collect(),
                ),
                degrade_note: Some("falls back cleanly".to_owned()),
            }]
        };
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: req_expr,
            optional,
        };
        let Ok(profile) = TypedCapProfile::from_doc(&doc) else {
            prop_assert!(false, "valid doc must convert to TypedCapProfile");
            return Ok(());
        };
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert_eq!(profile.has_optional(), !opt_set.is_empty());
        prop_assert_eq!(profile.optional_clause("opt-094349z").is_some(), !opt_set.is_empty());
        prop_assert!(profile.optional_clause("missing-clause").is_none());

        // names() == required_names() U optional_names()
        let union: BTreeSet<CapName> = profile
            .required_names()
            .union(&profile.optional_names())
            .copied()
            .collect();
        prop_assert_eq!(profile.names(), union);
        for cap in profile.names() {
            prop_assert!(profile.contains(cap));
        }

        // Reflexivity and diff consistency
        prop_assert!(profile.is_subset_of(&profile));
        prop_assert!(profile.names_not_in(&profile).is_empty());
        prop_assert!(profile.required_names_not_in(&profile).is_empty());

        let other_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(
                other_set
                    .iter()
                    .map(|c| CapExpr::atom(c.clone()))
                    .collect(),
            ),
            optional: Vec::new(),
        };
        let Ok(other) = TypedCapProfile::from_doc(&other_doc) else {
            prop_assert!(false, "valid other doc must convert");
            return Ok(());
        };
        let diff = profile.names_not_in(&other);
        prop_assert_eq!(diff.is_empty(), profile.is_subset_of(&other));
        let req_diff = profile.required_names_not_in(&other);
        prop_assert!(req_diff.is_subset(&diff));
    }

    #[test]
    fn capability_disclosure_enforces_unknown_uncertified_and_certified_invariants(
        requested in arb_cap_subset(),
        used_subset_mask in prop::collection::vec(any::<bool>(), 0..=6),
        partial in any::<bool>(),
    ) {
        // Missing scan stays Unknown
        let Ok(unknown_disc) = CapabilityDisclosure::from_scan(requested.clone(), None) else {
            prop_assert!(false, "known requested caps with None scan must succeed");
            return Ok(());
        };
        prop_assert!(unknown_disc.is_unknown());
        prop_assert!(!unknown_disc.is_certified());
        prop_assert_eq!(unknown_disc.state_name(), "unknown");
        prop_assert_eq!(unknown_disc.certified_used(), None);
        prop_assert_eq!(unknown_disc.requested_not_observed(), None);
        prop_assert_eq!(unknown_disc.requested_caps(), &requested);

        // Build subset of requested
        let used: BTreeSet<String> = requested
            .iter()
            .enumerate()
            .filter(|(i, _)| used_subset_mask.get(*i).copied().unwrap_or(false))
            .map(|(_, c)| c.clone())
            .collect();

        // Uncertified scan never claims certified_used or requested_not_observed
        let Ok(uncert) = uncertified_used_caps(used.clone(), partial) else {
            prop_assert!(false, "uncertified UsedCaps must construct");
            return Ok(());
        };
        let Ok(uncert_disc) = CapabilityDisclosure::from_scan(requested.clone(), Some(&uncert)) else {
            prop_assert!(false, "uncertified scan disclosure must succeed");
            return Ok(());
        };
        prop_assert!(!uncert_disc.is_unknown());
        prop_assert!(!uncert_disc.is_certified());
        prop_assert_eq!(uncert_disc.state_name(), "not_certified");
        prop_assert_eq!(uncert_disc.certified_used(), None);
        prop_assert_eq!(uncert_disc.requested_not_observed(), None);

        // Certified scan with used <= requested succeeds and reports exact difference
        let Ok(cert) = certified_used_caps(&used) else {
            prop_assert!(false, "certified UsedCaps must parse");
            return Ok(());
        };
        let Ok(cert_disc) = CapabilityDisclosure::from_scan(requested.clone(), Some(&cert)) else {
            prop_assert!(false, "certified subset scan must succeed");
            return Ok(());
        };
        prop_assert!(cert_disc.is_certified());
        prop_assert!(!cert_disc.is_unknown());
        prop_assert_eq!(cert_disc.state_name(), "certified");
        prop_assert_eq!(cert_disc.certified_used(), Some(&used));
        let expected_unobserved: BTreeSet<String> =
            requested.difference(&used).cloned().collect();
        prop_assert_eq!(cert_disc.requested_not_observed(), Some(expected_unobserved));
    }

    #[test]
    fn release_disclosure_refuses_target_mismatch_before_disclosure_checks(
        rel_a in any::<[u8; 32]>(),
        prog_a in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        flip_release in any::<bool>(),
    ) {
        let target = ReleaseAuditTarget {
            release: rel_a,
            program: prog_a,
        };
        let mut other_target = target;
        if flip_release {
            other_target.release[0] ^= 0xff;
        } else {
            other_target.program[0] ^= 0xff;
        }

        let used_set: BTreeSet<String> = ["layout.self".to_owned()].into_iter().collect();
        let Ok(cert) = certified_used_caps(&used_set) else {
            prop_assert!(false, "certified scan must parse");
            return Ok(());
        };
        let bound = BoundCapabilityScan {
            target: other_target,
            analyzer,
            used: &cert,
        };

        // Even with an unknown requested capability, TargetMismatch fires first
        let bad_requested: BTreeSet<String> = ["unknown.cap.094349z".to_owned()].into_iter().collect();
        let err = ReleaseCapabilityDisclosure::from_bound_scan(target, bad_requested, Some(bound));
        prop_assert_eq!(err, Err(ReleaseDisclosureError::TargetMismatch));
        prop_assert_eq!(ReleaseDisclosureError::TargetMismatch.code(), "target_mismatch");

        // Matching target succeeds and binds analyzer digest
        let matching_bound = BoundCapabilityScan {
            target,
            analyzer,
            used: &cert,
        };
        let ok_res = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            used_set.clone(),
            Some(matching_bound),
        );
        let Ok(env) = ok_res else {
            prop_assert!(false, "matching bound scan must succeed");
            return Ok(());
        };
        prop_assert_eq!(env.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(env.release_blake3().len(), 64);
        prop_assert_eq!(env.program_blake3().len(), 64);
        prop_assert!(env.analyzer_blake3().is_some());
        prop_assert!(env.disclosure().is_certified());

        // Undeclared certified usage is refused with UndeclaredUsage
        let empty_req = BTreeSet::new();
        let undeclared = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            empty_req,
            Some(matching_bound),
        );
        prop_assert_eq!(
            undeclared,
            Err(ReleaseDisclosureError::Disclosure(
                DisclosureError::UndeclaredUsage(used_set)
            ))
        );
        prop_assert_eq!(
            DisclosureError::UndeclaredUsage(BTreeSet::new()).code(),
            "undeclared_usage"
        );
        prop_assert_eq!(
            DisclosureError::UnknownRequested(BTreeSet::new()).code(),
            "unknown_requested"
        );
    }
}
