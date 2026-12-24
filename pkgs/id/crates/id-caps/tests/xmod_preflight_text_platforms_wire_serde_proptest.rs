#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `preflight_text × session_synth/platforms
//! × session_synth/wire_serde` seam (`Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, ParamVal};
use id_caps::preflight::{
    DeclaredSide, DisagreementKind, ScannedSide, preflight_against_declaration,
};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::session_synth::{
    BuiltinSurface, CapExprToml, CapRequirementsToml, PlatformDeclarationWire,
    all_builtin_surface_declarations, default_surface_identity, platform_aliases_match,
};
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    "[a-z]{2,6}\\.[a-z]{2,8}"
}

proptest! {
    #[test]
    fn builtin_surface_alias_bijection_and_platform_wire_round_trip(
        surface in arb_surface(),
        epoch in 1_u64..100_000,
        issued_at in 1_u64..1_000_000,
    ) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert!(platform_aliases_match(canon, canon));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));

        let id = default_surface_identity(surface);
        let decl = surface.declaration(id, epoch, issued_at);
        let wire = PlatformDeclarationWire::from_declaration(&decl);
        let json = serde_json::to_string(&wire).expect("serialize PlatformDeclarationWire");
        let parsed_wire: PlatformDeclarationWire =
            serde_json::from_str(&json).expect("deserialize PlatformDeclarationWire");
        let round_tripped = parsed_wire
            .to_declaration()
            .expect("valid PlatformDeclarationWire converts back");
        prop_assert_eq!(round_tripped, decl);

        // Corrupted identity_hex is rejected fail-closed.
        let mut bad_wire = wire;
        bad_wire.identity_hex = "not-valid-hex".to_owned();
        prop_assert!(bad_wire.to_declaration().is_err());
    }

    #[test]
    fn cap_expr_toml_and_requirements_wire_round_trip(
        cap_a in arb_cap_name(),
        cap_b in arb_cap_name(),
        limit in 1_i64..10_000,
    ) {
        let mut params = BTreeMap::new();
        params.insert("max_bytes".to_owned(), ParamVal::Int(limit));
        let expr = CapExpr::AllOf(vec![
            CapExpr::Atom {
                cap: cap_a,
                params,
            },
            CapExpr::Atom {
                cap: cap_b,
                params: BTreeMap::new(),
            },
        ]);
        let wire_expr = CapExprToml::from_cap_expr(&expr);
        let back_expr = wire_expr.to_cap_expr().expect("valid CapExprToml round-trips");
        prop_assert_eq!(&back_expr, &expr);

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        let wire_doc = CapRequirementsToml::from_requirements_doc(&doc);
        let json = serde_json::to_string(&wire_doc).expect("serialize CapRequirementsToml");
        let parsed: CapRequirementsToml =
            serde_json::from_str(&json).expect("deserialize CapRequirementsToml");
        let back_doc = parsed
            .to_requirements_doc()
            .expect("valid CapRequirementsToml converts to doc");
        prop_assert_eq!(back_doc, doc);

        // Malformed node specifying both `cap` and `op` is rejected.
        let malformed = CapExprToml {
            cap: Some("clock.read".to_owned()),
            params: None,
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(malformed.to_cap_expr().is_err());
    }

    #[test]
    fn preflight_against_builtin_surface_and_text_renderer_invariants(
        surface in arb_surface(),
        extra_cap in "[a-z]{3,6}\\.[a-z]{3,6}",
        certified in any::<bool>(),
    ) {
        let all_decls = all_builtin_surface_declarations(default_surface_identity(surface), 1, 100);
        prop_assert_eq!(all_decls.len(), BuiltinSurface::ALL.len());

        let decl = surface.declaration(default_surface_identity(surface), 1, 100);
        let missing_cap = format!("unoffered.{extra_cap}");
        let advisory_cap = format!("unused.{extra_cap}");

        let mut declared = DeclaredSide::default();
        declared.capabilities.insert(advisory_cap);

        let mut scanned = ScannedSide {
            capabilities: BTreeSet::new(),
            certified,
        };
        scanned.capabilities.insert(missing_cap.clone());

        let report = preflight_against_declaration(&declared, &scanned, &decl);
        prop_assert!(!report.passes());
        prop_assert!(
            report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScannedExceedsDeclared)
        );
        prop_assert_eq!(
            report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified),
            !certified
        );

        let rendered = render_compatibility(&report);
        prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));

        // Blocking lines must appear before any Advisory line.
        let first_advisory = rendered.find("- Advisory:");
        let last_blocking = rendered
            .lines()
            .enumerate()
            .filter(|(_, line)| line.starts_with("- Capability ") || line.starts_with("- Scan "))
            .map(|(idx, _)| idx)
            .max();
        if let (Some(adv_pos), Some(blk_idx)) = (first_advisory, last_blocking) {
            let adv_idx = rendered[..adv_pos].lines().count();
            prop_assert!(blk_idx < adv_idx);
        }

        // render_refusal escapes control characters and preserves blocked header.
        let mut exceeded = BTreeSet::new();
        exceeded.insert(format!("{missing_cap}\nINJECTED"));
        let refusal = PreflightRefusal {
            world_id: "world-1".to_owned(),
            release_digest: "sha256:abc".to_owned(),
            client_platform: decl.platform,
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: !certified,
            scanned_exceeds_declared: exceeded,
            scanned_not_granted: BTreeSet::new(),
        };
        let refusal_text = render_refusal(&refusal);
        prop_assert!(refusal_text.starts_with("Capability preflight blocked.\n"));
        prop_assert!(!refusal_text.contains("\nINJECTED"));
        prop_assert!(refusal_text.contains("\\nINJECTED"));
    }
}
