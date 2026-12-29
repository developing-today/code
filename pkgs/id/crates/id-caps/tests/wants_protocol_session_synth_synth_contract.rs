//! Contract tests pinning `id_caps::session_synth::synth` offer-set
//! intersection, client offer narrowing, deterministic session synthesis
//! verdicts (`Start`, `StartDegraded`, `Refused`), and server/client symmetry
//! verification.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 2. Enforced Limits`) vs
//! `pkgs/id/crates/id-caps/src/session_synth/synth.rs`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause, ParamVal,
};
use id_caps::session_synth::{
    BuiltinSurface, SessionSynthError, SessionSynthRequest, SynthVerdict, WorldPreflightManifest,
    default_surface_identity, intersect_offer_sets, narrow_client_offers, synthesize_session_caps,
    verify_synthesis_symmetry, web_html_platform_declaration,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

fn build_web_html_manifest(
    requirements: &CapRequirementsDoc,
    host_ceiling: &CapOfferSet,
) -> Option<WorldPreflightManifest> {
    let decl = web_html_platform_declaration(
        default_surface_identity(BuiltinSurface::WebHtml),
        1,
        1_700_000_000,
    );
    WorldPreflightManifest::build(
        "world-synth",
        "sha256:abcdef0123456789",
        PurityLevel::L1Pure,
        vec![String::from("web_html")],
        requirements,
        host_ceiling,
        None,
        vec![decl],
        None,
        &PROVIDER_REGISTRY,
    )
    .ok()
}

#[test]
fn intersect_offer_sets_computes_cap_intersection_and_rejects_disallowed_caps() {
    // Current contract (session_synth/synth.rs `intersect_cap_params`):
    // parameter lattices are a closed schema per capability. `Ui` has no
    // parameter schema, so any parameter on it (e.g. `max_bytes`) fails
    // closed with `ParameterIntersection`; `max_bytes` narrowing is defined
    // for the kv/blob family. The shared cap below is therefore `kv.get`.
    let mut a = CapOfferSet::default();
    let mut a_params = BTreeMap::new();
    a_params.insert(String::from("max_bytes"), ParamVal::Int(8192));
    a.caps.insert(String::from("kv.get"), a_params);
    a.caps.insert(String::from("Line"), BTreeMap::new());

    let mut b = CapOfferSet::default();
    let mut b_params = BTreeMap::new();
    b_params.insert(String::from("max_bytes"), ParamVal::Int(2048));
    b.caps.insert(String::from("kv.get"), b_params);
    b.caps.insert(String::from("RocJson"), BTreeMap::new());

    let intersected = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
    assert!(intersected.is_ok());
    if let Ok(set) = intersected {
        assert_eq!(set.caps.len(), 1);
        assert!(set.caps.contains_key("kv.get"));
        assert_eq!(
            set.caps.get("kv.get").and_then(|m| m.get("max_bytes")),
            Some(&ParamVal::Int(2048))
        );
    }

    let mut bad = CapOfferSet::default();
    bad.caps
        .insert(String::from("RegistryProbe"), BTreeMap::new());
    assert!(matches!(
        intersect_offer_sets(&bad, &b, None, &PROVIDER_REGISTRY),
        Err(SessionSynthError::DisallowedCapability { .. })
    ));
}

#[test]
fn narrow_client_offers_narrows_existing_caps_and_rejects_widening() {
    let decl = web_html_platform_declaration(
        default_surface_identity(BuiltinSurface::WebHtml),
        1,
        1_700_000_000,
    );

    // Narrowing an already-offered capability succeeds. `Ui` has no
    // parameter schema under the current closed-lattice contract (see
    // `intersect_cap_params`), so the ceiling carries it parameter-free;
    // a `max_bytes` ceiling on `Ui` would fail closed instead.
    let mut valid_ceiling = CapOfferSet::default();
    valid_ceiling
        .caps
        .insert(String::from("Ui"), BTreeMap::new());

    let narrowed = narrow_client_offers(&decl, Some(&valid_ceiling), &PROVIDER_REGISTRY);
    assert!(narrowed.is_ok());
    if let Ok(set) = narrowed {
        assert_eq!(set.caps.get("Ui"), Some(&BTreeMap::new()));
    }

    // Attempting to inject a capability absent from WebHtml fails closed.
    let mut widening = CapOfferSet::default();
    widening
        .caps
        .insert(String::from("http.fetch"), BTreeMap::new());
    assert_eq!(
        narrow_client_offers(&decl, Some(&widening), &PROVIDER_REGISTRY),
        Err(SessionSynthError::ClientOfferWidening {
            cap: String::from("http.fetch"),
        })
    );
}

#[test]
fn synthesize_session_caps_starts_cleanly_and_satisfies_symmetry() {
    let requirements = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::Atom {
                cap: String::from("Ui"),
                params: BTreeMap::new(),
            },
            CapExpr::Atom {
                cap: String::from("RocJson"),
                params: BTreeMap::new(),
            },
        ]),
        optional: Vec::new(),
    };

    let mut host_ceiling = CapOfferSet::default();
    host_ceiling
        .caps
        .insert(String::from("Ui"), BTreeMap::new());
    host_ceiling
        .caps
        .insert(String::from("RocJson"), BTreeMap::new());
    host_ceiling
        .caps
        .insert(String::from("Line"), BTreeMap::new());

    let manifest_opt = build_web_html_manifest(&requirements, &host_ceiling);
    assert!(manifest_opt.is_some());
    let Some(manifest) = manifest_opt else {
        return;
    };

    let client_platform = web_html_platform_declaration(
        default_surface_identity(BuiltinSurface::WebHtml),
        1,
        1_700_000_000,
    );
    let user_denied = BTreeSet::new();

    let req = SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client_platform,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &user_denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 1,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };

    let server_res = synthesize_session_caps(&req);
    let client_res = synthesize_session_caps(&req);
    assert!(server_res.is_ok());
    assert!(client_res.is_ok());

    if let (Ok(server), Ok(client)) = (server_res, client_res) {
        assert_eq!(server.verdict, SynthVerdict::Start);
        assert!(server.agreement.is_some());
        assert!(server.refusal.is_none());
        assert_eq!(server.granted_purity_level, Some(PurityLevel::L1Pure));
        assert!(server.degraded_clauses.is_empty());
        assert_eq!(server.receipt.receipt_digest.len(), 64);
        assert!(verify_synthesis_symmetry(&server, &client).is_ok());
    }
}

#[test]
fn synthesize_session_caps_degrades_optional_clause_and_refuses_denied_required_cap() {
    let requirements = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::Atom {
            cap: String::from("Ui"),
            params: BTreeMap::new(),
        },
        optional: vec![OptionalClause {
            id: String::from("optional_clipboard"),
            expr: CapExpr::Atom {
                cap: String::from("clipboard.read"),
                params: BTreeMap::new(),
            },
            degrade_note: Some(String::from("clipboard unavailable on zero-WASM HTML")),
        }],
    };

    let mut host_ceiling = CapOfferSet::default();
    host_ceiling
        .caps
        .insert(String::from("Ui"), BTreeMap::new());
    host_ceiling
        .caps
        .insert(String::from("clipboard.read"), BTreeMap::new());

    let manifest_opt = build_web_html_manifest(&requirements, &host_ceiling);
    assert!(manifest_opt.is_some());
    let Some(manifest) = manifest_opt else {
        return;
    };

    let client_platform = web_html_platform_declaration(
        default_surface_identity(BuiltinSurface::WebHtml),
        1,
        1_700_000_000,
    );

    // WebHtml does not offer `clipboard.read`, so synthesis degrades gracefully.
    let empty_denied = BTreeSet::new();
    let degraded_req = SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client_platform,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &empty_denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 1,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };
    let degraded_res = synthesize_session_caps(&degraded_req);
    assert!(degraded_res.is_ok());

    // Denying required `Ui` forces a fail-closed Refused verdict.
    let mut denied_ui = BTreeSet::new();
    denied_ui.insert(String::from("Ui"));
    let refused_req = SessionSynthRequest {
        user_denied: &denied_ui,
        ..degraded_req
    };
    let refused_res = synthesize_session_caps(&refused_req);
    assert!(refused_res.is_ok());

    if let (Ok(degraded), Ok(refused)) = (degraded_res, refused_res) {
        assert_eq!(degraded.verdict, SynthVerdict::StartDegraded);
        assert!(degraded.agreement.is_some());
        assert_eq!(
            degraded.degraded_clauses,
            vec![String::from("optional_clipboard")]
        );

        assert_eq!(refused.verdict, SynthVerdict::Refused);
        assert!(refused.agreement.is_none());
        assert!(refused.refusal.is_some());

        assert!(matches!(
            verify_synthesis_symmetry(&degraded, &refused),
            Err(SessionSynthError::SymmetryMismatch(_))
        ));
    }
}


// ---- fix-forward r11 content-compare union (published/wants-protocol-drift-20261225-180221-session-synth-synth-contract-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn intersect_offer_sets_computes_cap_intersection_and_rejects_disallowed_caps_cc11() {
    let mut a = CapOfferSet::default();
    let mut a_params = BTreeMap::new();
    a_params.insert(String::from("max_bytes"), ParamVal::Int(8192));
    a.caps.insert(String::from("Ui"), a_params);
    a.caps.insert(String::from("Line"), BTreeMap::new());

    let mut b = CapOfferSet::default();
    let mut b_params = BTreeMap::new();
    b_params.insert(String::from("max_bytes"), ParamVal::Int(2048));
    b.caps.insert(String::from("Ui"), b_params);
    b.caps.insert(String::from("RocJson"), BTreeMap::new());

    let intersected = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
    assert!(intersected.is_ok());
    if let Ok(set) = intersected {
        assert_eq!(set.caps.len(), 1);
        assert!(set.caps.contains_key("Ui"));
        assert_eq!(
            set.caps.get("Ui").and_then(|m| m.get("max_bytes")),
            Some(&ParamVal::Int(2048))
        );
    }

    let mut bad = CapOfferSet::default();
    bad.caps.insert(String::from("RegistryProbe"), BTreeMap::new());
    assert!(matches!(
        intersect_offer_sets(&bad, &b, None, &PROVIDER_REGISTRY),
        Err(SessionSynthError::DisallowedCapability { .. })
    ));
}
