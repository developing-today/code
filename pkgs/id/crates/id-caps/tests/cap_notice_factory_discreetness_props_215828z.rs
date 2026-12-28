//! Property-based tests for `cap_notice` and `factory_discreetness` invariants.
//!
//! Run tag: `215828z` | Refs #4403, Refs #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_diff::CapDiff;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection,
};
use id_caps::used_caps::PurityPartition;
use id_caps::world_caps::{ImpurityKind, ProviderRegistry, PurityLevel};
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.-]{1,16}"
}

fn arb_disallowed_impurity() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn cap_notice_uncomputable_and_silent_diff_invariants(
        world_name in arb_name(),
        policy in prop_oneof![
            Just("grant_on_use"),
            Just("grant-on-use"),
            Just("deny_all"),
            Just("strict"),
        ],
    ) {
        let honesty = honesty_line_for_policy(policy);
        if let Some(line) = honesty {
            prop_assert_eq!(line, GRANT_ON_USE_HONESTY_LINE);
        }

        // Uncomputable notice always fails closed and prompts.
        let uncomp = uncomputable_notice(&world_name, policy);
        prop_assert_eq!(uncomp.world_name.as_str(), world_name.as_str());
        prop_assert!(uncomp.uncomputable);
        prop_assert!(uncomp.should_prompt());
        prop_assert!(!uncomp.client_side.is_empty());
        prop_assert!(uncomp.fetch_sources.is_empty());

        let new_set = BTreeSet::new();
        let empty_denied = BTreeSet::new();

        // DontConnect never connects and remembers nothing.
        let declined = apply_choice(NoticeChoice::DontConnect, &uncomp, &new_set, &empty_denied);
        prop_assert!(!declined.connects);
        prop_assert!(declined.remembered.is_none());
        prop_assert!(!declined.load_bearing_refusal);

        // Denying the load-bearing unknown class blocks connection.
        let unknown_class = uncomp.client_side[0].class.as_str();
        let denied_unknown = BTreeSet::from([unknown_class]);
        let refused = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &uncomp,
            &new_set,
            &denied_unknown,
        );
        prop_assert!(!refused.connects);
        prop_assert!(refused.load_bearing_refusal);

        // Empty diff produces a silent notice with no client or server lines.
        let registry = ProviderRegistry::builtin();
        let empty_diff = CapDiff {
            new_classes: Vec::new(),
        };
        let silent = notice_for_diff(
            &world_name,
            &registry,
            &new_set,
            &new_set,
            &empty_denied,
            &empty_diff,
            &[],
            policy,
        );
        prop_assert!(!silent.should_prompt());
        prop_assert!(!silent.uncomputable);
        prop_assert!(silent.client_side.is_empty());
        prop_assert!(silent.server_side.is_empty());
    }

    #[test]
    fn factory_discreetness_sense_key_projection_invariants(
        pure_caps in prop::collection::btree_set(arb_name(), 0..5),
        ambient_caps in prop::collection::btree_set(arb_name(), 0..5),
        bad_cap in arb_name(),
        bad_kind in arb_disallowed_impurity(),
    ) {
        // Pure + AmbientRead impurities project cleanly into read_only.
        let mut impurities = BTreeMap::new();
        for cap in &ambient_caps {
            impurities.insert(cap.clone(), ImpurityKind::AmbientRead);
        }
        let ok_partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: ambient_caps.clone(),
            impurities: impurities.clone(),
            certified: true,
            certified_pure: ambient_caps.is_empty(),
            derived_level: if ambient_caps.is_empty() {
                PurityLevel::L1Pure
            } else {
                PurityLevel::L4GraphContained
            },
        };
        let Ok(proj) = sense_key_projection(&ok_partition) else {
            return Err(TestCaseError::fail("pure + ambient read projection should succeed"));
        };
        for c in &pure_caps {
            prop_assert!(proj.read_only.contains(c));
        }
        for c in &ambient_caps {
            prop_assert!(proj.read_only.contains(c));
        }

        // Any non-AmbientRead impurity must refuse the whole projection.
        let mut bad_impurities = impurities;
        bad_impurities.insert(bad_cap.clone(), bad_kind);
        let mut bad_used_impure = ambient_caps;
        bad_used_impure.insert(bad_cap.clone());
        let bad_partition = PurityPartition {
            used_pure: pure_caps.clone(),
            used_impure: bad_used_impure,
            impurities: bad_impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L5FetchImpure,
        };
        let err = sense_key_projection(&bad_partition);
        prop_assert_eq!(
            err,
            Err(SenseKeyRefusal {
                capability: bad_cap.clone(),
                kind: bad_kind,
            })
        );
        if let Err(refusal) = err {
            prop_assert!(!refusal.to_string().is_empty());
        }

        // Unmapped used_impure entry fails closed as ImpurityKind::Unknown.
        let unmapped_partition = PurityPartition {
            used_pure: pure_caps,
            used_impure: BTreeSet::from([bad_cap.clone()]),
            impurities: BTreeMap::new(),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L5FetchImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&unmapped_partition),
            Err(SenseKeyRefusal {
                capability: bad_cap,
                kind: ImpurityKind::Unknown,
            })
        );

        // Display impl for DiscreetnessRefusal::UncertifiedScan is non-empty.
        prop_assert!(!DiscreetnessRefusal::UncertifiedScan.to_string().is_empty());
    }
}
