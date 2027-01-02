//! Unit and property tests for [`crate::session_synth`] killing mutations
//! `M-S1` through `M-S8` and proving conformance of all 6 built-in surface
//! declarations, canonical CBOR/JSON round-trips, torsion-free Ed25519
//! signing, RFC 9110 `ETag`/`If-None-Match`, and `IDEA-0535`/`IDEA-0536`
//! synthesis symmetry.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value as CborValue, decode_canonical, encode_canonical};
use proptest::prelude::*;

use crate::cap_agreement::{ApprovalDecision, SilentNarrowingPolicy, evaluate_approval_policy};
use crate::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause, ParamVal,
};
use crate::composition_purity::{
    CapabilityProfile, CompositionMode, PinnedPurityEnvelope, SlotCompositionSpec,
    evaluate_workspace_purity,
};
use crate::conformance_kit::run_core_conformance_kit;
use crate::declaration::ProviderIdentity;
use crate::platform_declaration::{PlatformDeclaration, validate_platform_declaration};
use crate::preflight::ScannedSide;
use crate::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind,
    SpecializationManifest, detect_parity_drift,
};
use crate::world_caps::{CATALOG, PROVIDER_REGISTRY, PurityLevel};

use super::*;

fn test_identity(byte: u8) -> ProviderIdentity {
    let sk = SigningKey::from_bytes(&[byte; 32]);
    ProviderIdentity(sk.verifying_key().to_bytes())
}

fn req_atom(cap: &str) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom(cap),
        optional: vec![],
    }
}

fn sample_spec(divergence: DivergenceSeverity) -> SpecializationManifest {
    let (default_eq, affects) = if divergence == DivergenceSeverity::RulesDivergent {
        (EquivalenceMode::PlatformDivergent, true)
    } else {
        (EquivalenceMode::IdenticalRules, false)
    };
    SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: default_eq,
        entries: vec![SpecializationEntry {
            id: "gemini-clean-links".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence,
            summary: "Uses Gemini-native Gemtext layout".to_owned(),
            affects_other_platforms: affects,
            other_platform_behavior: "Standard semantic/1 rendering on other surfaces".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        }],
    }
}

fn base_manifest(
    purity: PurityLevel,
    doc: &CapRequirementsDoc,
    ceiling: &CapOfferSet,
    spec: Option<SpecializationManifest>,
    storage: Option<StorageScopePolicy>,
) -> WorldPreflightManifest {
    WorldPreflightManifest::build(
        "arena",
        "blake3:1111111111111111111111111111111111111111111111111111111111111111",
        purity,
        vec![
            "roc-world".to_owned(),
            "roc-gemini".to_owned(),
            "roc-html".to_owned(),
            "roc-web-wasm".to_owned(),
            "roc-gopher".to_owned(),
            "roc-stdio".to_owned(),
        ],
        doc,
        ceiling,
        spec,
        vec![gemini_surface_platform_declaration(
            default_surface_identity(BuiltinSurface::Gemini),
            1,
            1_700_000_000,
        )],
        storage,
        &PROVIDER_REGISTRY,
    )
    .expect("valid sample manifest")
}

#[test]
fn all_six_builtin_surfaces_pass_validation_and_core_conformance_kit() {
    let identity = test_identity(42);
    let decls = all_builtin_surface_declarations(identity, 1, 1_700_000_000);
    assert_eq!(decls.len(), 11);

    for decl in &decls {
        validate_platform_declaration(decl, None)
            .unwrap_or_else(|e| panic!("surface `{}` failed validation: {e:?}", decl.platform));
        for cap in &decl.offered_capabilities {
            assert!(
                CATALOG.contains(&cap.as_str()),
                "surface `{}` offered non-CATALOG capability `{cap}`",
                decl.platform
            );
            assert_ne!(cap, "client.file.read");
            assert_ne!(cap, "client.notify");
            assert_ne!(cap, "fs.scoped");
        }
        let report = run_core_conformance_kit(decl, &PROVIDER_REGISTRY);
        assert!(
            report.all_passed(),
            "surface `{}` failed conformance kit: {:#?}",
            decl.platform,
            report.results
        );
    }

    let reports =
        verify_all_builtin_surfaces_conformance(identity, 1, 1_700_000_000, &PROVIDER_REGISTRY);
    assert_eq!(reports.len(), 11);
    assert!(
        reports
            .iter()
            .all(crate::conformance_kit::ConformanceReport::all_passed)
    );

    // Verify Gemini and Gopher are strictly L1Pure with zero embed/http/fs/inspect caps.
    for pure_decl in [
        gemini_surface_platform_declaration(identity, 1, 1_700_000_000),
        gopher_platform_declaration(identity, 1, 1_700_000_000),
    ] {
        let caps: BTreeSet<String> = pure_decl.offered_capabilities.iter().cloned().collect();
        let expected: BTreeSet<String> = ["Ui", "Line", "RocJson", "RocText", "layout.self"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(caps, expected);
        let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &caps);
        assert!(profile.is_pure());
    }

    // Verify web_html exact capabilities (no http.fetch, no fs.sandbox.*).
    let html_decl = web_html_platform_declaration(identity, 1, 1_700_000_000);
    assert!(
        html_decl
            .offered_capabilities
            .iter()
            .any(|c| c == "embed.slot")
    );
    assert!(
        html_decl
            .offered_capabilities
            .iter()
            .any(|c| c == "form.present")
    );
    assert!(
        !html_decl
            .offered_capabilities
            .iter()
            .any(|c| c == "http.fetch")
    );
    assert!(
        !html_decl
            .offered_capabilities
            .iter()
            .any(|c| c == "fs.sandbox.write")
    );
}

#[test]
fn builtin_surface_alias_parsing_and_matching_are_exact() {
    for (input, expected) in [
        ("web_html", BuiltinSurface::WebHtml),
        ("roc-html", BuiltinSurface::WebHtml),
        ("web_wasm", BuiltinSurface::WebWasm),
        ("roc-web-wasm", BuiltinSurface::WebWasm),
        ("cli_terminal", BuiltinSurface::CliTerminal),
        ("roc-stdio", BuiltinSurface::CliTerminal),
        ("roc-ssh", BuiltinSurface::CliTerminal),
        ("roc-telnet", BuiltinSurface::CliTerminal),
        ("gemini", BuiltinSurface::Gemini),
        ("roc-gemini", BuiltinSurface::Gemini),
        ("gopher", BuiltinSurface::Gopher),
        ("roc-gopher", BuiltinSurface::Gopher),
        ("world_session", BuiltinSurface::WorldSession),
        ("roc-world", BuiltinSurface::WorldSession),
        ("native_desktop", BuiltinSurface::NativeDesktop),
        ("id-native-shell", BuiltinSurface::NativeDesktop),
    ] {
        assert_eq!(BuiltinSurface::parse(input), Some(expected), "{input}");
    }
    assert_eq!(BuiltinSurface::parse("unknown-surface"), None);
    assert!(platform_aliases_match("gemini", "roc-gemini"));
    assert!(platform_aliases_match("roc-gemini", "gemini"));
    assert!(platform_aliases_match("world_session", "roc-world"));
    assert!(platform_aliases_match("cli_terminal", "roc-stdio"));
    assert!(platform_aliases_match("native_desktop", "id-native-shell"));
    assert!(platform_aliases_match("id-native-shell", "native_desktop"));
    assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
    assert!(!platform_aliases_match("gemini", "gopher"));
}

#[test]
fn presenter_and_shell_declarations_match_honest_runtime_capabilities() {
    let identity = test_identity(77);

    let bevy = BuiltinSurface::Bevy.declaration(identity, 1, 1_700_000_000);
    assert_eq!(bevy.offered_capabilities, vec!["Screen", "Key", "AudioOut"]);

    let hw = BuiltinSurface::HwShell.declaration(identity, 1, 1_700_000_000);
    assert_eq!(
        hw.offered_capabilities,
        vec!["form.present", "form.result", "world.info"]
    );

    let godot = BuiltinSurface::Godot.declaration(identity, 1, 1_700_000_000);
    assert_eq!(
        godot.offered_capabilities,
        vec!["Screen", "Key", "Ui", "Line", "RocText"]
    );

    let desktop = BuiltinSurface::NativeDesktop.declaration(identity, 1, 1_700_000_000);
    assert_eq!(desktop.platform, "native_desktop");
    assert_eq!(
        desktop.offered_capabilities,
        vec![
            "Screen",
            "Key",
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "form.present",
            "form.result",
        ]
    );
}

#[test]
fn canonical_cbor_and_json_roundtrip_and_zero_seed_keys() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::atom("Ui"),
            CapExpr::atom_with_params(
                "time.tick",
                BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(250))]),
            ),
        ]),
        optional: vec![OptionalClause {
            id: "chat-history".to_owned(),
            expr: CapExpr::atom("chat.history"),
            degrade_note: Some("Chat history unavailable on this surface".to_owned()),
        }],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "time.tick", "chat.history"]).with_param(
        "time.tick",
        "min_interval_ms",
        ParamVal::Int(100),
    );
    let storage = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        Some(1024 * 1024),
        Some(64),
    );
    let mut manifest = base_manifest(
        PurityLevel::L4GraphContained,
        &doc,
        &ceiling,
        Some(sample_spec(DivergenceSeverity::CosmeticOnly)),
        Some(storage),
    );
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    manifest.sign(&sk).unwrap();

    let cbor = manifest.to_canonical_cbor().unwrap();
    let from_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(from_cbor, manifest);

    let json = manifest.to_canonical_json().unwrap();
    assert!(
        !json.contains("\"seed\""),
        "manifest JSON must never carry a seed key"
    );
    let from_json = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(from_json, manifest);
    assert_eq!(from_json.to_canonical_json().unwrap(), json);
}

#[test]
fn m_s2_spoofed_highest_divergence_is_rejected_fail_closed() {
    let doc = req_atom("Ui");
    let ceiling = CapOfferSet::from_names(["Ui"]);
    let mut manifest = base_manifest(
        PurityLevel::L1Pure,
        &doc,
        &ceiling,
        Some(sample_spec(DivergenceSeverity::RulesDivergent)),
        None,
    );
    assert_eq!(
        manifest.highest_divergence,
        DivergenceSeverity::RulesDivergent
    );

    // Spoof highest_divergence to CosmeticOnly AND even recompute digest so ONLY
    // the anti-spoofing check catches it!
    manifest.highest_divergence = DivergenceSeverity::CosmeticOnly;
    let forged_digest = manifest.recompute_digest().unwrap();
    manifest.manifest_digest = hex_encode(&forged_digest);

    let err = manifest.validate(&PROVIDER_REGISTRY).unwrap_err();
    assert!(
        matches!(
            err,
            PreflightManifestError::HighestDivergenceMismatch {
                claimed: DivergenceSeverity::CosmeticOnly,
                expected: DivergenceSeverity::RulesDivergent,
            }
        ),
        "unexpected error: {err:?}"
    );
}

#[test]
fn m_s3_single_bit_manifest_digest_tamper_fails_cbor_and_json_decode() {
    let doc = req_atom("Ui");
    let ceiling = CapOfferSet::from_names(["Ui"]);
    let mut manifest = base_manifest(PurityLevel::L1Pure, &doc, &ceiling, None, None);

    // Flip 1 bit in manifest_digest
    let mut raw = manifest.manifest_digest_bytes().unwrap();
    raw[0] ^= 0x01;
    manifest.manifest_digest = hex_encode(&raw);

    assert!(matches!(
        manifest.verify_digest(),
        Err(PreflightManifestError::DigestMismatch { .. })
    ));
    let json = manifest.to_canonical_json().unwrap();
    assert!(matches!(
        WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::DigestMismatch { .. })
    ));
    let cbor = manifest.to_canonical_cbor().unwrap();
    assert!(matches!(
        WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::DigestMismatch { .. })
    ));
}

#[test]
fn m_s4_weak_small_order_key_and_bad_signature_are_rejected() {
    let doc = req_atom("Ui");
    let ceiling = CapOfferSet::from_names(["Ui"]);
    let mut manifest = base_manifest(PurityLevel::L1Pure, &doc, &ceiling, None, None);
    let sk = SigningKey::from_bytes(&[9u8; 32]);
    manifest.sign(&sk).unwrap();
    assert!(manifest.verify_signature().is_ok());

    // Tamper signature byte
    let mut bad_sig_manifest = manifest.clone();
    let sig = bad_sig_manifest.signature.as_mut().unwrap();
    let mut sig_bytes = hex_decode_64(&sig.signature_hex, "sig").unwrap();
    sig_bytes[10] ^= 0x80;
    sig.signature_hex = hex_encode(&sig_bytes);
    assert!(matches!(
        bad_sig_manifest.verify_signature(),
        Err(PreflightManifestError::InvalidSignature(_))
    ));
    assert!(bad_sig_manifest.validate(&PROVIDER_REGISTRY).is_err());

    // Weak / small-order Ed25519 identity point (0x01 followed by 31 zero bytes)
    let mut weak_pk_manifest = manifest;
    let mut weak_pk = [0u8; 32];
    weak_pk[0] = 1;
    weak_pk_manifest.signature.as_mut().unwrap().signer_pk_hex = hex_encode(&weak_pk);
    assert!(matches!(
        weak_pk_manifest.verify_signature(),
        Err(PreflightManifestError::WeakOrInvalidPublicKey(_))
    ));
    assert!(weak_pk_manifest.validate(&PROVIDER_REGISTRY).is_err());
}

#[test]
fn m_s1_intersect_offer_sets_narrows_time_tick_with_max_and_http_allow_fail_closed() {
    let a = CapOfferSet::new()
        .with_param("time.tick", "min_interval_ms", ParamVal::Int(100))
        .with_param("time.tick", "max_timers", ParamVal::Int(8))
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec![
                "api.example.com".to_owned(),
                "cdn.example.com".to_owned(),
            ]),
        )
        .with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["GET".to_owned(), "POST".to_owned()]),
        )
        .with_param("http.fetch", "max_bytes", ParamVal::Int(4096))
        .with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        )
        .with_param("fs.sandbox.write", "mode", ParamVal::Str("rw".to_owned()));

    let b = CapOfferSet::new()
        .with_param("time.tick", "min_interval_ms", ParamVal::Int(500))
        .with_param("time.tick", "max_timers", ParamVal::Int(2))
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec![
                "cdn.example.com".to_owned(),
                "other.example.com".to_owned(),
            ]),
        )
        .with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["GET".to_owned(), "HEAD".to_owned()]),
        )
        .with_param("http.fetch", "max_bytes", ParamVal::Int(1024))
        .with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-world".to_owned()),
        )
        .with_param("fs.sandbox.write", "mode", ParamVal::Str("ro".to_owned()));

    let storage_ov = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        Some(512),
        Some(4),
    );
    let inter = intersect_offer_sets(&a, &b, Some(&storage_ov), &PROVIDER_REGISTRY).unwrap();

    // M-S1: min_interval_ms MUST be max(100, 500) = 500 (never 100!)
    assert_eq!(
        inter
            .params_for("time.tick")
            .unwrap()
            .get("min_interval_ms"),
        Some(&ParamVal::Int(500))
    );
    assert_eq!(
        inter.params_for("time.tick").unwrap().get("max_timers"),
        Some(&ParamVal::Int(2))
    );
    assert_eq!(
        inter.params_for("http.fetch").unwrap().get("allow"),
        Some(&ParamVal::StrList(vec!["cdn.example.com".to_owned()]))
    );
    assert_eq!(
        inter.params_for("http.fetch").unwrap().get("methods"),
        Some(&ParamVal::StrList(vec!["GET".to_owned()]))
    );
    assert_eq!(
        inter.params_for("http.fetch").unwrap().get("max_bytes"),
        Some(&ParamVal::Int(1024))
    );
    assert_eq!(
        inter.params_for("fs.sandbox.write").unwrap().get("scope"),
        Some(&ParamVal::Str("per-world-user".to_owned()))
    );
    assert_eq!(
        inter.params_for("fs.sandbox.write").unwrap().get("mode"),
        Some(&ParamVal::Str("ro".to_owned()))
    );
    assert_eq!(
        inter
            .params_for("fs.sandbox.write")
            .unwrap()
            .get("max_bytes"),
        Some(&ParamVal::Int(512))
    );

    // Disjoint http.fetch allowlists fail closed
    let disjoint = CapOfferSet::new().with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["unlisted.example.org".to_owned()]),
    );
    assert!(matches!(
        intersect_offer_sets(&a, &disjoint, None, &PROVIDER_REGISTRY),
        Err(SessionSynthError::ParameterIntersection { ref cap, ref param, .. })
            if cap == "http.fetch" && param == "allow"
    ));

    // One side omitting `allow` fails closed
    let omitted = CapOfferSet::from_names(["http.fetch"]);
    assert!(matches!(
        intersect_offer_sets(&a, &omitted, None, &PROVIDER_REGISTRY),
        Err(SessionSynthError::ParameterIntersection { ref cap, ref param, .. })
            if cap == "http.fetch" && param == "allow"
    ));
}

#[test]
fn m_s5_client_param_ceilings_cannot_widen_unoffered_capabilities() {
    let gemini = gemini_surface_platform_declaration(test_identity(1), 1, 1_700_000_000);
    let widening = CapOfferSet::new().with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com".to_owned()]),
    );
    let err = narrow_client_offers(&gemini, Some(&widening), &PROVIDER_REGISTRY).unwrap_err();
    assert_eq!(
        err,
        SessionSynthError::ClientOfferWidening {
            cap: "http.fetch".to_owned()
        }
    );
}

#[test]
fn m_s6_under_declared_manifest_purity_refuses_synthesis() {
    let doc = req_atom("time.now");
    let ceiling = CapOfferSet::from_names(["time.now"]);
    // Manifest falsely claims L1Pure even though `time.now` requires L3JournalPure!
    let manifest = base_manifest(PurityLevel::L1Pure, &doc, &ceiling, None, None);
    let client = cli_terminal_platform_declaration(test_identity(2), 1, 1_700_000_000);
    let denied = BTreeSet::new();

    let err = synthesize_session_caps(&SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 1,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    })
    .unwrap_err();

    assert!(
        matches!(
            err,
            SessionSynthError::PurityCeilingExceeded {
                declared: PurityLevel::L1Pure,
                derived,
            } if derived > PurityLevel::L1Pure
        ),
        "expected PurityCeilingExceeded, got {err:?}"
    );
}

#[test]
fn m_s7_compound_exfiltration_warning_and_client_server_symmetry() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::atom_with_params(
                "fs.sandbox.read",
                BTreeMap::from([
                    ("scope".to_owned(), ParamVal::Str("per-user".to_owned())),
                    ("mode".to_owned(), ParamVal::Str("ro".to_owned())),
                ]),
            ),
            CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([(
                    "allow".to_owned(),
                    ParamVal::StrList(vec!["api.example.com".to_owned()]),
                )]),
            ),
        ]),
        optional: vec![OptionalClause {
            id: "extra-clipboard".to_owned(),
            expr: CapExpr::atom("clipboard.read"),
            degrade_note: Some("Clipboard copy disabled".to_owned()),
        }],
    };
    let ceiling = CapOfferSet::new()
        .with_param(
            "fs.sandbox.read",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        )
        .with_param("fs.sandbox.read", "mode", ParamVal::Str("ro".to_owned()))
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["api.example.com".to_owned()]),
        );
    let manifest = base_manifest(PurityLevel::UnscopedImpure, &doc, &ceiling, None, None);
    let client = cli_terminal_platform_declaration(test_identity(3), 1, 1_700_000_000);
    let client_ceilings = CapOfferSet::new()
        .with_param(
            "fs.sandbox.read",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        )
        .with_param("fs.sandbox.read", "mode", ParamVal::Str("ro".to_owned()))
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["api.example.com".to_owned()]),
        );
    let denied = BTreeSet::new();

    let req = SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client,
        operator_ceiling: None,
        client_param_ceilings: Some(&client_ceilings),
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 42,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };

    let server_out = synthesize_session_caps(&req).unwrap();
    let client_out = synthesize_session_caps(&req).unwrap();
    verify_synthesis_symmetry(&server_out, &client_out).unwrap();

    assert_eq!(server_out.verdict, SynthVerdict::StartDegraded);
    assert_eq!(
        server_out.degraded_clauses,
        vec!["extra-clipboard".to_owned()]
    );
    assert!(
        server_out
            .compound_warnings
            .iter()
            .any(|w| w == COMPOUND_EXFIL_USER_FS_PLUS_HTTP),
        "missing compound exfiltration warning: {:?}",
        server_out.compound_warnings
    );
    assert!(
        server_out
            .storage_disclosures
            .iter()
            .any(|d| d.contains("per-user")),
        "missing per-user storage disclosure: {:?}",
        server_out.storage_disclosures
    );

    // Narrowing storage scope override down to per-world-user suppresses the per-user warning
    // (while failing the per-user request fail-closed!).
    let narrow_req = SessionSynthRequest {
        storage_scope_override: Some(StorageScopePolicy::new(
            StorageScopeKind::PerWorldUser,
            StorageAccessMode::Ro,
            None,
            None,
        )),
        ..req
    };
    let refused_out = synthesize_session_caps(&narrow_req).unwrap();
    assert_eq!(refused_out.verdict, SynthVerdict::Refused);
    assert!(refused_out.refusal.is_some());
    assert_ne!(refused_out.refusal.as_ref().unwrap().remediations.len(), 0);
}

#[test]
fn m_s8_if_none_match_matrix_handles_strong_weak_lists_and_rejects_unquoted() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    let manifest = base_manifest(PurityLevel::L1Pure, &doc, &CapOfferSet::new(), None, None);
    let hex = manifest.manifest_digest_hex();
    let strong = manifest.etag();
    assert_eq!(strong, format!("\"{hex}\""));

    assert!(manifest.matches_if_none_match("*"));
    assert!(manifest.matches_if_none_match(&strong));
    assert!(manifest.matches_if_none_match(&format!("W/{strong}")));
    assert!(manifest.matches_if_none_match(&format!("\"deadbeef\", W/{strong}, \"0000\"")));
    assert!(manifest.matches_if_none_match(&format!("  {strong}  ")));

    // Unquoted hex, lowercase w/, wrong digest, empty MUST NOT match
    assert!(!manifest.matches_if_none_match(hex));
    assert!(!manifest.matches_if_none_match(&format!("w/{strong}")));
    let mut flipped = manifest.manifest_digest_bytes().unwrap();
    flipped[31] ^= 0x01;
    assert!(!manifest.matches_if_none_match(&format!("\"{}\"", hex_encode(&flipped))));
    assert!(!manifest.matches_if_none_match(""));
}

#[test]
fn pass2_approval_policy_purity_gate_and_parity_drift_wire_into_requires_consent() {
    let doc_narrow = req_atom("Ui");
    let doc_wide = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom("Ui"), CapExpr::atom("chat.say")]),
        optional: vec![],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "chat.say"]);
    let m_narrow = base_manifest(
        PurityLevel::L4GraphContained,
        &doc_narrow,
        &ceiling,
        Some(sample_spec(DivergenceSeverity::CosmeticOnly)),
        None,
    );
    let m_wide = base_manifest(
        PurityLevel::L4GraphContained,
        &doc_wide,
        &ceiling,
        Some(sample_spec(DivergenceSeverity::CosmeticOnly)),
        None,
    );
    let client = cli_terminal_platform_declaration(test_identity(5), 2, 1_700_000_010);
    let denied = BTreeSet::new();

    let mk_req = |agreed_at_seq| SessionSynthRequest {
        manifest: &m_narrow,
        client_platform: &client,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };

    // Baseline narrow agreement
    let base_out = synthesize_session_caps(&mk_req(1)).unwrap();
    assert_eq!(base_out.verdict, SynthVerdict::Start);
    let base_ag = base_out.agreement.unwrap();

    // Widening against baseline triggers RequiresConsent
    let wide_out = synthesize_session_caps(&SessionSynthRequest {
        manifest: &m_wide,
        previous_agreement: Some(&base_ag),
        ..mk_req(2)
    })
    .unwrap();
    assert_eq!(wide_out.verdict, SynthVerdict::RequiresConsent);
    assert!(matches!(
        wide_out.approval_decision,
        Some(ApprovalDecisionWire::RequireExplicitConsent { .. })
    ));

    // Narrowing back from wide -> narrow auto-approves silently with must_rebaseline = true
    let wide_ag = wide_out.agreement.unwrap();
    let re_narrow = synthesize_session_caps(&SessionSynthRequest {
        previous_agreement: Some(&wide_ag),
        ..mk_req(3)
    })
    .unwrap();
    assert_eq!(re_narrow.verdict, SynthVerdict::Start);
    assert!(matches!(
        re_narrow.approval_decision,
        Some(ApprovalDecisionWire::AutoApproveSilentNarrowing {
            must_rebaseline: true,
            ..
        })
    ));

    // Workspace purity regression triggers RequiresConsent
    let pure_host = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["layout.self".to_owned()]),
    );
    let baseline_slot = SlotCompositionSpec {
        slot_id: "main".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: pure_host.clone(),
        shared_writable_channels: BTreeSet::new(),
    };
    let pinned = PinnedPurityEnvelope::from_workspace(
        &evaluate_workspace_purity(&pure_host, &[baseline_slot], &PROVIDER_REGISTRY),
        false,
    );
    let regressed_slot = SlotCompositionSpec {
        slot_id: "main".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["http.fetch".to_owned()]),
        ),
        shared_writable_channels: BTreeSet::new(),
    };
    let purity_out = synthesize_session_caps(&SessionSynthRequest {
        workspace_purity: Some(WorkspacePurityCheckInput {
            pinned: &pinned,
            host_profile: &pure_host,
            candidate_slots: &[regressed_slot],
        }),
        ..mk_req(4)
    })
    .unwrap();
    assert_eq!(purity_out.verdict, SynthVerdict::RequiresConsent);
    assert!(!purity_out.purity_gate.as_ref().unwrap().passed);

    // Epoch regression in parity snapshot triggers Blocking parity drift -> RequiresConsent
    let higher_epoch_decl = PlatformDeclaration {
        epoch: 10,
        ..client.clone()
    };
    let prev_snap = PlatformParitySnapshot::capture(
        m_narrow.specializations.as_ref().unwrap(),
        &higher_epoch_decl,
    );
    let drift_out = synthesize_session_caps(&SessionSynthRequest {
        previous_parity_snapshot: Some(&prev_snap),
        ..mk_req(5)
    })
    .unwrap();
    assert_eq!(drift_out.verdict, SynthVerdict::RequiresConsent);
    assert!(
        drift_out
            .parity_drift
            .as_ref()
            .unwrap()
            .requires_blocking_action()
    );

    // Verify uncertified scan fails closed
    let uncertified = ScannedSide {
        capabilities: BTreeSet::from(["Ui".to_owned()]),
        certified: false,
    };
    let uncert_out = synthesize_session_caps(&SessionSynthRequest {
        scanned: Some(&uncertified),
        ..mk_req(6)
    })
    .unwrap();
    assert_eq!(uncert_out.verdict, SynthVerdict::Refused);
    assert!(uncert_out.refusal.as_ref().unwrap().scanned_uncertified);
}

#[test]
fn parity_card_bridges_gemini_and_roc_gemini_aliases() {
    let doc = req_atom("Ui");
    let ceiling = CapOfferSet::from_names(["Ui"]);
    let manifest = base_manifest(
        PurityLevel::L1Pure,
        &doc,
        &ceiling,
        Some(sample_spec(DivergenceSeverity::ErgonomicEnhanced)),
        None,
    );
    let offered = BTreeSet::from(["Ui".to_owned()]);
    let card_gemini = manifest.render_parity_card("gemini", &offered);
    let card_roc_gemini = manifest.render_parity_card("roc-gemini", &offered);
    assert!(card_gemini.contains("active here: gemini-clean-links"));
    assert!(card_roc_gemini.contains("active here: gemini-clean-links"));
    assert!(card_gemini.contains("ergonomic-enhanced"));
}

proptest! {
    #[test]
    fn prop_time_tick_intersection_is_commutative_and_never_widens(
        a_ms in 1i64..100_000,
        b_ms in 1i64..100_000,
        a_timers in 0i64..1_000,
        b_timers in 0i64..1_000,
    ) {
        let sa = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(a_ms))
            .with_param("time.tick", "max_timers", ParamVal::Int(a_timers));
        let sb = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(b_ms))
            .with_param("time.tick", "max_timers", ParamVal::Int(b_timers));
        let ab = intersect_offer_sets(&sa, &sb, None, &PROVIDER_REGISTRY).unwrap();
        let ba = intersect_offer_sets(&sb, &sa, None, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(&ab, &ba);
        let tick = ab.params_for("time.tick").unwrap();
        prop_assert_eq!(tick.get("min_interval_ms"), Some(&ParamVal::Int(a_ms.max(b_ms))));
        prop_assert_eq!(tick.get("max_timers"), Some(&ParamVal::Int(a_timers.min(b_timers))));
    }

    #[test]
    fn prop_storage_scope_partition_digest_separates_worlds_and_users(
        w1 in "[a-z0-9_-]{1,16}",
        w2 in "[a-z0-9_-]{1,16}",
        u1 in any::<[u8; 32]>(),
        u2 in any::<[u8; 32]>(),
    ) {
        let pwu = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, StorageAccessMode::Rw, None, None);
        let pw = StorageScopePolicy::new(StorageScopeKind::PerWorld, StorageAccessMode::Rw, None, None);
        let pu = StorageScopePolicy::new(StorageScopeKind::PerUser, StorageAccessMode::Rw, None, None);

        // PerWorldUser separates distinct worlds or distinct users
        if w1 != w2 || u1 != u2 {
            prop_assert_ne!(pwu.partition_digest(&w1, &u1), pwu.partition_digest(&w2, &u2));
        }
        // PerWorld ignores user_pk for the same world
        prop_assert_eq!(pw.partition_digest(&w1, &u1), pw.partition_digest(&w1, &u2));
        // PerUser ignores world_id for the same user
        prop_assert_eq!(pu.partition_digest(&w1, &u1), pu.partition_digest(&w2, &u1));
        // Distinct scopes never collide even on identical (world, user)
        prop_assert_ne!(pwu.partition_digest(&w1, &u1), pw.partition_digest(&w1, &u1));
        prop_assert_ne!(pwu.partition_digest(&w1, &u1), pu.partition_digest(&w1, &u1));
    }

    #[test]
    fn prop_manifest_cbor_and_json_roundtrip_preserves_digest(
        world_id in "[a-z][a-z0-9_-]{1,20}",
        min_ms in 10i64..5_000,
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom_with_params(
                "time.tick",
                BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(min_ms))]),
            ),
            optional: vec![],
        };
        let ceiling = CapOfferSet::new()
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(10));
        let manifest = WorldPreflightManifest::build(
            world_id,
            "blake3:2222222222222222222222222222222222222222222222222222222222222222",
            PurityLevel::L3JournalPure,
            vec!["roc-world".to_owned()],
            &doc,
            &ceiling,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        ).unwrap();
        let cbor = manifest.to_canonical_cbor().unwrap();
        let json = manifest.to_canonical_json().unwrap();
        let dec_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY).unwrap();
        let dec_json = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(dec_cbor.manifest_digest_hex(), manifest.manifest_digest_hex());
        prop_assert_eq!(dec_json.manifest_digest_hex(), manifest.manifest_digest_hex());
    }
}

fn synth_default(
    manifest: &WorldPreflightManifest,
    client_platform: &PlatformDeclaration,
    previous_parity_snapshot: Option<&PlatformParitySnapshot>,
) -> SessionSynthOutcome {
    let denied = BTreeSet::new();
    synthesize_session_caps(&SessionSynthRequest {
        manifest,
        client_platform,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 1,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot,
        registry: &PROVIDER_REGISTRY,
    })
    .unwrap()
}

fn spec_entry(id: &str, platform: &str, caps: &[&str]) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind: SpecializationKind::TerminalKeybindings,
        divergence: DivergenceSeverity::ErgonomicEnhanced,
        summary: "Platform enhancement".to_owned(),
        affects_other_platforms: false,
        other_platform_behavior: "Standard view on other surfaces".to_owned(),
        requires_capabilities: caps.iter().map(|c| (*c).to_owned()).collect(),
        params: BTreeMap::new(),
    }
}

#[test]
fn m_s10_m_s11_m_s12_intersect_offer_sets_methods_disjoint_and_unmasked_fs_lattice() {
    // M-S10: http.fetch with same allowlist and disjoint methods must fail closed
    let post_only = CapOfferSet::new()
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["api.example.com".to_owned()]),
        )
        .with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["POST".to_owned()]),
        );
    let get_only = CapOfferSet::new()
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["api.example.com".to_owned()]),
        )
        .with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["GET".to_owned()]),
        );
    let default_get_head = CapOfferSet::new().with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com".to_owned()]),
    );

    for rhs in [&get_only, &default_get_head] {
        let err = intersect_offer_sets(&post_only, rhs, None, &PROVIDER_REGISTRY).unwrap_err();
        assert!(
            matches!(
                err,
                SessionSynthError::ParameterIntersection {
                    ref cap,
                    ref param,
                    ..
                } if cap == "http.fetch" && param == "methods"
            ),
            "expected http.fetch.methods error, got {err:?}"
        );
    }

    // M-S11 & M-S12: unmasked fs.sandbox.write lattice meet with storage_scope_override = None
    // (must use fs.sandbox.write, NOT fs.sandbox.read, so BUG-SYNTH-3 clamping does not mask M-S12)
    let wide_fs = CapOfferSet::new()
        .with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        )
        .with_param("fs.sandbox.write", "mode", ParamVal::Str("rw".to_owned()));
    let narrow_fs = CapOfferSet::new()
        .with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-world".to_owned()),
        )
        .with_param("fs.sandbox.write", "mode", ParamVal::Str("ro".to_owned()));

    let inter_ab = intersect_offer_sets(&wide_fs, &narrow_fs, None, &PROVIDER_REGISTRY).unwrap();
    let inter_ba = intersect_offer_sets(&narrow_fs, &wide_fs, None, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(inter_ab, inter_ba);
    let params = inter_ab.params_for("fs.sandbox.write").unwrap();
    assert_eq!(
        params.get("scope"),
        Some(&ParamVal::Str("per-world".to_owned()))
    );
    assert_eq!(params.get("mode"), Some(&ParamVal::Str("ro".to_owned())));

    // Disallowed capability names in offer sets fail closed
    let good_set = CapOfferSet::from_names(["Ui"]);
    for bad_cap in ["*", "<unknown>", "RegistryProbe", "evil.unregistered"] {
        let bad_set = CapOfferSet::from_names([bad_cap]);
        for err in [
            intersect_offer_sets(&bad_set, &good_set, None, &PROVIDER_REGISTRY).unwrap_err(),
            intersect_offer_sets(&good_set, &bad_set, None, &PROVIDER_REGISTRY).unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    SessionSynthError::DisallowedCapability { ref capability, .. }
                        if capability == bad_cap
                ),
                "expected DisallowedCapability for `{bad_cap}`, got {err:?}"
            );
        }
    }
}

#[test]
fn m_s13_m_s14_cbor_and_json_enforce_size_bound_and_reject_unknown_keys() {
    // M-S13: oversized CBOR and JSON payloads fail closed with PayloadTooLarge
    let oversized_cbor = vec![0xa0u8; MAX_PREFLIGHT_MANIFEST_BYTES + 1];
    assert!(matches!(
        WorldPreflightManifest::from_canonical_cbor(&oversized_cbor, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::PayloadTooLarge {
            bytes,
            max: MAX_PREFLIGHT_MANIFEST_BYTES
        }) if bytes == MAX_PREFLIGHT_MANIFEST_BYTES + 1
    ));

    let oversized_json = " ".repeat(MAX_PREFLIGHT_MANIFEST_BYTES + 1);
    assert!(matches!(
        WorldPreflightManifest::from_canonical_json(&oversized_json, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::PayloadTooLarge {
            bytes,
            max: MAX_PREFLIGHT_MANIFEST_BYTES
        }) if bytes == MAX_PREFLIGHT_MANIFEST_BYTES + 1
    ));

    // M-S14: unknown CBOR map key ("seed") fails closed even with valid body & manifest_digest
    let doc = req_atom("Ui");
    let manifest = base_manifest(
        PurityLevel::L1Pure,
        &doc,
        &CapOfferSet::from_names(["Ui"]),
        None,
        None,
    );
    let CborValue::Map(mut entries) =
        decode_canonical(&manifest.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected canonical CBOR map");
    };
    entries.push((CborValue::Text("seed".to_owned()), CborValue::UInt(42)));
    let tampered_cbor = encode_canonical(&CborValue::Map(entries)).unwrap();
    let err = WorldPreflightManifest::from_canonical_cbor(&tampered_cbor, &PROVIDER_REGISTRY)
        .unwrap_err();
    assert!(
        matches!(
            err,
            PreflightManifestError::InvalidField {
                field: "manifest",
                ref detail
            } if detail.contains("unknown field `seed`")
        ),
        "expected unknown field `seed` CBOR rejection, got {err:?}"
    );

    let mut json_val: serde_json::Value =
        serde_json::from_str(&manifest.to_canonical_json().unwrap()).unwrap();
    json_val
        .as_object_mut()
        .unwrap()
        .insert("seed".to_owned(), serde_json::json!(1));
    assert!(
        WorldPreflightManifest::from_canonical_json(
            &serde_json::to_string(&json_val).unwrap(),
            &PROVIDER_REGISTRY,
        )
        .is_err()
    );
}

#[test]
fn m_s15_verify_synthesis_symmetry_rejects_receipt_digest_tamper() {
    let doc = req_atom("Ui");
    let manifest = base_manifest(
        PurityLevel::L1Pure,
        &doc,
        &CapOfferSet::from_names(["Ui"]),
        None,
        None,
    );
    let client = cli_terminal_platform_declaration(test_identity(15), 1, 100);
    let server_out = synth_default(&manifest, &client, None);
    assert!(verify_synthesis_symmetry(&server_out, &server_out).is_ok());

    let mut client_out = server_out.clone();
    let mut dig = hex_decode_32(&client_out.receipt.receipt_digest, "receipt_digest").unwrap();
    dig[0] ^= 0x01;
    client_out.receipt.receipt_digest = hex_encode(&dig);

    let err = verify_synthesis_symmetry(&server_out, &client_out).unwrap_err();
    assert!(
        matches!(err, SessionSynthError::SymmetryMismatch(ref msg) if msg.contains("receipt_digest diverged")),
        "expected receipt_digest diverged error, got {err:?}"
    );
}

#[test]
fn m_s19_m_s21_m_s22_manifest_validates_control_chars_summary_and_disallowed_caps() {
    let rel = "blake3:1111111111111111111111111111111111111111111111111111111111111111";
    let ui_doc = req_atom("Ui");
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![OptionalClause {
            id: "opt-history".to_owned(),
            expr: CapExpr::atom("chat.history"),
            degrade_note: Some("History optional".to_owned()),
        }],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "chat.history"]);
    let storage = Some(StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        Some(4096),
        Some(8),
    ));
    let try_build = |world: &str,
                     req_doc: &CapRequirementsDoc,
                     ceil: &CapOfferSet,
                     scope: Option<StorageScopePolicy>| {
        WorldPreflightManifest::build(
            world,
            rel,
            PurityLevel::L1Pure,
            vec!["roc-world".to_owned(), "roc-gemini".to_owned()],
            req_doc,
            ceil,
            None,
            vec![],
            scope,
            &PROVIDER_REGISTRY,
        )
    };
    let ui_ceil = CapOfferSet::from_names(["Ui"]);
    let ui_line_ceil = CapOfferSet::from_names(["Ui", "Line"]);

    // M-S19 + BUG-GEM-1: control characters and Unicode line separators in bounded labels fail closed
    for bad_world in [
        "bad\x1bworld",
        "bad\0world",
        "bad\nworld",
        "bad\x7fworld",
        "bad\u{009b}world",
        "bad\u{2028}world",
        "bad\u{2029}world",
    ] {
        assert!(matches!(
            validate_bounded_label(bad_world, "world_id", MAX_WORLD_ID_BYTES),
            Err(PreflightManifestError::InvalidField {
                field: "world_id",
                ..
            })
        ));
        assert!(matches!(
            try_build(bad_world, &ui_doc, &ui_ceil, None),
            Err(PreflightManifestError::InvalidField {
                field: "world_id",
                ..
            })
        ));
    }

    // BUG-GEM-1: Gemtext / control-char injection in optional id, degrade_note, and storage disclosure
    let bad_opt_id = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![OptionalClause {
            id: "opt\n=> gemini://attacker.invalid/phish".to_owned(),
            expr: CapExpr::atom("Line"),
            degrade_note: None,
        }],
    };
    assert!(matches!(
        try_build("arena", &bad_opt_id, &ui_line_ceil, None),
        Err(PreflightManifestError::InvalidField {
            field: "requirements.optional[].id",
            ..
        })
    ));

    let bad_note = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![OptionalClause {
            id: "opt-ok".to_owned(),
            expr: CapExpr::atom("Line"),
            degrade_note: Some("note\u{2028}injected".to_owned()),
        }],
    };
    assert!(matches!(
        try_build("arena", &bad_note, &ui_line_ceil, None),
        Err(PreflightManifestError::InvalidField {
            field: "requirements.optional[].degrade_note",
            ..
        })
    ));

    let mut bad_storage = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Ro,
        None,
        None,
    );
    bad_storage.disclosure = "scope\n```evil".to_owned();
    assert!(matches!(
        try_build("arena", &ui_doc, &ui_ceil, Some(bad_storage)),
        Err(PreflightManifestError::InvalidField {
            field: "storage_scope.disclosure",
            ..
        })
    ));

    // M-BGEM1g: platform_declarations[].platform rejects control chars / Gemtext injection
    let mut bad_decl = gemini_surface_platform_declaration(test_identity(17), 1, 100);
    bad_decl.platform = "roc-gemini\n=> gemini://evil/phish".to_owned();
    assert!(matches!(
        WorldPreflightManifest::build(
            "arena",
            rel,
            PurityLevel::L1Pure,
            vec!["roc-gemini".to_owned()],
            &ui_doc,
            &ui_ceil,
            None,
            vec![bad_decl],
            None,
            &PROVIDER_REGISTRY,
        ),
        Err(PreflightManifestError::InvalidField {
            field: "platform_declarations[].platform",
            ..
        })
    ));

    // M-BGEM1f-plat: specializations.entries[].platform rejected even with empty supported_platforms
    let bad_plat_spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![spec_entry(
            "bad-plat",
            "roc-gemini\n=> gemini://evil/phish",
            &["Ui"],
        )],
    };
    assert!(matches!(
        WorldPreflightManifest::build(
            "arena",
            rel,
            PurityLevel::L1Pure,
            vec![],
            &ui_doc,
            &ui_ceil,
            Some(bad_plat_spec),
            vec![],
            None,
            &PROVIDER_REGISTRY,
        ),
        Err(PreflightManifestError::InvalidField {
            field: "specializations.entries[].platform",
            ..
        })
    ));

    // UTF-8 safe render_parity_card even if unvalidated manifest has multi-byte char at byte 16
    let valid = base_manifest(PurityLevel::L4GraphContained, &doc, &ceiling, None, storage);
    let mut utf8_manifest = valid.clone();
    utf8_manifest.manifest_digest = "0123456789abcdeézzzz".to_owned();
    assert!(
        utf8_manifest
            .render_parity_card("cli_terminal", &BTreeSet::new())
            .contains("0123456789abcdeé")
    );

    // M-S21: forging each of the 4 summary fields (even after recomputing manifest_digest) fails closed
    for case in 0..4 {
        let mut forged = valid.clone();
        match case {
            0 => forged.summary.required_caps = vec!["Line".to_owned()],
            1 => forged.summary.optional_clause_ids = vec!["forged-opt".to_owned()],
            2 => forged.summary.default_purity_level = PurityLevel::L1Pure,
            _ => forged.summary.storage_scope = None,
        }
        forged.manifest_digest = hex_encode(&forged.recompute_digest().unwrap());
        assert!(matches!(
            forged.validate(&PROVIDER_REGISTRY),
            Err(PreflightManifestError::InvalidField {
                field: "summary",
                ..
            })
        ));
    }

    // M-S22: disallowed capabilities rejected in required, optional, and host_ceiling
    for bad_cap in ["*", "<unknown>", "RegistryProbe", "evil.unregistered"] {
        let bad_req = req_atom(bad_cap);
        assert!(matches!(
            try_build("arena", &bad_req, &ui_ceil, None),
            Err(PreflightManifestError::DisallowedCapability {
                context: "requirements.required",
                ref capability
            }) if capability == bad_cap
        ));

        let bad_opt = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("Ui"),
            optional: vec![OptionalClause {
                id: "opt-bad".to_owned(),
                expr: CapExpr::atom(bad_cap),
                degrade_note: None,
            }],
        };
        assert!(matches!(
            try_build("arena", &bad_opt, &ui_ceil, None),
            Err(PreflightManifestError::DisallowedCapability {
                context: "requirements.optional",
                ref capability
            }) if capability == bad_cap
        ));

        assert!(matches!(
            try_build("arena", &ui_doc, &CapOfferSet::from_names(["Ui", bad_cap]), None),
            Err(PreflightManifestError::DisallowedCapability {
                context: "host_ceiling",
                ref capability
            }) if capability == bad_cap
        ));
    }
}

#[test]
fn bug1_server_bundle_hash_and_agreement_hash_bind_manifest_digest() {
    let empty_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    let m_base = base_manifest(
        PurityLevel::L1Pure,
        &empty_doc,
        &CapOfferSet::from_names(["Ui", "Line"]),
        None,
        None,
    );
    let m_narrow = base_manifest(
        PurityLevel::L1Pure,
        &empty_doc,
        &CapOfferSet::from_names(["Ui"]),
        None,
        None,
    );
    let m_wide = base_manifest(
        PurityLevel::L1Pure,
        &empty_doc,
        &CapOfferSet::from_names(["Ui", "Line", "time.now"]),
        None,
        None,
    );
    let client = cli_terminal_platform_declaration(test_identity(19), 1, 100);

    let out_base = synth_default(&m_base, &client, None);
    let out_narrow = synth_default(&m_narrow, &client, None);
    let out_wide = synth_default(&m_wide, &client, None);
    verify_synthesis_symmetry(&out_base, &synth_default(&m_base, &client, None)).unwrap();
    verify_synthesis_symmetry(&out_narrow, &synth_default(&m_narrow, &client, None)).unwrap();
    verify_synthesis_symmetry(&out_wide, &synth_default(&m_wide, &client, None)).unwrap();

    // Granted map is empty in all three, yet manifest_digest differs -> bundle & agreement hashes differ
    let bundles = [
        out_base.receipt.server_bundle_hash.as_deref().unwrap(),
        out_narrow.receipt.server_bundle_hash.as_deref().unwrap(),
        out_wide.receipt.server_bundle_hash.as_deref().unwrap(),
    ];
    assert_ne!(bundles[0], bundles[1]);
    assert_ne!(bundles[0], bundles[2]);
    assert_ne!(bundles[1], bundles[2]);

    let ag_base = out_base.agreement.as_ref().unwrap();
    let ag_narrow = out_narrow.agreement.as_ref().unwrap();
    let ag_wide = out_wide.agreement.as_ref().unwrap();
    assert_ne!(ag_base.agreement_hash, ag_narrow.agreement_hash);
    assert_ne!(ag_base.agreement_hash, ag_wide.agreement_hash);
    assert_ne!(ag_narrow.agreement_hash, ag_wide.agreement_hash);

    // IDEA-0651 equivalence & silent-narrowing auto-approval remain preserved
    assert!(matches!(
        evaluate_approval_policy(
            ag_base,
            ag_narrow,
            None,
            None,
            Some(&PROVIDER_REGISTRY),
            &SilentNarrowingPolicy::default(),
        ),
        ApprovalDecision::AutoApproveEquivalent { .. }
    ));

    let m_req_wide = base_manifest(
        PurityLevel::L1Pure,
        &CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![CapExpr::atom("Ui"), CapExpr::atom("Line")]),
            optional: vec![],
        },
        &CapOfferSet::from_names(["Ui", "Line"]),
        None,
        None,
    );
    let m_req_narrow = base_manifest(
        PurityLevel::L1Pure,
        &req_atom("Ui"),
        &CapOfferSet::from_names(["Ui", "Line"]),
        None,
        None,
    );
    assert!(matches!(
        evaluate_approval_policy(
            synth_default(&m_req_wide, &client, None)
                .agreement
                .as_ref()
                .unwrap(),
            synth_default(&m_req_narrow, &client, None)
                .agreement
                .as_ref()
                .unwrap(),
            None,
            None,
            Some(&PROVIDER_REGISTRY),
            &SilentNarrowingPolicy::default(),
        ),
        ApprovalDecision::AutoApproveSilentNarrowing {
            must_rebaseline: true,
            ..
        }
    ));
}

#[test]
fn bug_synth_1_aliased_platform_parity_drift_detects_active_capability_drop() {
    let spec_fs = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![spec_entry("world-hooks", "roc-world", &["fs.sandbox.read"])],
    };
    let ws_ep1 = world_session_platform_declaration(test_identity(21), 1, 100);
    let mut ws_ep2_dropped = world_session_platform_declaration(test_identity(21), 2, 200);
    ws_ep2_dropped
        .offered_capabilities
        .retain(|c| c != "fs.sandbox.read");

    let snap1 = capture_parity_snapshot_with_aliases(&spec_fs, &ws_ep1);
    assert_eq!(snap1.preflight.active_here.len(), 1);
    assert!(snap1.preflight.passes());

    let snap2 = capture_parity_snapshot_with_aliases(&spec_fs, &ws_ep2_dropped);
    let drift = detect_parity_drift(&snap1, &snap2);
    assert!(drift.requires_blocking_action());
    assert!(
        drift.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityDropped {
                entry_id,
                dropped_capabilities,
                broke_passing_preflight: true,
            } if entry_id == "world-hooks" && dropped_capabilities.contains("fs.sandbox.read")
        )),
        "expected ActiveCapabilityDropped for aliased roc-world entry, got {:?}",
        drift.findings
    );

    // Clean aliased upgrade inside synthesize_session_caps must NOT emit spurious drift
    let spec_ui = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![spec_entry("world-ui", "roc-world", &["Ui"])],
    };
    let manifest = base_manifest(
        PurityLevel::L1Pure,
        &req_atom("Ui"),
        &CapOfferSet::from_names(["Ui"]),
        Some(spec_ui),
        None,
    );
    let ws_ep2_clean = world_session_platform_declaration(test_identity(21), 2, 200);
    let prev_snap =
        capture_parity_snapshot_with_aliases(manifest.specializations.as_ref().unwrap(), &ws_ep1);
    let out = synth_default(&manifest, &ws_ep2_clean, Some(&prev_snap));
    assert_eq!(out.verdict, SynthVerdict::Start);
    assert!(
        !out.parity_drift.as_ref().unwrap().has_drift(),
        "unexpected drift on clean aliased upgrade: {:?}",
        out.parity_drift
    );
}

#[test]
fn bug_synth_2_unsorted_specializations_canonicalize_for_cbor_and_json_parity() {
    let unsorted_spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![
            spec_entry("z-second", "roc-world", &["Ui", "Line"]),
            spec_entry("a-first", "roc-gemini", &["RocText", "Line"]),
        ],
    };
    let manifest = base_manifest(
        PurityLevel::L1Pure,
        &req_atom("Ui"),
        &CapOfferSet::from_names(["Ui", "Line", "RocText"]),
        Some(unsorted_spec),
        None,
    );
    let spec = manifest.specializations.as_ref().unwrap();
    assert_eq!(spec.entries[0].id, "a-first");
    assert_eq!(
        spec.entries[0].requires_capabilities,
        vec!["Line".to_owned(), "RocText".to_owned()]
    );
    assert_eq!(spec.entries[1].id, "z-second");
    assert_eq!(
        spec.entries[1].requires_capabilities,
        vec!["Line".to_owned(), "Ui".to_owned()]
    );

    let dec_cbor = WorldPreflightManifest::from_canonical_cbor(
        &manifest.to_canonical_cbor().unwrap(),
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    assert_eq!(dec_cbor, manifest);
    assert_eq!(
        dec_cbor.to_canonical_json().unwrap(),
        manifest.to_canonical_json().unwrap()
    );

    // Reversing entries or requires_capabilities while keeping manifest_digest must fail closed
    let mut rev_entries = manifest.clone();
    rev_entries
        .specializations
        .as_mut()
        .unwrap()
        .entries
        .reverse();
    assert!(matches!(
        rev_entries.validate(&PROVIDER_REGISTRY),
        Err(PreflightManifestError::InvalidSpecializations(_))
    ));
    assert!(matches!(
        WorldPreflightManifest::from_canonical_json(
            &rev_entries.to_canonical_json().unwrap(),
            &PROVIDER_REGISTRY,
        ),
        Err(PreflightManifestError::InvalidSpecializations(_))
    ));

    let mut rev_caps = manifest.clone();
    rev_caps.specializations.as_mut().unwrap().entries[0]
        .requires_capabilities
        .reverse();
    assert!(matches!(
        rev_caps.validate(&PROVIDER_REGISTRY),
        Err(PreflightManifestError::InvalidSpecializations(_))
    ));
    assert!(matches!(
        WorldPreflightManifest::from_canonical_json(
            &rev_caps.to_canonical_json().unwrap(),
            &PROVIDER_REGISTRY,
        ),
        Err(PreflightManifestError::InvalidSpecializations(_))
    ));
}

#[test]
fn bug_synth_3_intersect_fs_clamps_fs_sandbox_read_to_ro() {
    let rw_read = CapOfferSet::new()
        .with_param(
            "fs.sandbox.read",
            "scope",
            ParamVal::Str("per-world".to_owned()),
        )
        .with_param("fs.sandbox.read", "mode", ParamVal::Str("rw".to_owned()));
    let inter = intersect_offer_sets(&rw_read, &rw_read, None, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(
        inter.params_for("fs.sandbox.read").unwrap().get("mode"),
        Some(&ParamVal::Str("ro".to_owned()))
    );

    let both_empty = CapOfferSet::from_names(["fs.sandbox.read", "fs.sandbox.write"]);
    let rw_scope = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Rw,
        None,
        None,
    );
    let inter_ov = intersect_offer_sets(
        &both_empty,
        &both_empty,
        Some(&rw_scope),
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    assert_eq!(
        inter_ov.params_for("fs.sandbox.read").unwrap().get("mode"),
        Some(&ParamVal::Str("ro".to_owned()))
    );
    assert_eq!(
        inter_ov.params_for("fs.sandbox.write").unwrap().get("mode"),
        Some(&ParamVal::Str("rw".to_owned()))
    );

    let client = cli_terminal_platform_declaration(test_identity(23), 1, 100);
    let manifest_read = base_manifest(
        PurityLevel::UnscopedImpure,
        &req_atom("fs.sandbox.read"),
        &CapOfferSet::from_names(["fs.sandbox.read"]),
        None,
        Some(rw_scope.clone()),
    );
    let denied = BTreeSet::new();
    let out_read = synthesize_session_caps(&SessionSynthRequest {
        manifest: &manifest_read,
        client_platform: &client,
        operator_ceiling: None,
        client_param_ceilings: Some(&rw_read),
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 1,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    })
    .unwrap();
    assert_eq!(out_read.verdict, SynthVerdict::Start);
    assert!(
        out_read
            .storage_disclosures
            .iter()
            .any(|d| d == "fs.sandbox.read: scope=per-world, mode=ro"),
        "expected fs.sandbox.read scope=per-world mode=ro disclosure, got {:?}",
        out_read.storage_disclosures
    );
    assert!(
        !out_read
            .storage_disclosures
            .iter()
            .any(|d| d.contains("mode=rw")),
        "fs.sandbox.read must never disclose mode=rw: {:?}",
        out_read.storage_disclosures
    );

    let manifest_rw_read = base_manifest(
        PurityLevel::UnscopedImpure,
        &CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom_with_params(
                "fs.sandbox.read",
                BTreeMap::from([("mode".to_owned(), ParamVal::Str("rw".to_owned()))]),
            ),
            optional: vec![],
        },
        &CapOfferSet::from_names(["fs.sandbox.read"]),
        None,
        Some(rw_scope),
    );
    assert_eq!(
        synth_default(&manifest_rw_read, &client, None).verdict,
        SynthVerdict::Refused
    );

    // M-BSYNTH3b: bare fs.sandbox.read with storage_scope=None & client_param_ceilings=None
    // must still disclose mode=ro (never falling through to mode=rw)
    let m_bare_read = base_manifest(
        PurityLevel::UnscopedImpure,
        &req_atom("fs.sandbox.read"),
        &CapOfferSet::from_names(["fs.sandbox.read"]),
        None,
        None,
    );
    let out_bare = synth_default(&m_bare_read, &client, None);
    assert_eq!(out_bare.verdict, SynthVerdict::Start);
    assert_eq!(
        out_bare.storage_disclosures,
        vec!["fs.sandbox.read: scope=per-world-user, mode=ro"]
    );
}
