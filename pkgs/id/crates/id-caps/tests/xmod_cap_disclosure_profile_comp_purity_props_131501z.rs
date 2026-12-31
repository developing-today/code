//! Cross-module property-based tests for `cap_disclosure`, `cap_profile`,
//! and `composition_purity` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{CapabilityDisclosure, DisclosureError};
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, TypedCapProfile};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, evaluate, profile_purity_level,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CAPS: &[&str] = &["world.info", "records.read", "chat.say", "time.tick"];

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    KNOWN_CAPS
        .iter()
        .enumerate()
        .filter(|(i, _)| (mask & (1_u8 << i)) != 0)
        .map(|(_, c)| (*c).to_owned())
        .collect()
}

fn make_scan(names: BTreeSet<String>, certified: bool, partial: bool) -> UsedCaps {
    if !certified {
        return UsedCaps::new(
            names,
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            partial,
            BTreeSet::new(),
        )
        .expect("valid uncertified UsedCaps");
    }
    // Certified records are sealed (#25003): `UsedCaps::new` refuses
    // `certified = true` and `new_analyzer` is crate-private, so restore a
    // certified record through the public `parse_record` boundary
    // (certified implies non-partial, per the production invariant).
    let used_json: Vec<String> = names.iter().map(|s| format!("\"{s}\"")).collect();
    let text = format!(
        "{{\"v\":1,\"subject\":\"worlds/fixture\",\"used\":[{}],\"certified\":true,\"entry_points\":[\"Main.main\"],\"scope\":\"whole-world\"}}",
        used_json.join(",")
    );
    let (_subject, record) = UsedCaps::parse_record(&text).expect("valid certified UsedCaps");
    record
}

proptest! {
    #[test]
    fn prop_cap_disclosure_certified_subset_vs_undeclared_and_unknown(
        req_mask in 1_u8..=15_u8,
        used_submask in 0_u8..=15_u8,
        bad_cap in "unknown\\.cap\\.[a-z]{3,8}",
    ) {
        let requested = subset_from_mask(req_mask);
        let used = subset_from_mask(req_mask & used_submask);

        // Missing scan -> requested_not_observed is None (unknown, never certified-empty).
        let missing = CapabilityDisclosure::from_scan(requested.clone(), None)
            .expect("valid requested set");
        prop_assert_eq!(missing.requested_not_observed(), None);

        // Partial scan -> requested_not_observed is None.
        let partial_scan = make_scan(used.clone(), false, true);
        let partial = CapabilityDisclosure::from_scan(requested.clone(), Some(&partial_scan))
            .expect("partial scan accepted");
        prop_assert_eq!(partial.requested_not_observed(), None);

        // Certified subset -> requested_not_observed == Some(requested \ used).
        let cert_scan = make_scan(used.clone(), true, false);
        let cert = CapabilityDisclosure::from_scan(requested.clone(), Some(&cert_scan))
            .expect("certified subset accepted");
        let expected_unobserved: BTreeSet<String> =
            requested.difference(&used).cloned().collect();
        prop_assert_eq!(cert.requested_not_observed(), Some(expected_unobserved));

        // Unknown requested capability fails closed with UnknownRequested.
        let mut with_bad = requested.clone();
        with_bad.insert(bad_cap.clone());
        let err = CapabilityDisclosure::from_scan(with_bad, None);
        prop_assert!(matches!(err, Err(DisclosureError::UnknownRequested(s)) if s.contains(&bad_cap)));

        // Certified scan observing a capability outside `requested` fails with UndeclaredUsage.
        let extra_mask = (!req_mask) & 0b1111;
        if extra_mask != 0 {
            let extra_scan = make_scan(subset_from_mask(req_mask | extra_mask), true, false);
            let err = CapabilityDisclosure::from_scan(requested, Some(&extra_scan));
            prop_assert!(matches!(err, Err(DisclosureError::UndeclaredUsage(_))));
        }
    }

    #[test]
    fn prop_cap_profile_doc_roundtrip_and_unknown_cap_rejected(
        req_mask in 1_u8..=7_u8,
        include_opt in any::<bool>(),
        unknown_name in "unknown\\.prov\\.[a-z]{3,8}",
    ) {
        let req_caps = subset_from_mask(req_mask);
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(req_caps.iter().map(|c| CapExpr::atom(c.as_str())).collect()),
            optional: if include_opt {
                vec![OptionalClause {
                    id: "opt-tick".to_owned(),
                    expr: CapExpr::atom("time.tick"),
                    degrade_note: None,
                }]
            } else {
                Vec::new()
            },
        };

        let typed = TypedCapProfile::from_doc(&doc).expect("known caps build TypedCapProfile");
        prop_assert_eq!(typed.has_optional(), include_opt);
        prop_assert_eq!(typed.required_names().len(), req_caps.len());
        for c in &req_caps {
            let cn = CapName::parse(c).expect("known cap parses");
            prop_assert!(typed.contains(cn));
        }

        // Round-trip back to CapRequirementsDoc and re-parse yields identical TypedCapProfile.
        let roundtripped = TypedCapProfile::from_doc(&typed.to_doc()).expect("re-parse succeeds");
        prop_assert_eq!(roundtripped, typed);

        // Unregistered capability name must fail CapName::parse.
        prop_assert!(CapName::parse(&unknown_name).is_err());
    }

    #[test]
    fn prop_composition_purity_embed_isolates_and_integrate_unions(
        mask_a in 0_u8..=15_u8,
        mask_b in 0_u8..=15_u8,
    ) {
        let prof_a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &subset_from_mask(mask_a));
        let prof_b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &subset_from_mask(mask_b));

        prop_assert_eq!(prof_a.pure_count() + prof_a.impure_count(), prof_a.total_count());
        prop_assert_eq!(prof_a.is_pure(), prof_a.impure_count() == 0);
        prop_assert_eq!(prof_a.upsert(&prof_b), prof_b.upsert(&prof_a));
        prop_assert_eq!(prof_a.upsert(&prof_a), prof_a.clone());

        // Embed isolates parent and child with no direct IPC and no unified profile.
        let embed = evaluate(CompositionMode::Embed, &prof_a, &prof_b, &PROVIDER_REGISTRY);
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert!(embed.unified.is_none());
        prop_assert_eq!(embed.parent_effective, prof_a.clone());
        prop_assert_eq!(embed.child_effective, prof_b.clone());

        // Integrate enables direct IPC and unifies to parent.upsert(child).
        let integ = evaluate(CompositionMode::Integrate, &prof_a, &prof_b, &PROVIDER_REGISTRY);
        prop_assert!(integ.allow_direct_ipc);
        let merged = prof_a.upsert(&prof_b);
        prop_assert_eq!(integ.unified, Some(merged.clone()));
        prop_assert_eq!(integ.parent_effective, merged.clone());
        prop_assert_eq!(integ.child_effective, merged);
    }

    #[test]
    fn prop_composition_purity_level_monotone_and_from_used_caps_agrees(
        mask_a in 0_u8..=15_u8,
        mask_b in 0_u8..=15_u8,
    ) {
        let names_a = subset_from_mask(mask_a);
        let prof_a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names_a);
        let prof_b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &subset_from_mask(mask_b));
        let merged = prof_a.upsert(&prof_b);

        // Adding capabilities never reduces the derived purity level.
        let lvl_a = profile_purity_level(&prof_a, &PROVIDER_REGISTRY);
        let lvl_b = profile_purity_level(&prof_b, &PROVIDER_REGISTRY);
        let lvl_m = profile_purity_level(&merged, &PROVIDER_REGISTRY);
        prop_assert!(lvl_m >= lvl_a);
        prop_assert!(lvl_m >= lvl_b);

        // Certified UsedCaps yields the same CapabilityProfile as from_names.
        let scan = make_scan(names_a, true, false);
        let from_scan = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &scan);
        prop_assert_eq!(from_scan, prof_a);
    }

    #[test]
    fn prop_xmod_typed_profile_disclosure_and_composition_purity_alignment(
        req_mask in 1_u8..=15_u8,
        used_submask in 0_u8..=15_u8,
    ) {
        let req_caps = subset_from_mask(req_mask);
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(req_caps.iter().map(|c| CapExpr::atom(c.as_str())).collect()),
            optional: Vec::new(),
        };
        let typed = TypedCapProfile::from_doc(&doc).expect("valid typed profile");
        let req_from_typed: BTreeSet<String> =
            typed.names().into_iter().map(|c| c.to_string()).collect();
        prop_assert_eq!(&req_from_typed, &req_caps);

        let used_caps = subset_from_mask(req_mask & used_submask);
        let scan = make_scan(used_caps, true, false);
        let disclosure = CapabilityDisclosure::from_scan(req_from_typed.clone(), Some(&scan))
            .expect("certified subset passes disclosure");
        prop_assert!(disclosure.requested_not_observed().is_some());

        let parent_prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &req_from_typed);
        let child_prof = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &scan);
        let outcome = evaluate(
            CompositionMode::Integrate,
            &parent_prof,
            &child_prof,
            &PROVIDER_REGISTRY,
        );
        // Integrating a certified subset never widens the parent's effective capability profile.
        prop_assert_eq!(outcome.parent_effective, parent_prof);
    }
}
