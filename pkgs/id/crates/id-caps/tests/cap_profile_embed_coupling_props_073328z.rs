//! Property-based tests for `cap_profile` and `embed_coupling` (`073328z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use proptest::prelude::*;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

const KNOWN_CAPS: [&str; 6] = [
    "time.now",
    "random.u64",
    "http.fetch",
    "kv.get",
    "layout.self",
    "embed.slot",
];

fn subset_strategy() -> impl Strategy<Value = Vec<&'static str>> {
    prop::collection::vec(0usize..KNOWN_CAPS.len(), 0..=6).prop_map(|idxs| {
        let mut out = Vec::new();
        for idx in idxs {
            let cap = KNOWN_CAPS[idx];
            if !out.contains(&cap) {
                out.push(cap);
            }
        }
        out
    })
}

fn build_doc(req: &[&str], opt: &[&str]) -> CapRequirementsDoc {
    let required = CapExpr::AllOf(req.iter().map(|c| CapExpr::atom(*c)).collect());
    let optional = opt
        .iter()
        .enumerate()
        .map(|(i, c)| OptionalClause {
            id: format!("opt_{i}"),
            expr: CapExpr::atom(*c),
            degrade_note: None,
        })
        .collect();
    CapRequirementsDoc {
        schema_version: 1,
        required,
        optional,
    }
}

fn cap_profile_from(
    names: &[&str],
    extra_unknown: &[String],
    certified: bool,
) -> CapabilityProfile {
    let mut set: BTreeSet<String> = names.iter().map(|s| (*s).to_owned()).collect();
    for u in extra_unknown {
        set.insert(u.clone());
    }
    let mut p = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set);
    p.certified = certified;
    p
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `TypedCapProfile::from_doc` -> `to_doc` round-trips cleanly and satisfies
    /// set-algebra invariants (`names == required U optional`, `is_subset_of`, `names_not_in`).
    #[test]
    fn cap_profile_round_trip_and_set_algebra(
        req_a in subset_strategy(),
        opt_a in subset_strategy(),
        req_b in subset_strategy(),
        opt_b in subset_strategy(),
    ) {
        let doc_a = build_doc(&req_a, &opt_a);
        let doc_b = build_doc(&req_b, &opt_b);
        let prof_a = match TypedCapProfile::from_doc(&doc_a) {
            Ok(p) => p,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e:?}"))),
        };
        let prof_b = match TypedCapProfile::from_doc(&doc_b) {
            Ok(p) => p,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e:?}"))),
        };

        prop_assert_eq!(prof_a.to_doc(), doc_a);
        prop_assert_eq!(prof_b.to_doc(), doc_b);

        let union_a: BTreeSet<CapName> = prof_a
            .required_names()
            .union(&prof_a.optional_names())
            .copied()
            .collect();
        prop_assert_eq!(prof_a.names(), union_a);
        prop_assert_eq!(prof_a.has_optional(), !opt_a.is_empty());

        // Subset iff names_not_in is empty.
        prop_assert_eq!(prof_a.is_subset_of(&prof_b), prof_a.names_not_in(&prof_b).is_empty());
        // Required diff is always a subset of total diff.
        prop_assert!(prof_a.required_names_not_in(&prof_b).is_subset(&prof_a.names_not_in(&prof_b)));
        // Reflexivity.
        prop_assert!(prof_a.is_subset_of(&prof_a));
        prop_assert!(prof_a.names_not_in(&prof_a).is_empty());
    }

    /// `CapName::parse` always rejects unknown synthetic names and `RegistryProbe`.
    #[test]
    fn cap_profile_rejects_unknown_and_test_probe(suffix in "[a-z0-9_]{1,16}") {
        let bogus = format!("nonexistent.cap.{suffix}");
        prop_assert_eq!(
            CapName::parse(&bogus),
            Err(CapProfileError::UnknownCapability { name: bogus })
        );
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
    }

    /// `evaluate_embed` enforces fail-closed admission for unannotated providers and uncertified
    /// scans, and waivers admit without lowering purity below `UnscopedImpure`.
    #[test]
    fn embed_coupling_fail_closed_and_waiver_semantics(
        unannotated_suffix in "[a-z][a-z0-9_]{1,12}",
        waive in any::<bool>(),
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
    ) {
        let unknown_name = format!("custom.unannotated.{unannotated_suffix}");
        let host = cap_profile_from(&["layout.self"], &[], host_certified);
        let child = cap_profile_from(&["http.fetch"], &[unknown_name.clone()], child_certified);

        let detected = unannotated_names(&child, &PROVIDER_REGISTRY);
        prop_assert!(detected.contains(&unknown_name));

        let mut waived = BTreeSet::new();
        if waive {
            waived.insert(unknown_name.clone());
        }
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);

        prop_assert!(eval.unannotated.contains(&unknown_name));
        // Waiver never lowers the fail-closed purity level.
        prop_assert_eq!(eval.child_level, PurityLevel::UnscopedImpure);
        prop_assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);

        let expected_admitted = host_certified && child_certified && waive;
        prop_assert_eq!(eval.admitted(), expected_admitted);

        if !host_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }), "expected EmbedRefusal::UncertifiedScan for host");
        }
        if !child_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            }), "expected EmbedRefusal::UncertifiedScan for child");
        }
        if !waive {
            let mut expected_set = BTreeSet::new();
            expected_set.insert(unknown_name);
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UnannotatedProviders {
                names: expected_set,
            }), "expected EmbedRefusal::UnannotatedProviders");
        }
    }

    /// Declared channels trigger `DataCoupled` with `Union` disclosure; exfiltration warnings
    /// fire iff direction carries host data and child has >= `L5FetchImpure` egress.
    #[test]
    fn embed_coupling_direction_and_exfiltration_warnings(
        chan_name in "[a-z][a-z0-9._]{0,16}",
        dir_idx in 0u8..3u8,
        child_has_fetch in any::<bool>(),
    ) {
        let direction = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Both,
        };
        let host = cap_profile_from(&["layout.self", "kv.get"], &[], true);
        let child = if child_has_fetch {
            cap_profile_from(&["http.fetch"], &[], true)
        } else {
            cap_profile_from(&["layout.self"], &[], true)
        };
        let channels = [EmbedChannel::new(&chan_name, direction)];
        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected EmbedDisclosure::Union");
        prop_assert_eq!(eval.host_reducer_level, eval.envelope_level);

        let expect_warn = direction.carries_host_data() && child_has_fetch;
        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warn);
        if expect_warn {
            prop_assert_eq!(eval.exfiltration_warnings[0].channel.as_str(), chan_name.as_str());
        }
    }
}
