#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

use id_caps::cap_expr::{CapExpr, CapExprParseError, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapExpr, TypedCapProfile};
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

fn hash_of<T: Hash>(val: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    val.hash(&mut hasher);
    hasher.finish()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_profile_round_trip_and_name_collection_for_registered_caps(
        req_indices in prop::collection::vec(0usize..1000, 1..5),
        opt_indices in prop::collection::vec(0usize..1000, 0..4),
        op_choice in 0u8..3,
        param_key in "[a-z][a-z0-9_]{0,10}",
        param_val in "[a-zA-Z0-9._-]{1,16}",
        degrade_note in proptest::option::of("[a-zA-Z0-9 ]{1,24}"),
    ) {
        let providers = valid_provider_names();
        prop_assume!(!providers.is_empty());

        let mut expected_names = BTreeSet::new();
        let req_atoms: Vec<CapExpr> = req_indices
            .iter()
            .enumerate()
            .map(|(i, idx)| {
                let name = providers[*idx % providers.len()];
                expected_names.insert(name);
                if i == 0 {
                    let mut params = BTreeMap::new();
                    params.insert(param_key.clone(), ParamVal::Str(param_val.clone()));
                    CapExpr::atom_with_params(name, params)
                } else {
                    CapExpr::atom(name)
                }
            })
            .collect();

        let required = if req_atoms.len() == 1 {
            req_atoms[0].clone()
        } else {
            match op_choice {
                0 => CapExpr::AllOf(req_atoms),
                1 => CapExpr::AnyOf(req_atoms),
                _ => CapExpr::Prefer(req_atoms),
            }
        };

        let optional: Vec<OptionalClause> = opt_indices
            .iter()
            .enumerate()
            .map(|(i, idx)| {
                let name = providers[*idx % providers.len()];
                expected_names.insert(name);
                OptionalClause {
                    id: format!("opt_{i}"),
                    expr: CapExpr::atom(name),
                    degrade_note: degrade_note.clone(),
                }
            })
            .collect();

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required,
            optional,
        };

        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        prop_assert_eq!(profile.to_doc(), doc);
        prop_assert_eq!(profile.required.to_expr(), profile.to_doc().required);

        let actual_names: BTreeSet<&str> = profile.names().iter().map(|c| c.as_str()).collect();
        prop_assert_eq!(actual_names, expected_names);
    }

    #[test]
    fn unknown_and_test_only_cap_names_are_refused_verbatim(
        raw in "[a-zA-Z0-9._<>*-]{1,24}",
    ) {
        let providers = valid_provider_names();
        prop_assume!(!providers.contains(&raw.as_str()));
        prop_assume!(raw != "RegistryProbe");

        prop_assert_eq!(
            CapName::parse(&raw),
            Err(CapProfileError::UnknownCapability { name: raw.clone() })
        );

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(raw.clone()),
            optional: vec![],
        };
        let err = TypedCapProfile::from_doc(&doc).unwrap_err();
        prop_assert_eq!(err.clone(), CapProfileError::UnknownCapability { name: raw.clone() });
        prop_assert!(err.to_string().contains(&raw));
    }

    #[test]
    fn cap_name_ordering_equality_and_hash_match_as_str(
        idx_a in 0usize..1000,
        idx_b in 0usize..1000,
    ) {
        let providers = valid_provider_names();
        prop_assume!(!providers.is_empty());

        let name_a = providers[idx_a % providers.len()];
        let name_b = providers[idx_b % providers.len()];
        let a = CapName::parse(name_a).unwrap();
        let b = CapName::parse(name_b).unwrap();

        prop_assert_eq!(a.as_str(), name_a);
        prop_assert_eq!(a.manifest().name, name_a);
        prop_assert_eq!(a.to_string(), name_a);
        prop_assert_eq!(a == b, name_a == name_b);
        prop_assert_eq!(a.cmp(&b), name_a.cmp(name_b));
        prop_assert_eq!(a.partial_cmp(&b), Some(name_a.cmp(name_b)));
        if a == b {
            prop_assert_eq!(hash_of(&a), hash_of(&b));
        }
    }

    #[test]
    fn unsupported_schema_versions_preserve_document_error(
        bad_version in (2u32..=10_000),
    ) {
        let providers = valid_provider_names();
        prop_assume!(!providers.is_empty());

        let doc = CapRequirementsDoc {
            schema_version: bad_version,
            required: CapExpr::atom(providers[0]),
            optional: vec![],
        };
        prop_assert_eq!(
            TypedCapProfile::from_doc(&doc),
            Err(CapProfileError::Document(
                CapExprParseError::UnsupportedSchemaVersion(bad_version)
            ))
        );
    }
}

#[test]
fn test_probe_wildcard_and_unknown_marker_are_refused() {
    assert_eq!(
        CapName::parse("RegistryProbe"),
        Err(CapProfileError::TestOnlyCapability)
    );
    assert!(
        CapProfileError::TestOnlyCapability
            .to_string()
            .contains("RegistryProbe")
    );
    for marker in ["*", "<unknown>"] {
        assert_eq!(
            CapName::parse(marker),
            Err(CapProfileError::UnknownCapability {
                name: marker.to_owned(),
            })
        );
    }
    // Verify TypedCapExpr::to_expr preserves nested combinators cleanly.
    let providers = valid_provider_names();
    if let Some(&first) = providers.first() {
        let cap = CapName::parse(first).unwrap();
        let nested = TypedCapExpr::AllOf(vec![TypedCapExpr::Atom {
            cap,
            params: BTreeMap::new(),
        }]);
        assert_eq!(nested.to_expr(), CapExpr::AllOf(vec![CapExpr::atom(first)]));
    }
}
