//! Property-based tests for [`id_caps::cap_profile`] (#26114).
//!
//! Producer batch `id-caps-cap-profile-175303z-v1` (Run 201).

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapExprParseError, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapExpr, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const TEST_PROBE_NAME: &str = "RegistryProbe";

fn non_probe_provider_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|name| *name != TEST_PROBE_NAME)
        .collect()
}

fn build_expr_from_indices(pool: &[&'static str], indices: &[usize], op_kind: u8) -> CapExpr {
    let leaves: Vec<CapExpr> = indices
        .iter()
        .filter_map(|idx| pool.get(*idx % pool.len()).map(|name| CapExpr::atom(*name)))
        .collect();
    if leaves.len() == 1 {
        return leaves
            .into_iter()
            .next()
            .unwrap_or_else(|| CapExpr::AllOf(Vec::new()));
    }
    match op_kind % 3 {
        0 => CapExpr::AllOf(leaves),
        1 => CapExpr::AnyOf(leaves),
        _ => CapExpr::Prefer(leaves),
    }
}

proptest! {
    #[test]
    fn prop_cap_name_ordering_display_and_rejection_invariants(
        idx_a in 0usize..256usize,
        idx_b in 0usize..256usize,
        bad_suffix in "[a-z0-9]{2,12}",
    ) {
        let pool = non_probe_provider_names();
        prop_assume!(!pool.is_empty());

        let Some(&name_a) = pool.get(idx_a % pool.len()) else {
            return Ok(());
        };
        let Some(&name_b) = pool.get(idx_b % pool.len()) else {
            return Ok(());
        };

        let parsed_a = CapName::parse(name_a);
        let parsed_b = CapName::parse(name_b);
        prop_assert!(parsed_a.is_ok());
        prop_assert!(parsed_b.is_ok());

        if let (Ok(a), Ok(b)) = (parsed_a, parsed_b) {
            prop_assert_eq!(a.as_str(), name_a);
            prop_assert_eq!(a.manifest().name, name_a);
            prop_assert_eq!(a.to_string(), name_a);
            prop_assert_eq!(format!("{a:?}"), format!("CapName({name_a:?})"));
            prop_assert_eq!(a.cmp(&b), name_a.cmp(name_b));
            prop_assert_eq!(a == b, name_a == name_b);
        }

        prop_assert_eq!(
            CapName::parse(TEST_PROBE_NAME),
            Err(CapProfileError::TestOnlyCapability)
        );

        let unknown = format!("unknown.cap.{bad_suffix}");
        let err = CapName::parse(&unknown);
        prop_assert_eq!(
            err.clone(),
            Err(CapProfileError::UnknownCapability {
                name: unknown.clone(),
            })
        );
        if let Err(e) = err {
            prop_assert!(e.to_string().contains(&format!("`{unknown}`")));
        }
    }

    #[test]
    fn prop_typed_cap_profile_from_doc_and_to_doc_round_trip(
        req_indices in proptest::collection::vec(0usize..256usize, 1..=4),
        req_op in 0u8..3u8,
        opt_specs in proptest::collection::vec(
            (
                proptest::collection::vec(0usize..256usize, 1..=3),
                0u8..3u8,
                prop::option::of("[a-z ]{3,20}"),
            ),
            0..=3,
        ),
    ) {
        let pool = non_probe_provider_names();
        prop_assume!(!pool.is_empty());

        let required = build_expr_from_indices(&pool, &req_indices, req_op);
        let optional: Vec<OptionalClause> = opt_specs
            .into_iter()
            .enumerate()
            .map(|(idx, (cap_idxs, op, degrade_note))| OptionalClause {
                id: format!("opt_{idx}"),
                expr: build_expr_from_indices(&pool, &cap_idxs, op),
                degrade_note,
            })
            .collect();

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required,
            optional,
        };

        let parsed = TypedCapProfile::from_doc(&doc);
        prop_assert!(parsed.is_ok(), "valid doc failed: {:?}", parsed.err());
        if let Ok(profile) = parsed {
            prop_assert_eq!(profile.to_doc(), doc.clone());
            prop_assert!(!profile.required.is_empty());
            prop_assert_eq!(profile.has_optional(), !doc.optional.is_empty());

            let union: BTreeSet<CapName> = profile
                .required_names()
                .union(&profile.optional_names())
                .copied()
                .collect();
            prop_assert_eq!(profile.names(), union);

            for &name in &pool {
                if let Ok(cap) = CapName::parse(name) {
                    prop_assert_eq!(profile.contains(cap), profile.names().contains(&cap));
                }
            }

            for clause in &doc.optional {
                let found = profile.optional_clause(&clause.id);
                prop_assert!(found.is_some());
                if let Some(typed_clause) = found {
                    prop_assert_eq!(&typed_clause.degrade_note, &clause.degrade_note);
                }
            }
            prop_assert!(profile.optional_clause("nonexistent_clause").is_none());
        }
    }

    #[test]
    fn prop_profile_diff_and_subset_lattice_laws(
        req_a in proptest::collection::vec(0usize..256usize, 1..=3),
        opt_a in proptest::collection::vec(0usize..256usize, 0..=3),
        req_b in proptest::collection::vec(0usize..256usize, 1..=3),
        opt_b in proptest::collection::vec(0usize..256usize, 0..=3),
    ) {
        let pool = non_probe_provider_names();
        prop_assume!(!pool.is_empty());

        let make_doc = |reqs: &[usize], opts: &[usize]| CapRequirementsDoc {
            schema_version: 1,
            required: build_expr_from_indices(&pool, reqs, 0),
            optional: if opts.is_empty() {
                Vec::new()
            } else {
                vec![OptionalClause {
                    id: "extra".to_owned(),
                    expr: build_expr_from_indices(&pool, opts, 1),
                    degrade_note: None,
                }]
            },
        };

        let Ok(prof_a) = TypedCapProfile::from_doc(&make_doc(&req_a, &opt_a)) else {
            return Ok(());
        };
        let Ok(prof_b) = TypedCapProfile::from_doc(&make_doc(&req_b, &opt_b)) else {
            return Ok(());
        };

        prop_assert!(prof_a.is_subset_of(&prof_a));
        prop_assert!(prof_a.names_not_in(&prof_a).is_empty());
        prop_assert!(prof_a.required_names_not_in(&prof_a).is_empty());

        let diff_ab = prof_a.names_not_in(&prof_b);
        let req_diff_ab = prof_a.required_names_not_in(&prof_b);
        prop_assert_eq!(prof_a.is_subset_of(&prof_b), diff_ab.is_empty());
        prop_assert!(req_diff_ab.is_subset(&diff_ab));
        prop_assert!(diff_ab.is_disjoint(&prof_b.names()));

        let reconstructed: BTreeSet<CapName> = diff_ab
            .union(&prof_a.names().intersection(&prof_b.names()).copied().collect())
            .copied()
            .collect();
        prop_assert_eq!(reconstructed, prof_a.names());
    }

    #[test]
    fn prop_unknown_name_reports_first_in_document_order(
        valid_idx in 0usize..256usize,
        first_tag in "[a-z0-9]{2,8}",
        second_tag in "[a-z0-9]{2,8}",
        both_in_required in any::<bool>(),
    ) {
        let pool = non_probe_provider_names();
        prop_assume!(!pool.is_empty());
        let Some(&valid_name) = pool.get(valid_idx % pool.len()) else {
            return Ok(());
        };

        let first_unknown = format!("missing.first.{first_tag}");
        let second_unknown = format!("missing.second.{second_tag}");

        let doc = if both_in_required {
            CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::AllOf(vec![
                    CapExpr::atom(valid_name),
                    CapExpr::atom(&first_unknown),
                    CapExpr::atom(&second_unknown),
                ]),
                optional: Vec::new(),
            }
        } else {
            CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::AllOf(vec![
                    CapExpr::atom(valid_name),
                    CapExpr::atom(&first_unknown),
                ]),
                optional: vec![OptionalClause {
                    id: "opt".to_owned(),
                    expr: CapExpr::atom(&second_unknown),
                    degrade_note: None,
                }],
            }
        };

        prop_assert_eq!(
            TypedCapProfile::from_doc(&doc),
            Err(CapProfileError::UnknownCapability {
                name: first_unknown,
            })
        );
    }

    #[test]
    fn prop_unsupported_schema_version_and_toml_parse_invariants(
        bad_version in prop_oneof![Just(0u32), 2u32..=10_000u32],
        req_idx in 0usize..256usize,
        opt_idx in 0usize..256usize,
        clause_id in "[a-z][a-z0-9_]{1,10}",
    ) {
        let pool = non_probe_provider_names();
        prop_assume!(!pool.is_empty());
        let Some(&req_name) = pool.get(req_idx % pool.len()) else {
            return Ok(());
        };
        let Some(&opt_name) = pool.get(opt_idx % pool.len()) else {
            return Ok(());
        };

        let bad_doc = CapRequirementsDoc {
            schema_version: bad_version,
            required: CapExpr::atom(req_name),
            optional: Vec::new(),
        };
        prop_assert_eq!(
            TypedCapProfile::from_doc(&bad_doc),
            Err(CapProfileError::Document(
                CapExprParseError::UnsupportedSchemaVersion(bad_version)
            ))
        );

        let toml_input = format!(
            "[capabilities.requirements]\nschema_version = 1\nrequired = {{ cap = \"{req_name}\" }}\n\n[[capabilities.requirements.optional]]\nid = \"{clause_id}\"\nexpr = {{ cap = \"{opt_name}\" }}\n"
        );
        let parsed = TypedCapProfile::parse_toml(&toml_input);
        prop_assert!(parsed.is_ok(), "valid TOML failed: {:?}", parsed.err());
        if let Ok(profile) = parsed {
            let mut expected = BTreeSet::new();
            if let Ok(c1) = CapName::parse(req_name) {
                expected.insert(c1);
            }
            if let Ok(c2) = CapName::parse(opt_name) {
                expected.insert(c2);
            }
            prop_assert_eq!(profile.names(), expected);
        }

        let empty_expr = TypedCapExpr::AllOf(Vec::new());
        prop_assert!(empty_expr.is_empty());
        prop_assert!(empty_expr.names().is_empty());
    }
}
