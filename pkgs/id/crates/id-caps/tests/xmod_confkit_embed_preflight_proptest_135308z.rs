//! Cross-module property-based tests for `conformance_kit`, `embed_coupling`,
//! and `preflight` (run `20261224-135308z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::cap_profile::CapabilityProfile;
use id_caps::conformance_kit::ConformanceSuite;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedKind, evaluate_embed, unannotated_names,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::world_caps::ProviderRegistry;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `embed_coupling`: `CouplingDirection::carries_host_data` matches `HostToChild`
    /// and `Bidirectional`; `unannotated_names` detects unknown capability names;
    /// and `evaluate_embed` classifies viewport-only vs data-coupled embeds cleanly.
    #[test]
    fn prop_embed_coupling_direction_unannotated_and_evaluation(
        dir_idx in 0u8..3,
        add_unknown in any::<bool>(),
        chan_name in "[a-z][a-z0-9_]{1,12}",
    ) {
        let dir = match dir_idx {
            0 => CouplingDirection::HostToChild,
            1 => CouplingDirection::ChildToHost,
            _ => CouplingDirection::Bidirectional,
        };
        let expected_host_data = matches!(
            dir,
            CouplingDirection::HostToChild | CouplingDirection::Bidirectional
        );
        prop_assert_eq!(dir.carries_host_data(), expected_host_data);

        let registry = ProviderRegistry::production();
        let host = CapabilityProfile::default();
        let mut child_caps = BTreeSet::from(["records.read".to_owned()]);
        if add_unknown {
            child_caps.insert("unknown.custom.cap.135308z".to_owned());
        }
        let child = CapabilityProfile {
            granted: child_caps,
            ..CapabilityProfile::default()
        };
        let unann = unannotated_names(&child, &registry);
        prop_assert_eq!(unann.contains("unknown.custom.cap.135308z"), add_unknown);

        let channels = vec![EmbedChannel::new(&chan_name, dir)];
        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &registry);
        if add_unknown {
            prop_assert!(!eval.admitted());
        } else {
            prop_assert!(matches!(
                eval.kind,
                EmbedKind::ViewportOnly | EmbedKind::DataCoupled
            ));
        }
    }

    /// `preflight`: certified scanned sets that match declared and offered sets pass,
    /// while uncertified scans always fail closed with at least one blocking disagreement.
    #[test]
    fn prop_preflight_certified_pass_and_uncertified_fail_closed(
        include_read in any::<bool>(),
        include_time in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let mut caps = BTreeSet::new();
        if include_read {
            caps.insert("records.read".to_owned());
        }
        if include_time {
            caps.insert("time.now".to_owned());
        }
        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: caps,
            components: BTreeSet::new(),
        };
        let report = preflight(&declared, &scanned, &offered);
        prop_assert_eq!(report.passes(), certified);
        prop_assert_eq!(report.blocking().count() > 0, !certified);
    }
}

#[test]
fn conformance_suite_variants_are_distinct() {
    let suites = [
        ConformanceSuite::Caps,
        ConformanceSuite::Lifecycle,
        ConformanceSuite::Policy,
    ];
    for (i, a) in suites.iter().enumerate() {
        for (j, b) in suites.iter().enumerate() {
            assert_eq!(a == b, i == j);
        }
    }
}
