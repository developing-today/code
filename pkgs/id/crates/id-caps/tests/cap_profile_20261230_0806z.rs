//! Integration tests for `id_caps::cap_profile` registry-backed `CapName`,
//! `TypedCapProfile` boundary validation, round-trip conversion, and typed diffs (Refs #26114).

use std::collections::BTreeSet;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn two_registered_caps() -> (&'static str, &'static str) {
    let mut iter = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|&name| name != "RegistryProbe");
    let first = iter.next().unwrap_or("ChatRead");
    let second = iter.next().unwrap_or(first);
    (first, second)
}

#[test]
fn cap_name_parse_enforces_registry_membership_and_rejects_test_probe()
-> Result<(), CapProfileError> {
    assert_eq!(
        CapName::parse("RegistryProbe"),
        Err(CapProfileError::TestOnlyCapability)
    );
    assert_eq!(
        CapName::parse("*"),
        Err(CapProfileError::UnknownCapability {
            name: String::from("*"),
        })
    );
    assert_eq!(
        CapName::parse("NoSuchCap20261230"),
        Err(CapProfileError::UnknownCapability {
            name: String::from("NoSuchCap20261230"),
        })
    );

    let (cap_a_str, cap_b_str) = two_registered_caps();
    let cap_a = CapName::parse(cap_a_str)?;
    let cap_b = CapName::parse(cap_b_str)?;
    assert_eq!(cap_a.as_str(), cap_a_str);
    assert_eq!(cap_a.manifest().name, cap_a_str);
    assert_eq!(cap_a.cmp(&cap_b), cap_a_str.cmp(cap_b_str));
    Ok(())
}

#[test]
fn typed_cap_profile_roundtrips_doc_and_computes_typed_diffs() -> Result<(), CapProfileError> {
    let (cap_a_str, cap_b_str) = two_registered_caps();
    let cap_a = CapName::parse(cap_a_str)?;
    let cap_b = CapName::parse(cap_b_str)?;

    let base_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom(cap_a_str),
        optional: Vec::new(),
    };
    let base_profile = TypedCapProfile::from_doc(&base_doc)?;
    assert_eq!(base_profile.to_doc(), base_doc);
    assert!(!base_profile.has_optional());
    assert!(base_profile.contains(cap_a));
    assert_eq!(base_profile.optional_clause("missing"), None);

    let expanded_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom(cap_a_str)]),
        optional: vec![OptionalClause {
            id: String::from("extra-feature"),
            expr: CapExpr::atom(cap_b_str),
            degrade_note: Some(String::from("optional enhancement")),
        }],
    };
    let expanded = TypedCapProfile::from_doc(&expanded_doc)?;
    assert_eq!(expanded.to_doc(), expanded_doc);
    assert!(expanded.has_optional());
    assert!(expanded.optional_clause("extra-feature").is_some());
    assert!(base_profile.is_subset_of(&expanded));

    let required_only: BTreeSet<CapName> = [cap_a].into_iter().collect();
    assert_eq!(expanded.required_names(), required_only);
    assert_eq!(
        expanded.required_names_not_in(&base_profile),
        BTreeSet::new()
    );

    if cap_a != cap_b {
        let added = expanded.names_not_in(&base_profile);
        let expected_added: BTreeSet<CapName> = [cap_b].into_iter().collect();
        assert_eq!(added, expected_added);
        assert!(!expanded.is_subset_of(&base_profile));
    }
    Ok(())
}

#[test]
fn typed_cap_profile_rejects_unknown_name_in_required_or_optional_clauses() {
    let bad_required = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("MisspelledCap20261230"),
        optional: Vec::new(),
    };
    assert_eq!(
        TypedCapProfile::from_doc(&bad_required),
        Err(CapProfileError::UnknownCapability {
            name: String::from("MisspelledCap20261230"),
        })
    );

    let bad_optional = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![OptionalClause {
            id: String::from("bad-opt"),
            expr: CapExpr::atom("RegistryProbe"),
            degrade_note: None,
        }],
    };
    assert_eq!(
        TypedCapProfile::from_doc(&bad_optional),
        Err(CapProfileError::TestOnlyCapability)
    );
}
