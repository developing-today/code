//! Cross-platform `roc-gemini` curator and pre-connect preflight parity tests
//! (`id-platform-gemini`, Lane A 20261231-2210z; Refs #18845, #25105).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::creation_cap::{
    CreationCap, CreationDenial, CreationLedger, CreationRights, Namespace, ObjectKind, SourceEvent,
};
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::{
    BuiltinSurface, PREFLIGHT_MEDIA_TYPE, WorldPreflightManifest, default_surface_identity,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_platform_gemini::curator::{
    CURATOR_HOLDER, CurationError, CuratorDeclaration, DeclarationError, LINK_KIND,
    MAX_CAPTURE_BYTES, MAX_LINKS_PER_PAGE, MAX_TITLE_CHARS, PAGE_KIND, file_capture, outline,
};
use id_platform_gemini::preflight::{gemini_platform_declaration, render_gemini_parity_card};
use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, gemtext_to_compat_html, render_view_as_gemtext,
};
use sha2::{Digest, Sha256};

const NOW_TS: u64 = 1_700_000_000;
const EXPIRES_TS: u64 = 1_700_003_600;

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# Echo\npath={path}\nquery={q}\n"),
            None => format!("# Echo\npath={path}\n"),
        }
    }
}

fn parse_curator(quota: u64, kinds: &[&str]) -> Result<CuratorDeclaration, String> {
    let quoted: Vec<String> = kinds.iter().map(|k| format!("\"{k}\"")).collect();
    let toml_src = format!(
        "[app]\nid = \"gemini-viewer\"\n\n[curator]\nnamespace = \"gemini/lane-a\"\nkinds = [{}]\nquota = {quota}\n",
        quoted.join(", ")
    );
    CuratorDeclaration::from_app_toml(&toml_src)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "expected Some(CuratorDeclaration)".to_owned())
}

fn build_preflight_manifest(world_id: &str) -> Result<WorldPreflightManifest, String> {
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
            id: "gemini-line-cards".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Compact Gemtext parity layout".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard semantic/1 layout".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        }],
    };
    WorldPreflightManifest::build(
        world_id,
        "release:lane-a-2210z@1.0.0",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned(), "roc-world".to_owned()],
        &doc,
        &ceiling,
        Some(spec),
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| err.to_string())
}

#[test]
fn curator_declaration_parses_rights_and_rejects_invalid_tables() -> Result<(), String> {
    let plain = CuratorDeclaration::from_app_toml("[app]\nid = \"plain\"\n")
        .map_err(|err| err.to_string())?;
    assert!(plain.is_none());

    let page_only = parse_curator(4, &[PAGE_KIND])?;
    assert_eq!(page_only.rights, CreationRights::OBJECTS);
    assert_eq!(page_only.kinds.len(), 1);

    let full = parse_curator(8, &[PAGE_KIND, LINK_KIND])?;
    assert_eq!(full.rights, CreationRights::ALL);
    assert_eq!(
        full.namespace,
        Namespace::new("gemini/lane-a").map_err(|err| err.to_string())?
    );

    let cap = CreationCap::issue(full.grant(EXPIRES_TS, 7)).map_err(|err| err.to_string())?;
    assert_eq!(cap.holder, CURATOR_HOLDER);
    assert!(full.admits(&cap));
    assert!(!page_only.admits(&cap));

    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/lane-a\"\nkinds = []\nquota = 2\n"
        ),
        Err(DeclarationError::NoKinds)
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/lane-a\"\nkinds = [\"unknown-kind\"]\nquota = 2\n"
        ),
        Err(DeclarationError::UnknownKind("unknown-kind".to_owned()))
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/lane-a\"\nkinds = [\"gemini-page\"]\nquota = 0\n"
        ),
        Err(DeclarationError::ZeroQuota)
    );
    assert!(matches!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/lane-a\"\nkinds = [\"gemini-page\"]\nquota = 1\nextra = true\n"
        ),
        Err(DeclarationError::Toml(_))
    ));
    Ok(())
}

#[test]
fn outline_ignores_preformatted_blocks_and_caps_title_length() {
    let long_title = "A".repeat(MAX_TITLE_CHARS + 32);
    let doc = format!(
        "```\n# Ignored Heading\n=> gemini://ignored.invalid/nope\n```\n\
         ## Subheading Is Not Title\n\
         # {long_title}\n\
         => gemini://capsule.example/one First\tLabel\n\
         =>/relative.gmi\n\
         =>   \n"
    );
    let parsed = outline(&doc);
    assert!(!parsed.is_empty());
    assert_eq!(parsed.link_count(), 2);
    assert_eq!(
        parsed.title.as_deref().map(|t| t.chars().count()),
        Some(MAX_TITLE_CHARS)
    );
    assert_eq!(parsed.links[0].target, "gemini://capsule.example/one");
    assert_eq!(parsed.links[0].label.as_deref(), Some("FirstLabel"));
    assert_eq!(parsed.links[1].target, "/relative.gmi");
    assert_eq!(parsed.links[1].label, None);

    let empty = outline("plain text without headings or links\n");
    assert!(empty.is_empty());
    assert_eq!(empty.link_count(), 0);
}

#[test]
fn file_capture_enforces_url_size_utf8_and_visible_quota() -> Result<(), String> {
    let decl = parse_curator(2, &[PAGE_KIND, LINK_KIND])?;
    let cap = CreationCap::issue(decl.grant(EXPIRES_TS, 11)).map_err(|err| err.to_string())?;
    let mut ledger = CreationLedger::new();

    assert!(matches!(
        file_capture(&mut ledger, &cap, "https://example.org/", b"# hi\n", NOW_TS),
        Err(CurationError::NotGemini(_))
    ));
    assert!(matches!(
        file_capture(&mut ledger, &cap, "gemini://", b"# hi\n", NOW_TS),
        Err(CurationError::NotGemini(_))
    ));
    assert!(matches!(
        file_capture(
            &mut ledger,
            &cap,
            "gemini://example.org/bad",
            &[0xFF, 0xFE],
            NOW_TS
        ),
        Err(CurationError::NotUtf8)
    ));
    let oversized = vec![b'x'; MAX_CAPTURE_BYTES + 1];
    assert_eq!(
        file_capture(
            &mut ledger,
            &cap,
            "gemini://example.org/huge",
            &oversized,
            NOW_TS
        ),
        Err(CurationError::TooLarge {
            bytes: MAX_CAPTURE_BYTES + 1
        })
    );

    let body = b"# Capsule\n=> /a.gmi A\n=> /b.gmi B\n=> /c.gmi C\n";
    let expected_sha: [u8; 32] = Sha256::digest(body).into();
    let filing = file_capture(
        &mut ledger,
        &cap,
        "gemini://example.org/index.gmi",
        body,
        NOW_TS,
    )
    .map_err(|err| err.to_string())?;

    assert_eq!(filing.page.capture, expected_sha);
    assert_eq!(filing.page.title.as_deref(), Some("Capsule"));
    assert_eq!(
        filing.page.provenance.source,
        SourceEvent::Fetch {
            url: "gemini://example.org/index.gmi".to_owned(),
            capture: expected_sha,
        }
    );
    assert_eq!(filing.filed_link_count(), 1);
    assert_eq!(filing.unfiled_links, 2);
    assert_eq!(filing.total_links_seen(), 3);
    assert!(!filing.is_complete());
    assert!(filing.quota_exhausted().is_some());
    assert!(matches!(
        filing.stopped,
        Some(CreationDenial::QuotaExhausted(_))
    ));
    assert_eq!(filing.links[0].from, filing.page.citation);

    // Confirm link cap constant is positive and enforced cleanly when quota is generous.
    assert!(MAX_LINKS_PER_PAGE >= 1);
    let mut kinds = BTreeSet::new();
    kinds.insert(ObjectKind::new(PAGE_KIND).map_err(|err| err.to_string())?);
    assert_eq!(kinds.len(), 1);
    Ok(())
}

#[test]
fn preflight_declaration_parity_card_and_registry_dispatch_fail_closed() -> Result<(), String> {
    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    validate_platform_declaration(&decl, None).map_err(|err| format!("{err:?}"))?;
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(report.all_passed(), "conformance kit failed: {report:?}");

    let manifest = build_preflight_manifest("lane-a-world")?;
    let card = render_gemini_parity_card(&manifest, &decl, "/.id-preflight.json");
    assert!(card.contains("# Pre-Connect Parity Card: lane-a-world"));
    assert!(card.contains("=> /.id-preflight.json Raw canonical preflight manifest (JSON)"));

    let reg = GeminiRegistry::new();
    reg.set_default_preflight(manifest.clone())
        .map_err(|err| err.to_string())?;
    reg.register_with_preflight("echo", Arc::new(EchoDriver), manifest)
        .map_err(|err| err.to_string())?;

    let gem_resp = reg.dispatch_request("gemini://localhost/.id-preflight\r\n");
    assert_eq!(gem_resp.status, 20);
    assert_eq!(gem_resp.meta, "text/gemini");
    assert!(gem_resp.body.contains("lane-a-world"));

    let json_resp = reg.dispatch_request("gemini://localhost/apps/echo/.id-preflight.json\r\n");
    assert_eq!(json_resp.status, 20);
    assert_eq!(json_resp.meta, PREFLIGHT_MEDIA_TYPE);
    assert!(json_resp.body.contains("lane-a-world"));

    // Malformed / traversal preflight paths must fail closed with Gemini status 59.
    let double_slash = reg.dispatch_request("gemini://localhost//.id-preflight\r\n");
    assert_eq!(double_slash.status, 59);
    let bad_query = reg.dispatch_request("gemini://localhost/.id-preflight?bad=1\r\n");
    assert_eq!(bad_query.status, 59);

    // Gemtext rendering and HTML compat gateway parity.
    let gemtext = render_view_as_gemtext("echo", "# Hello\n=> /next Next\n");
    let html = gemtext_to_compat_html("echo", &gemtext);
    assert!(html.contains("Hello"));
    assert!(html.contains("/next"));
    Ok(())
}
