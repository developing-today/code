//! Cross-module property-based invariants for `cap_diff`, `preflight`,
//! and `cap_disclosure` (Run 126 — `131113z`; Refs #20785, Refs #4403).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, is_known};
use proptest::prelude::*;

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    "net.host.api.example.com",
    "net.host.cdn.example.com",
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_SCREEN,
    CLASS_UNKNOWN,
];

fn arb_class() -> impl Strategy<Value = &'static str> {
    (0..SAMPLE_CLASSES.len()).prop_map(|i| SAMPLE_CLASSES[i])
}

fn arb_class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
    prop::collection::btree_set(arb_class(), 0..=8)
}

fn known_cap_pool() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .take(12)
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn arb_known_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = known_cap_pool();
    let len = pool.len();
    prop::collection::btree_set(0..len, 0..=6).prop_map(move |indices| {
        indices
            .into_iter()
            .filter_map(|i| pool.get(i).cloned())
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // 1. cap_diff: subsumption partial order, unknown isolation, and net.host.* validation.
    #[test]
    fn cap_diff_subsumption_partial_order_and_net_host_rules(
        c in arb_class(),
        host in "[a-z0-9.-]{1,20}",
    ) {
        // Reflexivity & bottom element (cap.none).
        prop_assert!(subsumes(c, c));
        prop_assert!(subsumes(c, CLASS_NONE));

        // Declared subsumption ladders and strict antisymmetry.
        prop_assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
        prop_assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));

        prop_assert!(subsumes(CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_MICROPHONE));
        prop_assert!(!subsumes(CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE));

        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));

        // `unknown` is isolated: only `unknown` subsumes `unknown`.
        if c != CLASS_UNKNOWN {
            prop_assert!(!subsumes(c, CLASS_UNKNOWN));
        }
        if c != CLASS_UNKNOWN && c != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, c));
        }

        // Valid `net.host.<host>` is subsumed by `net.out`; wildcard/whitespace/empty are not.
        let valid_net = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &valid_net));
        prop_assert!(!subsumes(&valid_net, CLASS_NET_OUT));

        let wildcard_net = format!("net.host.{host}*");
        let space_net = format!("net.host.{host} bad");
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        prop_assert!(!subsumes(CLASS_NET_OUT, &wildcard_net));
        prop_assert!(!subsumes(CLASS_NET_OUT, &space_net));
    }

    // 2. cap_diff: maximal_classes is idempotent, antichain-forming, and coverage-preserving.
    #[test]
    fn cap_diff_maximal_classes_idempotence_and_coverage_equivalence(
        classes in arb_class_set(),
        probe in arb_class(),
    ) {
        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);

        prop_assert_eq!(&max1, &max2);
        prop_assert!(max1.is_subset(&classes));

        // Antichain: no two distinct classes in maximal_classes subsume each other.
        for a in &max1 {
            for b in &max1 {
                if a != b {
                    prop_assert!(!subsumes(a, b));
                }
            }
        }

        // Coverage equivalence: maximalising never changes which classes are covered.
        prop_assert_eq!(covered_by(&classes, probe), covered_by(&max1, probe));
    }

    // 3. cap_diff: compare monotonicity, sorted output, and fail-closed uncomputable_diff.
    #[test]
    fn cap_diff_compare_monotonicity_and_uncomputable_fail_closed(
        baseline in arb_class_set(),
        extra_baseline in arb_class_set(),
        new_set in arb_class_set(),
    ) {
        let diff = compare(&baseline, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.triggers(), diff.len() > 0);

        // Output is strictly sorted and contains exactly uncovered elements of `new_set`.
        for window in diff.new_classes.windows(2) {
            prop_assert!(window[0] < window[1]);
        }
        for c in &new_set {
            prop_assert_eq!(diff.contains(c), !covered_by(&baseline, c));
        }

        // Growing the baseline can never introduce new uncovered classes.
        let bigger_baseline: BTreeSet<&str> = baseline.union(&extra_baseline).copied().collect();
        let diff_bigger = compare(&bigger_baseline, &new_set);
        for c in &diff_bigger.new_classes {
            prop_assert!(diff.contains(c));
        }

        // Fail-closed uncomputable diff always triggers with CLASS_UNKNOWN.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(!uncomp.is_silent());
        prop_assert_eq!(uncomp.len(), 1);
        prop_assert!(uncomp.has_unknown());
    }

    // 4. cap_diff: message_set excludes optionals, drops cap.none, and fails closed on unknowns.
    #[test]
    fn cap_diff_message_set_optional_exclusion_and_wildcard_expansion(
        declared in arb_known_cap_subset(),
        optional in arb_known_cap_subset(),
        unknown_suffix in "[a-z]{3,10}",
    ) {
        let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        prop_assert!(!msgs.contains(CLASS_NONE));
        prop_assert_eq!(&msgs, &maximal_classes(&msgs));

        // Putting all declared caps into `optional` yields an empty message set.
        let all_opt = message_set(&PROVIDER_REGISTRY, &declared, &declared);
        prop_assert!(all_opt.is_empty());

        // An unregistered capability name always resolves fail-closed to CLASS_UNKNOWN.
        let unknown_name = format!("zz.unregistered.{unknown_suffix}");
        prop_assert!(!is_known(&unknown_name));
        let mut with_unknown = declared;
        with_unknown.insert(unknown_name);
        let msgs_unknown = message_set(&PROVIDER_REGISTRY, &with_unknown, &BTreeSet::new());
        prop_assert!(msgs_unknown.contains(CLASS_UNKNOWN));
    }

    // 5. preflight: three-way pass/fail predicate, blocking classification, and deterministic order.
    #[test]
    fn preflight_three_way_blocking_and_sorting_invariants(
        declared_caps in arb_known_cap_subset(),
        scanned_caps in arb_known_cap_subset(),
        offered_caps in arb_known_cap_subset(),
        declared_comps in prop::collection::btree_set("[a-z]{2,6}", 0..=4),
        offered_comps in prop::collection::btree_set("[a-z]{2,6}", 0..=4),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps.clone(),
            components: declared_comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_caps.clone(),
            components: offered_comps.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);

        // Disagreements are strictly sorted and deduplicated.
        for window in report.disagreements.windows(2) {
            prop_assert!(window[0] < window[1]);
        }

        // Exact pass predicate: certified, scanned <= declared, (declared U scanned) <= offered, comps <= offered.
        let expected_pass = certified
            && scanned_caps.is_subset(&declared_caps)
            && declared_caps.is_subset(&offered_caps)
            && scanned_caps.is_subset(&offered_caps)
            && declared_comps.is_subset(&offered_comps);
        prop_assert_eq!(report.passes(), expected_pass);
        prop_assert_eq!(report.blocking().count() == 0, report.passes());

        // DeclaredNotScanned is the sole non-blocking disagreement kind.
        for d in &report.disagreements {
            prop_assert_eq!(
                d.kind.is_blocking(),
                !matches!(d.kind, DisagreementKind::DeclaredNotScanned)
            );
        }
    }

    // 6. preflight: CompoundDisclosure exact trigger condition and host message rendering.
    #[test]
    fn preflight_compound_disclosure_exact_trigger_and_message(
        decl_fs in any::<bool>(),
        decl_http in any::<bool>(),
        scan_fs in any::<bool>(),
        scan_http in any::<bool>(),
        offer_fs in any::<bool>(),
        offer_http in any::<bool>(),
        hosts in prop::collection::vec("[a-z]{2,8}\\.example\\.com", 0..=3),
    ) {
        let mut declared = DeclaredSide::default();
        let mut scanned = ScannedSide {
            capabilities: BTreeSet::new(),
            certified: true,
        };
        let mut offered = OfferedSide::default();

        if decl_fs {
            declared.capabilities.insert("fs.scoped".to_owned());
        }
        if decl_http {
            declared.capabilities.insert("http.fetch".to_owned());
        }
        if scan_fs {
            scanned.capabilities.insert("fs.scoped".to_owned());
        }
        if scan_http {
            scanned.capabilities.insert("http.fetch".to_owned());
        }
        if offer_fs {
            offered.capabilities.insert("fs.scoped".to_owned());
        }
        if offer_http {
            offered.capabilities.insert("http.fetch".to_owned());
        }

        let report = preflight(&declared, &scanned, &offered);
        let expected_disclosed = (decl_fs || scan_fs) && offer_fs && (decl_http || scan_http) && offer_http;

        if expected_disclosed {
            prop_assert_eq!(report.disclosures.clone(), vec![CompoundDisclosure::ScopedFsPlusHttp]);
            prop_assert_eq!(
                report.disclosures[0].code(),
                "compound.exfiltration.scoped_fs_plus_http"
            );
            prop_assert!(!report.disclosures[0].message().is_empty());
        } else {
            prop_assert!(report.disclosures.is_empty());
        }

        let elevated = CompoundDisclosure::UserScopedFsPlusHttp {
            http_hosts: hosts.clone(),
        };
        prop_assert_eq!(elevated.code(), "compound.exfiltration.user_fs_plus_http");
        let msg = elevated.message();
        if hosts.is_empty() {
            prop_assert!(msg.contains("effective HTTP grant"));
        } else {
            for h in &hosts {
                prop_assert!(msg.contains(h.as_str()));
            }
        }
    }

    // 7. cap_disclosure: unknown rejection, unknown-vs-not_certified states, and serialization.
    #[test]
    fn cap_disclosure_from_scan_states_and_unknown_rejection(
        requested in arb_known_cap_subset(),
        scanned_caps in arb_known_cap_subset(),
        partial in any::<bool>(),
        bad_suffix in "[a-z]{3,10}",
    ) {
        // Unknown requested capability name is rejected with UnknownRequested.
        let bad_cap = format!("zz.bogus.{bad_suffix}");
        let mut with_bad = requested.clone();
        with_bad.insert(bad_cap.clone());
        match CapabilityDisclosure::from_scan(with_bad, None) {
            Err(DisclosureError::UnknownRequested(set)) => {
                prop_assert!(set.contains(&bad_cap));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownRequested, got {other:?}"
                )));
            }
        }

        // Missing scan -> state "unknown", never certified-empty.
        let missing = match CapabilityDisclosure::from_scan(requested.clone(), None) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("from_scan(None) failed: {err:?}"))),
        };
        prop_assert_eq!(missing.requested_caps(), &requested);
        prop_assert!(missing.is_unknown());
        prop_assert!(!missing.is_certified());
        prop_assert_eq!(missing.state_name(), "unknown");
        prop_assert!(missing.certified_used().is_none());
        prop_assert!(missing.requested_not_observed().is_none());

        // Uncertified scan -> state "not_certified", reason reflects `partial`.
        let used = match UsedCaps::new(
            scanned_caps,
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            partial,
            BTreeSet::new(),
        ) {
            Ok(u) => u,
            Err(err) => return Err(TestCaseError::fail(format!("UsedCaps::new failed: {err:?}"))),
        };
        let uncert = match CapabilityDisclosure::from_scan(requested, Some(&used)) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("from_scan(Some) failed: {err:?}"))),
        };
        prop_assert!(!uncert.is_certified());
        prop_assert!(!uncert.is_unknown());
        prop_assert_eq!(uncert.state_name(), "not_certified");
        prop_assert!(uncert.certified_used().is_none());
        prop_assert!(uncert.requested_not_observed().is_none());

        let json = match serde_json::to_value(&uncert) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("serde_json failed: {err}"))),
        };
        let expected_reason = if partial {
            "partial_scope"
        } else {
            "uncertified_analysis"
        };
        prop_assert_eq!(json["discovered_used"]["state"].as_str(), Some("not_certified"));
        prop_assert_eq!(json["discovered_used"]["reason"].as_str(), Some(expected_reason));
        prop_assert_eq!(json["discovered_used"]["partial"]["non_authoritative"].as_bool(), Some(true));
    }

    // 8. cap_disclosure: ReleaseCapabilityDisclosure target binding precedence & BLAKE3 hex format.
    #[test]
    fn cap_disclosure_release_bound_scan_target_mismatch_and_hex_digests(
        rel_b in any::<u8>(),
        prog_b in any::<u8>(),
        ana_b in any::<u8>(),
        requested in arb_known_cap_subset(),
        bad_suffix in "[a-z]{3,8}",
    ) {
        let target = ReleaseAuditTarget {
            release: [rel_b; 32],
            program: [prog_b; 32],
        };
        let wrong_target = ReleaseAuditTarget {
            release: [rel_b.wrapping_add(1); 32],
            program: [prog_b; 32],
        };
        let used = match UsedCaps::new(
            BTreeSet::new(),
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            false,
            BTreeSet::new(),
        ) {
            Ok(u) => u,
            Err(err) => return Err(TestCaseError::fail(format!("UsedCaps::new failed: {err:?}"))),
        };

        // TargetMismatch takes precedence even if `requested` contains an unknown capability.
        let mut with_bad = requested.clone();
        with_bad.insert(format!("zz.bad.{bad_suffix}"));
        let mismatched = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            with_bad,
            Some(BoundCapabilityScan {
                target: wrong_target,
                analyzer: [ana_b; 32],
                used: &used,
            }),
        );
        prop_assert_eq!(mismatched, Err(ReleaseDisclosureError::TargetMismatch));
        prop_assert_eq!(ReleaseDisclosureError::TargetMismatch.code(), "target_mismatch");

        // None scan omits analyzer_blake3; Some(matching) includes 64-char hex analyzer_blake3.
        let no_scan = match ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), None) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("no_scan failed: {err:?}"))),
        };
        prop_assert_eq!(no_scan.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(no_scan.release_blake3().len(), 64);
        prop_assert_eq!(no_scan.program_blake3().len(), 64);
        prop_assert!(no_scan.analyzer_blake3().is_none());

        let with_scan = match ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            requested,
            Some(BoundCapabilityScan {
                target,
                analyzer: [ana_b; 32],
                used: &used,
            }),
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("with_scan failed: {err:?}"))),
        };
        prop_assert_eq!(with_scan.release_blake3(), no_scan.release_blake3());
        prop_assert_eq!(with_scan.program_blake3(), no_scan.program_blake3());
        prop_assert_eq!(with_scan.analyzer_blake3().map(str::len), Some(64));
    }

    // 9. Cross-module bridge: cap_diff + preflight + cap_disclosure aligned fail-closed posture.
    #[test]
    fn xmod_cap_diff_preflight_and_disclosure_admission_bridge(
        baseline_caps in arb_known_cap_subset(),
        added_optional in arb_known_cap_subset(),
        offered_caps in arb_known_cap_subset(),
        partial in any::<bool>(),
    ) {
        // Adding capabilities purely as `optional` keeps cap_diff silent relative to baseline.
        let mut declared_with_opt = baseline_caps.clone();
        declared_with_opt.extend(added_optional.iter().cloned());
        let base_msgs = message_set(&PROVIDER_REGISTRY, &baseline_caps, &BTreeSet::new());
        let new_msgs = message_set(&PROVIDER_REGISTRY, &declared_with_opt, &added_optional);
        let diff = compare(&base_msgs, &new_msgs);
        prop_assert!(diff.is_silent());

        // An uncertified UsedCaps scan fails closed in BOTH preflight and cap_disclosure.
        let uncertified_used = match UsedCaps::new(
            baseline_caps.clone(),
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            partial,
            BTreeSet::new(),
        ) {
            Ok(u) => u,
            Err(err) => return Err(TestCaseError::fail(format!("UsedCaps::new failed: {err:?}"))),
        };

        let scanned_side = ScannedSide::from_used_caps(&uncertified_used);
        let declared_side = DeclaredSide {
            capabilities: baseline_caps.clone(),
            components: BTreeSet::new(),
        };
        let offered_side = OfferedSide {
            capabilities: offered_caps,
            components: BTreeSet::new(),
        };
        let pf_report = preflight(&declared_side, &scanned_side, &offered_side);
        prop_assert!(!pf_report.passes());
        prop_assert!(
            pf_report
                .disagreements
                .iter()
                .any(|d| matches!(d.kind, DisagreementKind::ScanUncertified))
        );

        let disclosure = match CapabilityDisclosure::from_scan(baseline_caps, Some(&uncertified_used)) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("disclosure failed: {err:?}"))),
        };
        prop_assert!(!disclosure.is_certified());
        prop_assert!(disclosure.certified_used().is_none());
    }
}
