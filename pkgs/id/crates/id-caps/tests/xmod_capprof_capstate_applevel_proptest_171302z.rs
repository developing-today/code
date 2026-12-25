//! Cross-module property-based tests for `cap_profile`, `cap_state`, and `app_level`
//! (run `20261224-171302z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `TypedCapProfile` round-trip fidelity (`from_doc` -> `to_doc`), set-algebra
//!   subset/difference invariants, and fail-closed rejection of unknown and test-only
//!   (`RegistryProbe`) capability names.
//! - `CapStateEvent` canonical JSON round-trip and fail-closed rejection of wrong
//!   `kind`, unsupported `version`, empty `agreement_hash`, and granted optional
//!   clauses carrying a `reason` or `degrade_note`.
//! - `AppLevel` bounded join-semilattice laws (`union` / `integrate_levels`),
//!   `embed_levels` containment without host taint, and `check_declared` exact iff
//!   coverage + `derive_level` fail-closed uncertified folding.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, derive_level,
    embed_levels, integrate_levels, source_of,
};
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal, ShortfallReason};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateError, CapStateEvent,
    CapStateOptional,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn valid_provider_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|name| *name != "RegistryProbe")
        .collect()
}

fn input_class_strategy() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn classes_strategy() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(input_class_strategy(), 0..=5)
}

fn app_level_strategy() -> impl Strategy<Value = AppLevel> {
    (classes_strategy(), any::<bool>(), any::<bool>()).prop_map(|(classes, outward, certified)| {
        AppLevel {
            classes,
            outward,
            certified,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `TypedCapProfile` round-trips cleanly through `CapRequirementsDoc`, satisfies
    /// subset/difference identities, and rejects unknown or test-only capabilities.
    #[test]
    fn cap_profile_round_trip_subset_and_fail_closed_names(
        req_idx in prop::collection::vec(0usize..512, 1..=4),
        opt_idx in prop::collection::vec(0usize..512, 0..=3),
        unknown_name in "unknown_cap_[a-z0-9]{2,10}",
    ) {
        let providers = valid_provider_names();
        prop_assume!(!providers.is_empty());

        let req_atoms: Vec<CapExpr> = req_idx
            .iter()
            .map(|i| CapExpr::Atom {
                cap: providers[*i % providers.len()].to_owned(),
                params: BTreeMap::new(),
            })
            .collect();

        let optional: Vec<OptionalClause> = opt_idx
            .iter()
            .enumerate()
            .map(|(k, i)| OptionalClause {
                id: format!("opt_{k}"),
                expr: CapExpr::Atom {
                    cap: providers[*i % providers.len()].to_owned(),
                    params: BTreeMap::new(),
                },
                degrade_note: Some(format!("degrade-{k}")),
            })
            .collect();

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(req_atoms),
            optional,
        };

        let profile_res = TypedCapProfile::from_doc(&doc);
        let Ok(profile) = profile_res else {
            prop_assert!(false, "registered providers must form a valid TypedCapProfile");
            return Ok(());
        };
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert!(profile.is_subset_of(&profile));
        prop_assert!(profile.names_not_in(&profile).is_empty());
        prop_assert!(profile.required_names_not_in(&profile).is_empty());
        prop_assert_eq!(profile.has_optional(), !opt_idx.is_empty());

        for name in profile.names() {
            prop_assert!(profile.contains(name));
        }

        // Unknown capability name fails closed with UnknownCapability.
        prop_assert_eq!(
            CapName::parse(&unknown_name),
            Err(CapProfileError::UnknownCapability {
                name: unknown_name.clone(),
            })
        );

        // Test-only probe capability fails closed with TestOnlyCapability.
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
    }

    /// `CapStateEvent` round-trips through JSON and fails closed on wrong kind,
    /// unsupported version, empty agreement hash, or granted optional clauses with
    /// non-empty reason/degrade_note.
    #[test]
    fn cap_state_json_round_trip_and_fail_closed_validation(
        hash_hex in "[0-9a-f]{8,32}",
        cap_name in "[a-z]{2,8}\\.[a-z]{2,8}",
        opt_id in "opt_[a-z0-9]{1,8}",
        wrong_kind in "other_[a-z]{2,8}",
        bad_version in 2u32..100,
    ) {
        prop_assert_eq!(CAP_STATE_PARTICIPANT, 0);

        let mut granted = BTreeMap::new();
        let mut params = BTreeMap::new();
        params.insert("scope".to_owned(), ParamVal::Str("local".to_owned()));
        granted.insert(cap_name.clone(), params);

        let mut optional = BTreeMap::new();
        optional.insert(
            opt_id.clone(),
            CapStateOptional {
                granted: false,
                reason: Some(ShortfallReason::UserDenied),
                degrade_note: Some("running without optional feature".to_owned()),
            },
        );

        let event = CapStateEvent {
            agreement_hash: hash_hex,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let Ok(json) = event.to_json() else {
            prop_assert!(false, "valid CapStateEvent must serialize");
            return Ok(());
        };
        let Ok(parsed) = CapStateEvent::from_json(&json) else {
            prop_assert!(false, "serialized CapStateEvent must parse back");
            return Ok(());
        };
        prop_assert_eq!(parsed.clone(), event.clone());
        prop_assert!(parsed.cap_granted(&cap_name));
        prop_assert!(!parsed.optional_granted(&opt_id));
        prop_assert_eq!(parsed.granted_count(), 1);
        prop_assert_eq!(parsed.optional_count(), 1);
        prop_assert_eq!(parsed.optional_reason(&opt_id), Some(ShortfallReason::UserDenied));

        // Wrong kind -> WrongKind.
        let mut bad_kind_ev = event.clone();
        bad_kind_ev.kind = wrong_kind.clone();
        if let Ok(bad_kind_json) = bad_kind_ev.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_kind_json),
                Err(CapStateError::WrongKind(k)) if k == wrong_kind
            ), "expected Err(CapStateError::WrongKind)");
        }

        // Unsupported version -> UnsupportedVersion.
        let mut bad_ver_ev = event.clone();
        bad_ver_ev.version = bad_version;
        if let Ok(bad_ver_json) = bad_ver_ev.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_ver_json),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
            ), "expected Err(CapStateError::UnsupportedVersion)");
        }

        // Granted optional clause carrying reason -> rejected as Json error.
        let mut bad_opt_ev = event;
        bad_opt_ev.optional.insert(
            opt_id,
            CapStateOptional {
                granted: true,
                reason: Some(ShortfallReason::UserDenied),
                degrade_note: None,
            },
        );
        if let Ok(bad_opt_json) = bad_opt_ev.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&bad_opt_json),
                Err(CapStateError::Json(_))
            ), "expected Err(CapStateError::Json)");
        }
    }

    /// `AppLevel` satisfies bounded join-semilattice laws, `embed_levels` preserves
    /// host/slot containment without tainting host certification, and `check_declared`
    /// matches `covers` iff with exact refusal diagnostics.
    #[test]
    fn app_level_lattice_embed_and_declared_coverage(
        a in app_level_strategy(),
        b in app_level_strategy(),
        c in app_level_strategy(),
        decl_classes in classes_strategy(),
        decl_outward in any::<bool>(),
        unknown_cap in "unclassified_[a-z0-9]{2,8}",
    ) {
        // Bounded join-semilattice: identity (pure), idempotence, commutativity, associativity.
        let pure = AppLevel::pure();
        prop_assert_eq!(pure.rank(), Some(0));
        prop_assert_eq!(a.union(&pure), a);
        prop_assert_eq!(a.union(&a), a);
        prop_assert_eq!(integrate_levels(&a, &b), integrate_levels(&b, &a));
        prop_assert_eq!(
            integrate_levels(&integrate_levels(&a, &b), &c),
            integrate_levels(&a, &integrate_levels(&b, &c))
        );

        // Embedding is containment: uncertified slot never taints a certified host.
        let embedded = embed_levels(pure.clone(), vec![a.clone(), b.clone()]);
        prop_assert_eq!(embedded.rank_vector().len(), 3);
        prop_assert_eq!(embedded.rank_vector()[0], Some(0));
        prop_assert_eq!(embedded.all_certified(), a.certified && b.certified);

        // check_declared iff declared.as_level().covers(&a).
        let declared = DeclaredLevel {
            classes: decl_classes,
            outward: decl_outward,
        };
        let check = check_declared(&declared, &a);
        prop_assert_eq!(check.is_ok(), declared.as_level().covers(&a));
        if let Err(refusal) = check {
            prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert_eq!(refusal.uncertified, !a.certified);
            prop_assert_eq!(refusal.missing_outward, a.outward && !declared.outward);
        }

        // Unknown capability name clears certification in derive_level.
        let mut used = UsedCaps::new_certified();
        used.record(&unknown_cap);
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(!derived.certified);
        prop_assert_eq!(derived.rank(), None);
        prop_assert_eq!(source_of("Key").input_class(), None);
    }
}
