//! Cross-module property-based tests spanning `session_synth::wire_serde`,
//! `library_manifest`, and `cap_agreement` in `id-caps`.
//!
//! Producer batch: `id-caps-wire-serde-lib-manifest-agreement-props-144712z-v1`
//! (Refs #20785, Refs #4403).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    InspectionError, SessionAgreementError, SessionCapInspection, SessionCapabilityAgreement,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, MAX_EXPR_DEPTH, OptionalClause, ParamVal, evaluate_requirements,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::session_synth::wire_serde::{
    CapExprToml, CapOfferSetWire, CapRequirementsToml, PlatformDeclarationWire,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn arb_catalog_cap() -> impl Strategy<Value = String> {
    (0..CATALOG.len()).prop_map(|idx| CATALOG[idx].to_owned())
}

fn arb_catalog_set(max_len: usize) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_catalog_cap(), 0..=max_len)
}

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        any::<bool>().prop_map(ParamVal::Bool),
        (0i64..10_000).prop_map(ParamVal::Int),
        "[a-z0-9_.-]{1,12}".prop_map(ParamVal::Str),
    ]
}

fn arb_atom_expr() -> impl Strategy<Value = CapExpr> {
    (
        arb_catalog_cap(),
        prop::collection::btree_map("[a-z][a-z0-9_]{1,8}", arb_param_val(), 0..=2),
    )
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params })
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    prop_oneof![
        arb_atom_expr(),
        prop::collection::vec(arb_atom_expr(), 0..=3).prop_map(CapExpr::AllOf),
        prop::collection::vec(arb_atom_expr(), 1..=3).prop_map(CapExpr::AnyOf),
        prop::collection::vec(arb_atom_expr(), 1..=3).prop_map(CapExpr::Prefer),
    ]
}

fn build_kdl_manifest(
    name: &str,
    version: &str,
    kind: &str,
    build_mode: &str,
    hash: &str,
    reqs: &BTreeSet<String>,
    source_url: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("library \"{name}\" version=\"{version}\" {{"));
    lines.push(format!("    kind \"{kind}\""));
    lines.push(format!("    build-mode \"{build_mode}\""));
    lines.push(format!("    hash \"{hash}\""));
    lines.push("    license \"MIT\"".to_owned());
    if let Some(url) = source_url {
        lines.push(format!("    source url=\"{url}\""));
    }
    if !reqs.is_empty() {
        lines.push("    platform {".to_owned());
        for cap in reqs {
            lines.push(format!("        requires \"{cap}\" version=1"));
        }
        lines.push("    }".to_owned());
    }
    lines.push("}".to_owned());
    lines.join("\n")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. `CapExprToml` round-trips arbitrary `CapExpr` trees through JSON
    /// losslessly and fails closed on malformed or unknown-operator nodes.
    #[test]
    fn prop_cap_expr_toml_roundtrip_and_malformed_node_rejection(
        expr in arb_cap_expr(),
        bad_op in "bad_[a-z]{2,8}",
        cap_name in arb_catalog_cap(),
    ) {
        let wire = CapExprToml::from_cap_expr(&expr);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("CapExprToml must serialize to JSON"));
        };
        let Ok(decoded_wire) = serde_json::from_str::<CapExprToml>(&json) else {
            return Err(TestCaseError::fail("CapExprToml must deserialize from JSON"));
        };
        let Ok(roundtripped) = decoded_wire.to_cap_expr() else {
            return Err(TestCaseError::fail("decoded CapExprToml must convert back"));
        };
        prop_assert_eq!(roundtripped, expr);

        // Both cap and op set -> MalformedNode.
        let both = CapExprToml {
            cap: Some(cap_name.clone()),
            params: None,
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(matches!(both.to_cap_expr(), Err(CapExprParseError::MalformedNode(_))), "expected Err(CapExprParseError::MalformedNode)");

        // Neither cap nor op -> MalformedNode.
        let neither = CapExprToml {
            cap: None,
            params: None,
            op: None,
            items: None,
        };
        prop_assert!(matches!(neither.to_cap_expr(), Err(CapExprParseError::MalformedNode(_))), "expected Err(CapExprParseError::MalformedNode)");

        // Atom with items -> MalformedNode.
        let atom_with_items = CapExprToml {
            cap: Some(cap_name),
            params: None,
            op: None,
            items: Some(Vec::new()),
        };
        prop_assert!(matches!(
            atom_with_items.to_cap_expr(),
            Err(CapExprParseError::MalformedNode(_))
        ), "expected Err(CapExprParseError::MalformedNode)");

        // Unknown combinator operator -> UnknownOperator.
        let unknown_op = CapExprToml {
            cap: None,
            params: None,
            op: Some(bad_op.clone()),
            items: Some(Vec::new()),
        };
        prop_assert_eq!(
            unknown_op.to_cap_expr(),
            Err(CapExprParseError::UnknownOperator(bad_op))
        );
    }

    /// 2. `CapExprToml::to_cap_expr` accepts trees up to `MAX_EXPR_DEPTH` and
    /// fails closed with `DepthLimitExceeded` strictly past `MAX_EXPR_DEPTH`.
    #[test]
    fn prop_cap_expr_toml_enforces_max_expr_depth(
        cap_name in arb_catalog_cap(),
        extra_depth in 1usize..=4,
    ) {
        let mut at_limit = CapExprToml {
            cap: Some(cap_name.clone()),
            params: None,
            op: None,
            items: None,
        };
        for _ in 1..MAX_EXPR_DEPTH {
            at_limit = CapExprToml {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(vec![at_limit]),
            };
        }
        prop_assert!(at_limit.to_cap_expr().is_ok());

        let mut over_limit = at_limit;
        for _ in 0..extra_depth {
            over_limit = CapExprToml {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(vec![over_limit]),
            };
        }
        prop_assert!(matches!(
            over_limit.to_cap_expr(),
            Err(CapExprParseError::DepthLimitExceeded { max, .. }) if max == MAX_EXPR_DEPTH
        ), "expected Err(CapExprParseError::DepthLimitExceeded)");
    }

    /// 3. `CapRequirementsToml::empty_v1` validates cleanly and arbitrary v1
    /// requirement documents round-trip losslessly through JSON wire adapters.
    #[test]
    fn prop_cap_requirements_toml_roundtrip_and_empty_v1_valid(
        req_caps in arb_catalog_set(4),
        opt_caps in arb_catalog_set(3),
    ) {
        let Ok(empty_doc) = CapRequirementsToml::empty_v1().to_requirements_doc() else {
            return Err(TestCaseError::fail("empty_v1 must validate cleanly"));
        };
        prop_assert_eq!(empty_doc.schema_version, CAP_EXPR_SCHEMA_VERSION);
        prop_assert!(empty_doc.optional.is_empty());

        let required = CapExpr::AllOf(
            req_caps
                .iter()
                .map(|c| CapExpr::Atom {
                    cap: c.clone(),
                    params: BTreeMap::new(),
                })
                .collect(),
        );
        let optional: Vec<OptionalClause> = opt_caps
            .iter()
            .enumerate()
            .map(|(idx, c)| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::Atom {
                    cap: c.clone(),
                    params: BTreeMap::new(),
                },
                degrade_note: Some(format!("optional {c}")),
            })
            .collect();

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional,
        };
        let wire = CapRequirementsToml::from_requirements_doc(&doc);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("CapRequirementsToml must serialize"));
        };
        let Ok(decoded_wire) = serde_json::from_str::<CapRequirementsToml>(&json) else {
            return Err(TestCaseError::fail("CapRequirementsToml must deserialize"));
        };
        let Ok(roundtripped) = decoded_wire.to_requirements_doc() else {
            return Err(TestCaseError::fail("decoded CapRequirementsToml must validate"));
        };
        prop_assert_eq!(roundtripped, doc);
    }

    /// 4. `PlatformDeclarationWire` and `CapOfferSetWire` round-trip cleanly
    /// through JSON, while malformed `identity_hex` fails closed.
    #[test]
    fn prop_cap_offer_set_wire_and_platform_declaration_wire_roundtrip(
        surface in arb_surface(),
        epoch in 1u64..100_000,
        issued_at in 1u64..10_000_000,
        offer_caps in arb_catalog_set(6),
    ) {
        let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
        let wire = PlatformDeclarationWire::from_declaration(&decl);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("PlatformDeclarationWire must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<PlatformDeclarationWire>(&json) else {
            return Err(TestCaseError::fail("PlatformDeclarationWire must deserialize"));
        };
        let Ok(restored) = decoded.to_declaration() else {
            return Err(TestCaseError::fail("valid PlatformDeclarationWire must convert"));
        };
        prop_assert_eq!(restored, decl);

        let mut bad_hex = wire;
        bad_hex.identity_hex = "zzzz".to_owned();
        prop_assert!(bad_hex.to_declaration().is_err());

        let mut caps_map = BTreeMap::new();
        for cap in offer_caps {
            caps_map.insert(cap, BTreeMap::new());
        }
        let offer_set = CapOfferSet { caps: caps_map };
        let offer_wire = CapOfferSetWire::from_offer_set(&offer_set);
        let Ok(offer_json) = serde_json::to_string(&offer_wire) else {
            return Err(TestCaseError::fail("CapOfferSetWire must serialize"));
        };
        let Ok(decoded_offer) = serde_json::from_str::<CapOfferSetWire>(&offer_json) else {
            return Err(TestCaseError::fail("CapOfferSetWire must deserialize"));
        };
        prop_assert_eq!(decoded_offer.to_offer_set(), offer_set);
    }

    /// 5. Valid KDL `LibraryManifest`s parse cleanly, track purity and structural
    /// purity accurately against `PROVIDER_REGISTRY`, and preserve pinned versions.
    #[test]
    fn prop_library_manifest_parse_pure_and_requirements_agree_with_catalog(
        name in arb_ident(),
        reqs in arb_catalog_set(6),
    ) {
        let kdl = build_kdl_manifest(
            &name,
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:deadbeef",
            &reqs,
            None,
        );
        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            return Err(TestCaseError::fail("valid KDL library manifest must parse"));
        };

        prop_assert_eq!(&manifest.name, &name);
        prop_assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(manifest.build_mode, BuildMode::CompileIn);
        prop_assert_eq!(manifest.is_pure(), reqs.is_empty());
        prop_assert!(!manifest.is_url_library());

        let expected_names: BTreeSet<&str> = reqs.iter().map(String::as_str).collect();
        prop_assert_eq!(manifest.requirement_names(), expected_names);
        for cap in &reqs {
            prop_assert!(manifest.requires(cap));
            prop_assert_eq!(manifest.pinned_version(cap), Some(1));
        }

        let expected_struct_pure = reqs
            .iter()
            .all(|cap| PROVIDER_REGISTRY.purity_for_name(cap).is_pure());
        prop_assert_eq!(
            manifest.is_structurally_pure(&PROVIDER_REGISTRY),
            expected_struct_pure
        );
    }

    /// 6. `LibraryManifest::parse` fails closed on kind/build-mode mismatches,
    /// missing `url-library` source URLs, wildcards, and unknown catalog names.
    #[test]
    fn prop_library_manifest_rejects_kind_build_mode_mismatch_and_wildcards(
        name in arb_ident(),
        unknown_cap in "unknown\\.[a-z]{3,10}",
    ) {
        let mismatch_dll = build_kdl_manifest(
            &name,
            "1.0.0",
            "dll-library",
            "compile-in",
            "blake3:abcd",
            &BTreeSet::new(),
            None,
        );
        prop_assert!(LibraryManifest::parse(&mismatch_dll).is_err());

        let mismatch_src = build_kdl_manifest(
            &name,
            "1.0.0",
            "source-library",
            "dll",
            "blake3:abcd",
            &BTreeSet::new(),
            None,
        );
        prop_assert!(LibraryManifest::parse(&mismatch_src).is_err());

        let url_without_source = build_kdl_manifest(
            &name,
            "1.0.0",
            "url-library",
            "compile-in",
            "blake3:abcd",
            &BTreeSet::new(),
            None,
        );
        prop_assert!(LibraryManifest::parse(&url_without_source).is_err());

        let mut wildcard_set = BTreeSet::new();
        wildcard_set.insert("*".to_owned());
        let wildcard_kdl = build_kdl_manifest(
            &name,
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:abcd",
            &wildcard_set,
            None,
        );
        prop_assert!(LibraryManifest::parse(&wildcard_kdl).is_err());

        let mut unknown_set = BTreeSet::new();
        unknown_set.insert(unknown_cap);
        let unknown_kdl = build_kdl_manifest(
            &name,
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:abcd",
            &unknown_set,
            None,
        );
        prop_assert!(LibraryManifest::parse(&unknown_kdl).is_err());
    }

    /// 7. Cross-module bridge: `LibraryManifest` requirements round-trip through
    /// `CapRequirementsToml` + `CapOfferSetWire`, evaluate cleanly, and yield an
    /// intact `SessionCapabilityAgreement` granting every declared requirement.
    #[test]
    fn prop_library_manifest_requirements_bridge_to_cap_expr_and_agreement(
        lib_name in arb_ident(),
        world_id in arb_ident(),
        surface in arb_surface(),
        reqs in arb_catalog_set(5),
        seq in 0u64..10_000,
    ) {
        let kdl = build_kdl_manifest(
            &lib_name,
            "1.0.0",
            "source-library",
            "compile-in",
            "blake3:0123456789abcdef",
            &reqs,
            None,
        );
        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            return Err(TestCaseError::fail("manifest must parse"));
        };

        let req_wire = CapRequirementsToml {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExprToml {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(
                    manifest
                        .requirements
                        .iter()
                        .map(|r| CapExprToml {
                            cap: Some(r.name.clone()),
                            params: None,
                            op: None,
                            items: None,
                        })
                        .collect(),
                ),
            },
            optional: Vec::new(),
        };
        let Ok(req_doc) = req_wire.to_requirements_doc() else {
            return Err(TestCaseError::fail("requirements doc must validate"));
        };

        let offer_wire = CapOfferSetWire {
            caps: reqs.iter().map(|c| (c.clone(), BTreeMap::new())).collect(),
        };
        let offer_set = offer_wire.to_offer_set();
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer_set,
            client_offers: &offer_set,
            user_denied: &denied,
            release_digest: "blake3:release-v1",
        };
        let outcome = evaluate_requirements(&req_doc, &ctx);

        let Ok(agreement) = SessionCapabilityAgreement::from_outcome(
            world_id,
            "blake3:release-v1",
            surface.canonical_name(),
            &outcome,
            Vec::new(),
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("satisfied outcome must form agreement"));
        };
        prop_assert!(agreement.verify_integrity().is_ok());
        prop_assert_eq!(agreement.agreement_hash, agreement.compute_hash());
        for cap in manifest.requirement_names() {
            prop_assert!(agreement.granted.contains_key(cap));
        }
    }

    /// 8. `SessionCapabilityAgreement` rejects empty/whitespace identifiers and
    /// detects any post-construction tampering in `verify_integrity`.
    #[test]
    fn prop_session_agreement_integrity_detects_tampering_and_empty_fields(
        world_id in arb_ident(),
        release_digest in "blake3:[0-9a-f]{8,16}",
        platform in arb_ident(),
        seq in 0u64..100_000,
    ) {
        let Ok(empty_doc) = CapRequirementsToml::empty_v1().to_requirements_doc() else {
            return Err(TestCaseError::fail("empty_v1 must validate"));
        };
        let empty_offers = CapOfferSet::default();
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &empty_offers,
            client_offers: &empty_offers,
            user_denied: &denied,
            release_digest: &release_digest,
        };
        let outcome = evaluate_requirements(&empty_doc, &ctx);

        let empty_world = SessionCapabilityAgreement::from_outcome(
            "   ",
            &release_digest,
            &platform,
            &outcome,
            Vec::new(),
            None,
            seq,
        );
        prop_assert!(matches!(
            empty_world,
            Err(SessionAgreementError::EmptyField { field: "world_id" })
        ), "expected Err(SessionAgreementError::EmptyField)");

        let Ok(mut agreement) = SessionCapabilityAgreement::from_outcome(
            world_id,
            release_digest,
            platform,
            &outcome,
            Vec::new(),
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("valid agreement must construct"));
        };
        let peer = agreement.clone();
        prop_assert!(agreement.verify_integrity().is_ok());
        prop_assert!(agreement.matches_peer(&peer).is_ok());

        agreement.agreed_at_seq = agreement.agreed_at_seq.wrapping_add(1);
        prop_assert!(agreement.verify_integrity().is_err());
    }

    /// 9. `SessionCapInspection::verify` accepts invocation counts within
    /// `agreement.granted` and fails closed on any ungranted capability.
    #[test]
    fn prop_session_cap_inspection_rejects_ungranted_capability_invocation(
        world_id in arb_ident(),
        granted_caps in arb_catalog_set(4),
        extra_cap in arb_catalog_cap(),
        count in 1u64..1_000,
    ) {
        prop_assume!(!granted_caps.contains(&extra_cap));

        let req_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(
                granted_caps
                    .iter()
                    .map(|c| CapExpr::Atom {
                        cap: c.clone(),
                        params: BTreeMap::new(),
                    })
                    .collect(),
            ),
            optional: Vec::new(),
        };
        let offer_set = CapOfferSet {
            caps: granted_caps
                .iter()
                .map(|c| (c.clone(), BTreeMap::new()))
                .collect(),
        };
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer_set,
            client_offers: &offer_set,
            user_denied: &denied,
            release_digest: "blake3:inspect-v1",
        };
        let outcome = evaluate_requirements(&req_doc, &ctx);
        let Ok(agreement) = SessionCapabilityAgreement::from_outcome(
            world_id,
            "blake3:inspect-v1",
            "web_html",
            &outcome,
            Vec::new(),
            None,
            1,
        ) else {
            return Err(TestCaseError::fail("agreement must construct"));
        };

        let mut counts = BTreeMap::new();
        for cap in &granted_caps {
            counts.insert(cap.clone(), count);
        }
        let valid_inspection = SessionCapInspection {
            agreement: agreement.clone(),
            invocation_counts: counts.clone(),
        };
        prop_assert!(valid_inspection.verify().is_ok());

        counts.insert(extra_cap.clone(), count);
        let invalid_inspection = SessionCapInspection {
            agreement,
            invocation_counts: counts,
        };
        prop_assert_eq!(
            invalid_inspection.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked { cap: extra_cap })
        );
    }

    /// 10. `SessionCapabilityAgreement::from_outcome` canonically sorts and
    /// deduplicates `active_specializations`, producing identical canonical bytes
    /// and `agreement_hash` regardless of input ordering or duplicates.
    #[test]
    fn prop_agreement_hash_dedups_and_sorts_specializations_deterministically(
        world_id in arb_ident(),
        specs in prop::collection::vec(arb_ident(), 0..=6),
        seq in 0u64..10_000,
    ) {
        let Ok(empty_doc) = CapRequirementsToml::empty_v1().to_requirements_doc() else {
            return Err(TestCaseError::fail("empty_v1 must validate"));
        };
        let empty_offers = CapOfferSet::default();
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &empty_offers,
            client_offers: &empty_offers,
            user_denied: &denied,
            release_digest: "blake3:spec-v1",
        };
        let outcome = evaluate_requirements(&empty_doc, &ctx);

        let mut rev_duped = specs.clone();
        rev_duped.reverse();
        rev_duped.extend(specs.iter().cloned());

        let Ok(a) = SessionCapabilityAgreement::from_outcome(
            &world_id,
            "blake3:spec-v1",
            "cli_terminal",
            &outcome,
            specs,
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("agreement A must construct"));
        };
        let Ok(b) = SessionCapabilityAgreement::from_outcome(
            &world_id,
            "blake3:spec-v1",
            "cli_terminal",
            &outcome,
            rev_duped,
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("agreement B must construct"));
        };

        prop_assert_eq!(&a.active_specializations, &b.active_specializations);
        prop_assert_eq!(a.canonical_bytes(), b.canonical_bytes());
        prop_assert_eq!(a.agreement_hash, b.agreement_hash);
        prop_assert_eq!(a.agreement_hash_hex(), b.agreement_hash_hex());
        prop_assert!(a.matches_peer(&b).is_ok());
    }
}
