//! Standalone `WANTS_PROTOCOL.md` vs. `id_caps::cap_profile` contract tests
//! (Refs #20792, #20785, #28216).
//!
//! Pins the registry-checked `CapName` newtype, `CapProfileError` precedence
//! and display formatting, `TypedCapExpr` / `TypedCapProfile` lossless
//! round-tripping with `CapRequirementsDoc`, `PROVIDER_REGISTRY` ordering/hash
//! consistency, and `proptest!` invariants.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapRequirementsDoc, OptionalClause,
    ParamVal, collect_referenced_caps,
};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapExpr, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const TEST_PROBE_NAME: &str = "RegistryProbe";

fn valid_provider_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|manifest| manifest.name)
        .filter(|name| *name != TEST_PROBE_NAME)
        .collect()
}

fn doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required,
        optional,
    }
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn cap_name_rejects_probe_wildcards_whitespace_and_case_variants() {
    assert_eq!(
        CapName::parse(TEST_PROBE_NAME),
        Err(CapProfileError::TestOnlyCapability)
    );
    let probe_msg = format!("{}", CapProfileError::TestOnlyCapability);
    assert!(probe_msg.contains(TEST_PROBE_NAME));

    for invalid in [
        "",
        " ",
        "*",
        "<unknown>",
        " time.now",
        "time.now ",
        "TIME.NOW",
        "Time.Now",
        "registryprobe",
        "not.a.real.capability",
    ] {
        let parsed = CapName::parse(invalid);
        assert_eq!(
            parsed,
            Err(CapProfileError::UnknownCapability {
                name: invalid.to_owned(),
            })
        );
        if let Err(err) = parsed {
            let formatted = format!("{err}");
            assert!(formatted.contains(invalid));
        }
    }
}

#[test]
fn cap_name_ordering_equality_hash_and_display_match_str() {
    let names = valid_provider_names();
    assert!(!names.is_empty());

    let mut parsed: Vec<CapName> = Vec::with_capacity(names.len());
    for name in &names {
        let res = CapName::parse(name);
        assert!(res.is_ok());
        if let Ok(cap) = res {
            assert_eq!(cap.as_str(), *name);
            assert_eq!(cap.manifest().name, *name);
            assert_eq!(format!("{cap}"), *name);
            assert_eq!(format!("{cap:?}"), format!("CapName({name:?})"));
            assert_eq!(hash_of(&cap), hash_of(name));
            parsed.push(cap);
        }
    }

    let mut sorted_caps = parsed;
    sorted_caps.sort();
    let sorted_from_caps: Vec<&str> = sorted_caps.iter().map(|cap| cap.as_str()).collect();

    let mut sorted_strs = names;
    sorted_strs.sort_unstable();
    assert_eq!(sorted_from_caps, sorted_strs);
}

#[test]
fn structural_validation_precedes_capability_name_lookup() {
    // Unsupported schema version wins over unknown capability name.
    let bad_version = CapRequirementsDoc {
        schema_version: 99,
        required: CapExpr::atom("nonexistent.cap"),
        optional: Vec::new(),
    };
    assert_eq!(
        TypedCapProfile::from_doc(&bad_version),
        Err(CapProfileError::Document(
            CapExprParseError::UnsupportedSchemaVersion(99)
        ))
    );

    // Duplicate optional clause ID wins over test-only probe name.
    let dup_optional = doc(
        CapExpr::atom(TEST_PROBE_NAME),
        vec![
            OptionalClause {
                id: "dup".to_owned(),
                expr: CapExpr::atom("time.now"),
                degrade_note: None,
            },
            OptionalClause {
                id: "dup".to_owned(),
                expr: CapExpr::atom("http.fetch"),
                degrade_note: None,
            },
        ],
    );
    assert_eq!(
        TypedCapProfile::from_doc(&dup_optional),
        Err(CapProfileError::Document(
            CapExprParseError::DuplicateOptionalId("dup".to_owned())
        ))
    );
}

#[test]
fn first_unknown_name_in_document_order_is_reported() {
    let input = doc(
        CapExpr::AllOf(vec![
            CapExpr::atom("time.now"),
            CapExpr::AnyOf(vec![
                CapExpr::atom("first.bad"),
                CapExpr::atom("second.bad"),
            ]),
        ]),
        vec![OptionalClause {
            id: "opt".to_owned(),
            expr: CapExpr::atom("third.bad"),
            degrade_note: None,
        }],
    );
    assert_eq!(
        TypedCapProfile::from_doc(&input),
        Err(CapProfileError::UnknownCapability {
            name: "first.bad".to_owned(),
        })
    );
}

#[test]
fn unknown_name_in_optional_clause_reported_in_order_after_valid_required() {
    let input = doc(
        CapExpr::atom("time.now"),
        vec![
            OptionalClause {
                id: "opt-1".to_owned(),
                expr: CapExpr::atom("http.fetch"),
                degrade_note: Some("offline mode".to_owned()),
            },
            OptionalClause {
                id: "opt-2".to_owned(),
                expr: CapExpr::Prefer(vec![
                    CapExpr::atom("chat.history"),
                    CapExpr::atom("opt.second.bad"),
                ]),
                degrade_note: None,
            },
            OptionalClause {
                id: "opt-3".to_owned(),
                expr: CapExpr::atom("opt.third.bad"),
                degrade_note: None,
            },
        ],
    );
    assert_eq!(
        TypedCapProfile::from_doc(&input),
        Err(CapProfileError::UnknownCapability {
            name: "opt.second.bad".to_owned(),
        })
    );
}

#[test]
fn typed_profile_preserves_arbitrary_params_pinning_current_boundary_behavior() {
    // Drift pin (documented in EXPOSITION.md & PROPOSED_ISSUES.md):
    // `TypedCapProfile::from_doc` validates capability names against
    // `PROVIDER_REGISTRY`, while forwarding `params` verbatim without
    // per-provider parameter schema checks.
    let mut params = BTreeMap::new();
    params.insert("custom_key".to_owned(), ParamVal::Bool(true));
    params.insert("limit".to_owned(), ParamVal::Int(42));
    params.insert(
        "hosts".to_owned(),
        ParamVal::StrList(vec!["example.com".to_owned()]),
    );

    let input = doc(
        CapExpr::atom_with_params("time.now", params.clone()),
        Vec::new(),
    );
    let profile = TypedCapProfile::from_doc(&input);
    assert!(profile.is_ok());
    if let Ok(typed) = profile {
        assert_eq!(typed.to_doc(), input);
        if let TypedCapExpr::Atom {
            cap,
            params: typed_params,
        } = &typed.required
        {
            assert_eq!(cap.as_str(), "time.now");
            assert_eq!(*typed_params, params);
        } else {
            assert!(matches!(typed.required, TypedCapExpr::Atom { .. }));
        }
    }
}

#[test]
fn parse_toml_and_from_doc_agree_on_valid_and_invalid_inputs() {
    let toml_input = r#"
        schema_version = 1
        required = { op = "prefer", items = [
            { cap = "time.now" },
            { cap = "http.fetch", params = { max_bytes = 1024 } }
        ] }

        [[optional]]
        id = "scrollback"
        degrade_note = "history disabled"
        expr = { op = "all_of", items = [{ cap = "chat.history" }] }
    "#;
    let parsed = TypedCapProfile::parse_toml(toml_input);
    assert!(parsed.is_ok());
    if let Ok(profile) = parsed {
        let round_tripped = TypedCapProfile::from_doc(&profile.to_doc());
        assert_eq!(round_tripped, Ok(profile.clone()));
        let expected_names: BTreeSet<&str> = ["chat.history", "http.fetch", "time.now"]
            .into_iter()
            .collect();
        let actual_names: BTreeSet<&str> = profile.names().iter().map(|cap| cap.as_str()).collect();
        assert_eq!(actual_names, expected_names);
    }

    let bad_toml = "not valid toml = [";
    let err = TypedCapProfile::parse_toml(bad_toml);
    assert!(matches!(
        err,
        Err(CapProfileError::Document(CapExprParseError::TomlParse(_)))
    ));
}

fn provider_name_strategy() -> impl Strategy<Value = String> {
    let names = valid_provider_names();
    prop::sample::select(names).prop_map(ToOwned::to_owned)
}

fn param_val_strategy() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9._-]{1,12}".prop_map(ParamVal::Str),
        (-1000_i64..1000_i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9.-]{1,10}", 0..=3).prop_map(ParamVal::StrList),
    ]
}

fn valid_cap_expr_strategy() -> impl Strategy<Value = CapExpr> {
    let leaf = (
        provider_name_strategy(),
        prop::collection::btree_map("[a-z_]{1,8}", param_val_strategy(), 0..=2),
    )
        .prop_map(|(cap, params)| CapExpr::atom_with_params(cap, params));

    leaf.prop_recursive(3, 12, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 1..=3).prop_map(CapExpr::AllOf),
            prop::collection::vec(inner.clone(), 1..=3).prop_map(CapExpr::AnyOf),
            prop::collection::vec(inner, 1..=3).prop_map(CapExpr::Prefer),
        ]
    })
}

proptest! {
    #[test]
    fn prop_valid_profiles_round_trip_and_names_match_collect_referenced_caps(
        required in valid_cap_expr_strategy(),
        opt_exprs in prop::collection::vec(valid_cap_expr_strategy(), 0..=3),
    ) {
        let optional: Vec<OptionalClause> = opt_exprs
            .into_iter()
            .enumerate()
            .map(|(idx, expr)| OptionalClause {
                id: format!("opt-{idx}"),
                expr,
                degrade_note: if idx % 2 == 0 {
                    Some(format!("degrade-{idx}"))
                } else {
                    None
                },
            })
            .collect();

        let input = doc(required, optional);
        let parsed = TypedCapProfile::from_doc(&input);
        prop_assert!(parsed.is_ok());

        if let Ok(profile) = parsed {
            prop_assert_eq!(profile.to_doc(), input.clone());

            let mut expected = collect_referenced_caps(&input.required);
            for clause in &input.optional {
                expected.extend(collect_referenced_caps(&clause.expr));
            }
            let actual: BTreeSet<String> = profile
                .names()
                .iter()
                .map(|cap| cap.as_str().to_owned())
                .collect();
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn prop_unknown_prefixed_names_always_rejected_with_exact_spelling(
        suffix in "[a-z0-9._-]{1,20}",
    ) {
        let unknown = format!("unregistered_drift_cap.{suffix}");
        let parsed = CapName::parse(&unknown);
        prop_assert_eq!(
            parsed,
            Err(CapProfileError::UnknownCapability { name: unknown })
        );
    }
}
