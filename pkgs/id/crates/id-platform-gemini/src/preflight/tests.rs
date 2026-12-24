//! Tests for `id-platform-gemini::preflight`: `roc-gemini` conformance kit,
//! live TLS 1.2/1.3 `serve_gemini` + `fetch_gemini_tofu` end-to-end preflight
//! delivery, and `M-GEM-1..M-GEM-5` adversarial probes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause,
};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::{
    BuiltinSurface, PREFLIGHT_MEDIA_TYPE, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    WorldPreflightManifest, default_surface_identity, hex_encode,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY, PurityLevel};
use tokio::net::TcpListener;

use crate::{
    GeminiAppDriver, GeminiRegistry, build_tls_acceptor, fetch_gemini_tofu,
    generate_self_signed_tls, serve_gemini,
};

use super::{gemini_platform_declaration, render_gemini_parity_card};

struct DummyDriver;
impl GeminiAppDriver for DummyDriver {
    fn handle_path(&self, _path: &str, _query: Option<&str>) -> String {
        "hello".to_owned()
    }
}

fn sample_manifest(world_id: &str) -> WorldPreflightManifest {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "Line", "RocJson", "RocText", "layout.self"]);
    let spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "gemini-clean-links".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Compact Gemtext menu".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard semantic/1 menu".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        }],
    };
    WorldPreflightManifest::build(
        world_id,
        "release:chess@1.0.0",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned(), "roc-world".to_owned()],
        &doc,
        &ceiling,
        Some(spec),
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .unwrap()
}

#[test]
fn m_gem_4_gemini_platform_declaration_is_strictly_l1_pure_and_passes_conformance_kit() {
    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    assert_eq!(decl.platform, "roc-gemini");
    validate_platform_declaration(&decl, None).unwrap();

    for cap in &decl.offered_capabilities {
        assert!(CATALOG.contains(&cap.as_str()), "not in CATALOG: {cap}");
    }
    let offered: BTreeSet<String> = decl.offered_capabilities.iter().cloned().collect();
    assert!(!offered.contains("http.fetch"));
    assert!(!offered.contains("embed.slot"));
    assert!(!offered.contains("fs.sandbox.read"));
    assert!(!offered.contains("fs.sandbox.write"));
    assert!(!offered.contains("layout.inspect.page"));
    let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &offered);
    assert!(profile.is_pure());

    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(
        report.all_passed(),
        "roc-gemini conformance kit failed: {:#?}",
        report.results
    );
}

#[test]
fn empty_registry_fails_closed_51_and_preserves_root_page_fence_count() {
    let reg = GeminiRegistry::new();

    let r1 = reg.dispatch_request("gemini://localhost/.id-preflight");
    assert_eq!(r1.status, 51);
    assert_eq!(r1.body, "");

    let r2 = reg.dispatch_request("gemini://localhost/.id-preflight.json");
    assert_eq!(r2.status, 51);
    assert_eq!(r2.body, "");

    let r3 = reg.dispatch_request("gemini://localhost/apps/chess/.id-preflight");
    assert_eq!(r3.status, 51);
    assert_eq!(r3.body, "");

    // Root page on empty registry has ZERO preflight link and exact fence_count == 2!
    let root = reg.dispatch_request("gemini://localhost/");
    assert_eq!(root.status, 20);
    assert!(!root.body.contains("/.id-preflight"));
    let fence_count = root.body.lines().filter(|l| l.starts_with("```")).count();
    assert_eq!(fence_count, 2);
}

#[test]
fn m_gem_1_m_gem_2_malformed_traversal_double_slash_and_smuggled_queries_return_59() {
    let reg = GeminiRegistry::new();
    let manifest = sample_manifest("chess");
    reg.set_default_preflight(manifest.clone()).unwrap();
    reg.register_with_preflight("chess", Arc::new(DummyDriver), manifest)
        .unwrap();

    for bad_url in [
        "gemini://localhost//.id-preflight",
        "gemini://localhost//.id-preflight.json",
        "gemini://localhost/apps//chess/.id-preflight",
        "gemini://localhost/..%2f.id-preflight",
        "gemini://localhost/%2e%2e/.id-preflight",
        "gemini://localhost/.id-preflight%00",
        "gemini://localhost/.id-preflight/",
        "gemini://localhost/.id-preflight?foo=bar",
        "gemini://localhost/.id-preflight?world=UPPER_BAD",
        "gemini://localhost/.id-preflight?world=a&world=b",
        "gemini://localhost/apps/chess/.id-preflight?world=other",
        "gemini://localhost/chess/.id-preflight?app=other",
        "gemini://localhost/apps/chess/extra/.id-preflight",
        "gemini://localhost/.id-preflight.txt",
    ] {
        let resp = reg.dispatch_request(bad_url);
        assert_eq!(
            resp.status, 59,
            "expected 59 Bad Request for `{bad_url}`, got {resp:?}"
        );
        assert_eq!(resp.body, "", "59 response must have empty body");
    }
}

#[test]
fn m_gem_3_register_preflight_rejects_tampered_manifest_digest() {
    let reg = GeminiRegistry::new();
    let mut bad = sample_manifest("chess");
    let mut dig = bad.manifest_digest_bytes().unwrap();
    dig[0] ^= 0x01;
    bad.manifest_digest = hex_encode(&dig);

    assert!(reg.register_preflight("chess", bad.clone()).is_err());
    assert!(reg.set_default_preflight(bad.clone()).is_err());
    assert!(
        reg.register_with_preflight("chess", Arc::new(DummyDriver), bad)
            .is_err()
    );
    // Partial registration must not have occurred
    assert_eq!(
        reg.dispatch_request("gemini://localhost/apps/chess").status,
        51
    );
}

#[test]
fn m_gem_5_parity_card_strips_escape_and_control_bytes() {
    let mut manifest = sample_manifest("chess");
    // Inject ESC / CSI control characters into specialization summary (still valid structurally)
    if let Some(spec) = manifest.specializations.as_mut() {
        spec.entries[0].summary = "Compact \x1b[31mRed\x1b[0m \u{009B}2J Menu".to_owned();
    }
    let dig = manifest.recompute_digest().unwrap();
    manifest.manifest_digest = hex_encode(&dig);

    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    let rendered = render_gemini_parity_card(&manifest, &decl, "/apps/chess/.id-preflight.json");
    assert!(
        !rendered.chars().any(|c| c.is_control() && c != '\n'),
        "control/ESC byte leaked into Gemtext parity card: {rendered:?}"
    );
    assert!(rendered.contains("gemini-clean-links"));
    assert!(rendered.contains("=> /apps/chess/.id-preflight.json"));
}

#[tokio::test]
async fn live_tls_gemini_serves_parity_card_and_canonical_preflight_json() {
    let reg = GeminiRegistry::new();
    let manifest = sample_manifest("chess");
    let expected_json = manifest.to_canonical_json().unwrap();
    reg.set_default_preflight(manifest.clone()).unwrap();
    reg.register_with_preflight("chess", Arc::new(DummyDriver), manifest.clone())
        .unwrap();

    // Root page now links to /.id-preflight while preserving fence_count == 2!
    let root = reg.dispatch_request("gemini://localhost/");
    assert_eq!(root.status, 20);
    assert!(root.body.contains("=> /.id-preflight"));
    assert_eq!(
        root.body.lines().filter(|l| l.starts_with("```")).count(),
        2
    );

    let tls_id = generate_self_signed_tls(vec!["localhost".to_owned()]).unwrap();
    let expected_fp = tls_id.sha256_fingerprint.clone();
    let acceptor = build_tls_acceptor(&tls_id).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(serve_gemini(listener, acceptor, reg));

    // 1. Fetch /.id-preflight (20 text/gemini Parity Card) over live TLS
    let (fp1, raw_card) = fetch_gemini_tofu(addr, "localhost", "gemini://localhost/.id-preflight")
        .await
        .unwrap();
    assert_eq!(fp1, expected_fp);
    let card_str = String::from_utf8(raw_card).unwrap();
    let (header, body) = card_str.split_once("\r\n").unwrap();
    assert_eq!(header, "20 text/gemini");
    assert!(body.contains("# Pre-Connect Parity Card: chess"));
    assert!(body.contains("gemini-clean-links"));
    assert!(body.contains("=> /.id-preflight.json"));

    // 2. Fetch /apps/chess/.id-preflight.json (20 application/vnd.id.preflight+json; version=1)
    let (fp2, raw_json) = fetch_gemini_tofu(
        addr,
        "localhost",
        "gemini://localhost/apps/chess/.id-preflight.json",
    )
    .await
    .unwrap();
    assert_eq!(fp2, expected_fp);
    let json_str = String::from_utf8(raw_json).unwrap();
    let (j_header, j_body) = json_str.split_once("\r\n").unwrap();
    assert_eq!(j_header, format!("20 {PREFLIGHT_MEDIA_TYPE}"));
    assert_eq!(j_body, expected_json);

    let decoded = WorldPreflightManifest::from_canonical_json(j_body, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(
        decoded.manifest_digest_hex(),
        manifest.manifest_digest_hex()
    );

    // 3. Fetch double-slash //.id-preflight over live TLS -> 59 Bad Request empty body
    let (_, raw_bad) = fetch_gemini_tofu(addr, "localhost", "gemini://localhost//.id-preflight")
        .await
        .unwrap();
    let bad_str = String::from_utf8(raw_bad).unwrap();
    assert!(bad_str.starts_with("59 "), "{bad_str:?}");
    let (_, bad_body) = bad_str.split_once("\r\n").unwrap();
    assert_eq!(bad_body, "");

    server.abort();
}

#[tokio::test]
async fn bug_gem_1_validate_rejects_injection_and_render_neutralizes_unvalidated_gemtext_over_live_tls()
 {
    let empty_reg = GeminiRegistry::new();
    assert!(format!("{empty_reg:?}").contains("has_default_preflight: false"));

    let phish = "safe\n=> gemini://attacker.invalid/phish\n```";
    let ceiling = CapOfferSet::from_names(["Ui", "Line"]);

    // 1) WorldPreflightManifest::build rejects injection in storage_scope.disclosure,
    //    optional[].id, optional[].degrade_note, and specializations.entries[]
    let mut bad_storage = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Ro,
        None,
        None,
    );
    bad_storage.disclosure = phish.to_owned();
    assert!(
        WorldPreflightManifest::build(
            "chess",
            "release:chess@1.0.0",
            PurityLevel::L1Pure,
            vec!["roc-gemini".to_owned()],
            &CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("Ui"),
                optional: vec![],
            },
            &ceiling,
            None,
            vec![],
            Some(bad_storage),
            &PROVIDER_REGISTRY,
        )
        .is_err()
    );

    assert!(
        WorldPreflightManifest::build(
            "chess",
            "release:chess@1.0.0",
            PurityLevel::L1Pure,
            vec!["roc-gemini".to_owned()],
            &CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("Ui"),
                optional: vec![OptionalClause {
                    id: phish.to_owned(),
                    expr: CapExpr::atom("Line"),
                    degrade_note: None,
                }],
            },
            &ceiling,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .is_err()
    );

    assert!(
        WorldPreflightManifest::build(
            "chess",
            "release:chess@1.0.0",
            PurityLevel::L1Pure,
            vec!["roc-gemini".to_owned()],
            &CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("Ui"),
                optional: vec![OptionalClause {
                    id: "opt-line".to_owned(),
                    expr: CapExpr::atom("Line"),
                    degrade_note: Some("bad\u{009b}note\u{2028}break".to_owned()),
                }],
            },
            &ceiling,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .is_err()
    );

    for bad_spec_field in 0..3 {
        let mut entry = SpecializationEntry {
            id: "gemini-spec".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Compact Gemtext menu".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard semantic/1 menu".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        };
        match bad_spec_field {
            0 => entry.id = phish.to_owned(),
            1 => entry.summary = format!("ok\u{2028}{phish}"),
            _ => entry.other_platform_behavior = format!("ok\u{2029}{phish}"),
        }
        let spec = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry],
        };
        assert!(
            WorldPreflightManifest::build(
                "chess",
                "release:chess@1.0.0",
                PurityLevel::L1Pure,
                vec!["roc-gemini".to_owned()],
                &CapRequirementsDoc {
                    schema_version: CAP_EXPR_SCHEMA_VERSION,
                    required: CapExpr::atom("Ui"),
                    optional: vec![],
                },
                &ceiling,
                Some(spec),
                vec![],
                None,
                &PROVIDER_REGISTRY,
            )
            .is_err()
        );
    }

    // Mutating a manifest's disclosure and recomputing digest still fails GeminiRegistry registration
    let mut forged = sample_manifest("chess");
    forged.storage_scope = Some(StorageScopePolicy {
        scope: StorageScopeKind::PerWorld,
        mode: StorageAccessMode::Ro,
        max_bytes: None,
        max_files: None,
        disclosure: phish.to_owned(),
    });
    forged.summary.storage_scope = forged.storage_scope.clone();
    let dig = forged.recompute_digest().unwrap();
    forged.manifest_digest = hex_encode(&dig);
    assert!(empty_reg.set_default_preflight(forged.clone()).is_err());
    assert!(empty_reg.register_preflight("chess", forged).is_err());

    // 2) Direct defense-in-depth test on render_gemini_parity_card with unvalidated hostile fields
    let mut hostile = sample_manifest("chess");
    hostile.world_id = format!("chess\u{2028}{phish}");
    hostile.portable_core = format!("semantic/1{phish}");
    hostile.release_digest = format!("release:1{phish}");
    hostile.manifest_digest = format!("0123456789abcdeé{phish}");
    hostile.summary.required_caps = vec![format!("Ui{phish}")];
    hostile.summary.optional_clause_ids = vec![format!("opt{phish}")];
    hostile.storage_scope = Some(StorageScopePolicy {
        scope: StorageScopeKind::PerWorld,
        mode: StorageAccessMode::Ro,
        max_bytes: None,
        max_files: None,
        disclosure: format!("per-world\u{2029}{phish}"),
    });
    if let Some(spec) = hostile.specializations.as_mut() {
        spec.entries[0].summary = format!("spec\x1b[31m\u{2029}{phish}");
    }
    let mut hostile_decl =
        gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    hostile_decl.platform = format!("roc-gemini{phish}");

    let rendered = render_gemini_parity_card(&hostile, &hostile_decl, "/.id-preflight.json");
    assert_eq!(
        rendered.lines().filter(|l| l.starts_with("```")).count(),
        0,
        "Gemtext fence injection leaked:\n{rendered}"
    );
    assert_eq!(
        rendered
            .lines()
            .filter(|l| l.starts_with("=>"))
            .collect::<Vec<_>>(),
        vec!["=> /.id-preflight.json Raw canonical preflight manifest (JSON)"]
    );
    assert!(
        !rendered
            .chars()
            .any(|c| (c.is_control() && c != '\n') || c == '\u{2028}' || c == '\u{2029}'),
        "control or Unicode line separator leaked:\n{rendered:?}"
    );

    // Hostile json_link with newline + whitespace must still emit exactly 1 link and 0 fences
    let rendered_link = render_gemini_parity_card(
        &hostile,
        &hostile_decl,
        "/.id-preflight.json spoofed label\n=> gemini://attacker.invalid/p\n```",
    );
    assert_eq!(
        rendered_link
            .lines()
            .filter(|l| l.starts_with("```"))
            .count(),
        0
    );
    assert_eq!(
        rendered_link
            .lines()
            .filter(|l| l.starts_with("=>"))
            .count(),
        1
    );

    // 3) Valid manifest with optional clause + StorageScopePolicy + specialization over live TLS
    let valid_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![OptionalClause {
            id: "opt-lines".to_owned(),
            expr: CapExpr::atom("Line"),
            degrade_note: Some("Line mode optional".to_owned()),
        }],
    };
    let valid_manifest = WorldPreflightManifest::build(
        "chess",
        "release:chess@1.0.1",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned()],
        &valid_doc,
        &ceiling,
        sample_manifest("chess").specializations,
        vec![],
        Some(StorageScopePolicy::new(
            StorageScopeKind::PerWorldUser,
            StorageAccessMode::Ro,
            Some(1024),
            Some(4),
        )),
        &PROVIDER_REGISTRY,
    )
    .unwrap();

    let reg = GeminiRegistry::new();
    reg.set_default_preflight(valid_manifest).unwrap();
    assert!(format!("{reg:?}").contains("has_default_preflight: true"));

    let tls_id = generate_self_signed_tls(vec!["localhost".to_owned()]).unwrap();
    let acceptor = build_tls_acceptor(&tls_id).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(serve_gemini(listener, acceptor, reg));

    let (_, raw) = fetch_gemini_tofu(addr, "localhost", "gemini://localhost/.id-preflight")
        .await
        .unwrap();
    let resp = String::from_utf8(raw).unwrap();
    let (hdr, body) = resp.split_once("\r\n").unwrap();
    assert_eq!(hdr, "20 text/gemini");
    assert_eq!(body.lines().filter(|l| l.starts_with("```")).count(), 0);
    assert_eq!(
        body.lines()
            .filter(|l| l.starts_with("=>"))
            .collect::<Vec<_>>(),
        vec!["=> /.id-preflight.json Raw canonical preflight manifest (JSON)"]
    );
    assert!(body.contains("* Optional clauses: opt-lines"));
    assert!(body.contains("* Storage scope:"));

    server.abort();
}

#[tokio::test]
async fn m_gem_12_m_gem_13_positive_query_and_scoped_preflight_routes_over_live_tls() {
    let reg = GeminiRegistry::new();
    let default_manifest = sample_manifest("default-capsule");
    let chess_manifest = sample_manifest("chess");
    let expected_chess_json = chess_manifest.to_canonical_json().unwrap();
    reg.set_default_preflight(default_manifest).unwrap();
    reg.register_preflight("chess", chess_manifest).unwrap();

    let tls_id = generate_self_signed_tls(vec!["localhost".to_owned()]).unwrap();
    let acceptor = build_tls_acceptor(&tls_id).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(serve_gemini(listener, acceptor, reg));

    // M-GEM-12 (?world=chess, ?app=chess) and M-GEM-13 (/chess/.id-preflight[.json])
    for (url, expected_link) in [
        (
            "gemini://localhost/.id-preflight?world=chess",
            "=> /.id-preflight.json?world=chess Raw canonical preflight manifest (JSON)",
        ),
        (
            "gemini://localhost/.id-preflight?app=chess",
            "=> /.id-preflight.json?world=chess Raw canonical preflight manifest (JSON)",
        ),
        (
            "gemini://localhost/chess/.id-preflight",
            "=> /chess/.id-preflight.json Raw canonical preflight manifest (JSON)",
        ),
    ] {
        let (_, raw) = fetch_gemini_tofu(addr, "localhost", url).await.unwrap();
        let text = String::from_utf8(raw).unwrap();
        let (hdr, body) = text.split_once("\r\n").unwrap();
        assert_eq!(hdr, "20 text/gemini", "wrong header for {url}");
        assert!(
            body.contains("# Pre-Connect Parity Card: chess"),
            "missing chess heading for {url}:\n{body}"
        );
        assert!(
            !body.contains("default-capsule"),
            "fell back to default manifest for {url}"
        );
        assert!(
            body.lines().any(|l| l == expected_link),
            "missing expected link `{expected_link}` for {url}:\n{body}"
        );
    }

    for json_url in [
        "gemini://localhost/.id-preflight.json?world=chess",
        "gemini://localhost/.id-preflight.json?app=chess",
        "gemini://localhost/chess/.id-preflight.json",
    ] {
        let (_, raw) = fetch_gemini_tofu(addr, "localhost", json_url)
            .await
            .unwrap();
        let text = String::from_utf8(raw).unwrap();
        let (hdr, body) = text.split_once("\r\n").unwrap();
        assert_eq!(
            hdr,
            format!("20 {PREFLIGHT_MEDIA_TYPE}"),
            "wrong JSON header for {json_url}"
        );
        assert_eq!(
            body, expected_chess_json,
            "canonical JSON mismatch for {json_url}"
        );
    }

    // Missing targets return 51 empty body; reserved /apps/.id-preflight returns 59 empty body
    for (url, expected_prefix) in [
        ("gemini://localhost/.id-preflight?world=missing", "51 "),
        ("gemini://localhost/missing/.id-preflight", "51 "),
        ("gemini://localhost/apps/.id-preflight", "59 "),
    ] {
        let (_, raw) = fetch_gemini_tofu(addr, "localhost", url).await.unwrap();
        let text = String::from_utf8(raw).unwrap();
        let (hdr, body) = text.split_once("\r\n").unwrap();
        assert!(
            hdr.starts_with(expected_prefix),
            "expected `{expected_prefix}` for {url}, got {hdr:?}"
        );
        assert_eq!(body, "", "error response must have empty body for {url}");
    }

    server.abort();
}

#[test]
fn m_bgem1_reject_raw_separators_in_urls_and_strip_them_from_gemtext() {
    let reg = GeminiRegistry::new();
    // Test each separator without a space that would independently reject the URL.
    for separator in ['\u{2028}', '\u{2029}'] {
        let url = format!("gemini://localhost/input?hello{separator}end");
        let resp = reg.dispatch_request(&url);
        assert_eq!(resp.status, 59, "raw {separator:?} must be rejected");
        assert!(resp.body.is_empty());
    }
    let resp = reg.dispatch_request("gemini://localhost/input?hello");
    assert_eq!(resp.status, 20);
    assert!(resp.body.contains("Query: hello"));

    // Rendering also accepts text from sources other than the URL parser.
    assert_eq!(
        crate::sanitize_gemini_text("hello\u{2028}=> evil\u{2029}end"),
        "hello=> evilend"
    );

    reg.register("app\u{2028}bad\u{2029}x", Arc::new(DummyDriver));
    let root = reg.dispatch_request("gemini://localhost/");
    assert_eq!(root.status, 20);
    assert!(
        !root.body.contains('\u{2028}'),
        "U+2028 leaked in root app link: {:?}",
        root.body
    );
    assert!(
        !root.body.contains('\u{2029}'),
        "U+2029 leaked in root app link: {:?}",
        root.body
    );
    assert!(root.body.contains("=> /apps/appbadx appbadx"));

    let view_body =
        crate::render_view_as_gemtext("app", "line1\u{2028}=> evil1\nline2\u{2029}=> evil2");
    assert!(
        !view_body.contains('\u{2028}') && !view_body.contains('\u{2029}'),
        "render_view_as_gemtext must strip U+2028/U+2029: {view_body:?}"
    );
}
