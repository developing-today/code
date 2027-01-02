//! Pass-2 property-based tests for `id_caps::cap_profile` (Run 252).
//!
//! Covers `CapName::parse` ordering/Display/fail-closed rejections,
//! `TypedCapProfile::from_doc` <-> `to_doc` lossless round-trips, set-algebra
//! and diff invariants (`names`, `required_names`, `optional_names`,
//! `is_subset_of`, `names_not_in`, `required_names_not_in`), and fail-closed
//! rejection of unknown or test-only capabilities in required/optional clauses.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use proptest::prelude::*;

const KNOWN_CAPS: [&str; 4] = ["time.now", "chat.history", "random.u64", "http.fetch"];

fn expr_from_mask(mask: u8, combinator: u8) -> CapExpr {
    let mut atoms = Vec::new();
    for (idx, cap) in KNOWN_CAPS.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            atoms.push(CapExpr::atom(*cap));
        }
    }
    if atoms.is_empty() {
        atoms.push(CapExpr::atom(KNOWN_CAPS[0]));
    }
    if atoms.len() == 1 {
        return atoms.remove(0);
    }
    match combinator % 3 {
        0 => CapExpr::AllOf(atoms),
        1 => CapExpr::AnyOf(atoms),
        _ => CapExpr::Prefer(atoms),
    }
}

fn doc_from_parts(
    req_mask: u8,
    req_comb: u8,
    opt_specs: &[(u8, u8)],
) -> CapRequirementsDoc {
    let optional = opt_specs
        .iter()
        .enumerate()
        .map(|(idx, (mask, comb))| OptionalClause {
            id: format!("opt-{idx}"),
            expr: expr_from_mask(*mask, *comb),
            degrade_note: Some(format!("degraded opt-{idx}")),
        })
        .collect();
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: expr_from_mask(req_mask, req_comb),
        optional,
    }
}

proptest! {
    /// `CapName::parse` accepts registered providers with string-consistent
    /// ordering and `Display`, and fails closed on `"RegistryProbe"`, `"*"`,
    /// `"<unknown>"`, and arbitrary unknown names.
    #[test]
    fn cap_name_parse_ordering_and_fail_closed_rejections(
        idx_a in 0usize..KNOWN_CAPS.len(),
        idx_b in 0usize..KNOWN_CAPS.len(),
        unknown_suffix in "[a-z0-9_]{1,12}",
    ) {
        let name_a = KNOWN_CAPS[idx_a];
        let name_b = KNOWN_CAPS[idx_b];
        let parsed_a = CapName::parse(name_a);
        let parsed_b = CapName::parse(name_b);
        prop_assert!(parsed_a.is_ok());
        prop_assert!(parsed_b.is_ok());
        if let (Ok(a), Ok(b)) = (parsed_a, parsed_b) {
            prop_assert_eq!(a.as_str(), name_a);
            prop_assert_eq!(a.manifest().name, name_a);
            prop_assert_eq!(a.cmp(&b), name_a.cmp(name_b));
            let mut rendered = String::new();
            prop_assert!(write!(&mut rendered, "{a}").is_ok());
            prop_assert_eq!(rendered, name_a);
        }

        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
        prop_assert_eq!(
            CapName::parse("*"),
            Err(CapProfileError::UnknownCapability { name: "*".to_owned() })
        );
        prop_assert_eq!(
            CapName::parse("<unknown>"),
            Err(CapProfileError::UnknownCapability {
                name: "<unknown>".to_owned(),
            })
        );

        let bad = format!("NotARealProvider_{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&bad),
            Err(CapProfileError::UnknownCapability { name: bad })
        );
    }

    /// Valid documents round-trip losslessly through `TypedCapProfile::from_doc`
    /// and `to_doc`, preserving optional clause lookup semantics.
    #[test]
    fn typed_cap_profile_from_doc_to_doc_roundtrip(
        req_mask in 1u8..16u8,
        req_comb in 0u8..3u8,
        opt_specs in prop::collection::vec((1u8..16u8, 0u8..3u8), 0..4),
    ) {
        let doc = doc_from_parts(req_mask, req_comb, &opt_specs);
        let parsed = TypedCapProfile::from_doc(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(profile) = parsed {
            prop_assert_eq!(profile.to_doc(), doc);
            prop_assert_eq!(profile.has_optional(), !opt_specs.is_empty());
            prop_assert!(!profile.required.is_empty());
            for idx in 0..opt_specs.len() {
                let id = format!("opt-{idx}");
                prop_assert!(profile.optional_clause(&id).is_some());
            }
            prop_assert!(profile.optional_clause("nonexistent-opt").is_none());
        }
    }

    /// Profile name sets and typed diff helpers satisfy union, membership,
    /// subset-difference duality, and reflexivity invariants.
    #[test]
    fn profile_set_algebra_and_diff_invariants(
        req_a in 1u8..16u8,
        comb_a in 0u8..3u8,
        opt_a in prop::collection::vec((1u8..16u8, 0u8..3u8), 0..3),
        req_b in 1u8..16u8,
        comb_b in 0u8..3u8,
        opt_b in prop::collection::vec((1u8..16u8, 0u8..3u8), 0..3),
    ) {
        let doc_a = doc_from_parts(req_a, comb_a, &opt_a);
        let doc_b = doc_from_parts(req_b, comb_b, &opt_b);
        let pa = TypedCapProfile::from_doc(&doc_a);
        let pb = TypedCapProfile::from_doc(&doc_b);
        prop_assert!(pa.is_ok());
        prop_assert!(pb.is_ok());

        if let (Ok(a), Ok(b)) = (pa, pb) {
            let union_a: BTreeSet<CapName> = a
                .required_names()
                .union(&a.optional_names())
                .copied()
                .collect();
            prop_assert_eq!(a.names(), union_a);

            for raw in KNOWN_CAPS {
                if let Ok(cap) = CapName::parse(raw) {
                    prop_assert_eq!(a.contains(cap), a.names().contains(&cap));
                }
            }

            prop_assert!(a.is_subset_of(&a));
            prop_assert!(a.names_not_in(&a).is_empty());
            prop_assert!(a.required_names_not_in(&a).is_empty());

            let diff = a.names_not_in(&b);
            prop_assert_eq!(a.is_subset_of(&b), diff.is_empty());
            prop_assert!(a.required_names_not_in(&b).is_subset(&diff));
        }
    }

    /// Injecting an unknown or test-only capability into `required` or an
    /// `optional` clause fails closed with the matching `CapProfileError`.
    #[test]
    fn from_doc_rejects_unknown_and_test_only_capabilities(
        in_optional in any::<bool>(),
        use_test_probe in any::<bool>(),
        suffix in "[a-z0-9]{1,8}",
    ) {
        let bad_name = if use_test_probe {
            "RegistryProbe".to_owned()
        } else {
            format!("FakeCap_{suffix}")
        };

        let doc = if in_optional {
            CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("time.now"),
                optional: vec![OptionalClause {
                    id: "bad-opt".to_owned(),
                    expr: CapExpr::atom(bad_name.clone()),
                    degrade_note: None,
                }],
            }
        } else {
            CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::AllOf(vec![
                    CapExpr::atom("time.now"),
                    CapExpr::atom(bad_name.clone()),
                ]),
                optional: Vec::new(),
            }
        };

        let res = TypedCapProfile::from_doc(&doc);
        let expected = if use_test_probe {
            CapProfileError::TestOnlyCapability
        } else {
            CapProfileError::UnknownCapability { name: bad_name }
        };
        prop_assert_eq!(res.as_ref().err(), Some(&expected));
        if let Err(err) = res {
            let mut rendered = String::new();
            prop_assert!(write!(&mut rendered, "{err}").is_ok());
            prop_assert!(!rendered.is_empty());
        }
    }
}
