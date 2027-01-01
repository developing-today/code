//! Contract tests for `id-platform-gemini::curator` (`CuratorDeclaration`,
//! `outline`, `file_capture`, and `CurationError`) (Refs #18845).
//!
//! # ABI.md Drift Audit (`2027-01-01T05:33:18Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `2cfe223e32b931e0ffd3e8a535d668e84f3c8ea5`.
//!
//! - **Surface**: Pure Rust `id-platform-gemini` contract test suite for `curator`
//!   (`CuratorDeclaration`, `outline`, `file_capture`, `CurationError`); defines no
//!   `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

use std::error::Error;

use id_caps::creation_cap::{CreationCap, CreationLedger, CreationRights};
use id_platform_gemini::curator::{
    CURATOR_HOLDER, CurationError, CuratorDeclaration, DeclarationError, LINK_KIND,
    MAX_CAPTURE_BYTES, MAX_TITLE_CHARS, PAGE_KIND, file_capture, outline,
};

fn build_decl(quota: u64) -> Result<CuratorDeclaration, Box<dyn Error>> {
    let toml = format!(
        "[app]\nid = \"gemini-viewer\"\n\n[curator]\nnamespace = \"gemini/archive\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = {quota}\n"
    );
    let Some(decl) = CuratorDeclaration::from_app_toml(&toml)? else {
        return Err("expected Some(CuratorDeclaration)".into());
    };
    Ok(decl)
}

#[test]
fn declaration_parses_valid_tables_and_rejects_invalid_configs() -> Result<(), Box<dyn Error>> {
    assert_eq!(
        CuratorDeclaration::from_app_toml("[app]\nid = \"plain\"\n")?,
        None
    );

    let full = build_decl(10)?;
    assert_eq!(full.rights, CreationRights::ALL);
    assert_eq!(full.quota, 10);
    let cap = CreationCap::issue(full.grant(5_000, 1))?;
    assert_eq!(cap.holder, CURATOR_HOLDER);
    assert!(full.admits(&cap));

    // Wider quota cap must not be admitted.
    let wider = build_decl(11)?;
    let wider_cap = CreationCap::issue(wider.grant(5_000, 2))?;
    assert!(!full.admits(&wider_cap));

    // Page-only declaration grants OBJECTS right only.
    let page_only_toml =
        format!("[curator]\nnamespace = \"gemini/pages\"\nkinds = [\"{PAGE_KIND}\"]\nquota = 3\n");
    let Some(page_only) = CuratorDeclaration::from_app_toml(&page_only_toml)? else {
        return Err("expected page-only declaration".into());
    };
    assert_eq!(page_only.rights, CreationRights::OBJECTS);

    // Error variants
    assert!(matches!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/x\"\nkinds = []\nquota = 1\n"
        ),
        Err(DeclarationError::NoKinds)
    ));
    assert!(matches!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"gemini/x\"\nkinds = [\"unknown-kind\"]\nquota = 1\n"
        ),
        Err(DeclarationError::UnknownKind(_))
    ));
    assert!(matches!(
        CuratorDeclaration::from_app_toml(&format!(
            "[curator]\nnamespace = \"gemini/x\"\nkinds = [\"{PAGE_KIND}\"]\nquota = 0\n"
        )),
        Err(DeclarationError::ZeroQuota)
    ));
    assert!(matches!(
        CuratorDeclaration::from_app_toml(&format!(
            "[curator]\nnamespace = \"gemini/x\"\nkinds = [\"{PAGE_KIND}\"]\nquota = 1\nextra = true\n"
        )),
        Err(DeclarationError::Toml(_))
    ));
    Ok(())
}

#[test]
fn outline_ignores_preformatted_blocks_strips_controls_and_caps_title_len() {
    let empty = outline("plain text\n## subheading only\n=>   \n");
    assert!(empty.is_empty());
    assert_eq!(empty.link_count(), 0);
    assert_eq!(empty.title, None);

    let long_title = "T".repeat(MAX_TITLE_CHARS + 20);
    let doc = format!(
        "```\n# Ignored Title\n=> gemini://ignored.example/\n```\n# {long_title}\n=> gemini://example.org/a  Label\x07One \n=> /rel.gmi\n"
    );
    let parsed = outline(&doc);
    assert!(!parsed.is_empty());
    assert_eq!(parsed.title.as_deref().map(str::len), Some(MAX_TITLE_CHARS));
    assert_eq!(parsed.link_count(), 2);
    assert_eq!(parsed.links[0].target, "gemini://example.org/a");
    assert_eq!(parsed.links[0].label.as_deref(), Some("LabelOne"));
    assert_eq!(parsed.links[1].target, "/rel.gmi");
    assert_eq!(parsed.links[1].label, None);
}

#[test]
fn file_capture_validates_inputs_and_reports_visible_quota_exhaustion() -> Result<(), Box<dyn Error>>
{
    let decl = build_decl(2)?;
    let cap = CreationCap::issue(decl.grant(5_000, 7))?;
    let mut ledger = CreationLedger::default();

    // Non-gemini URL rejected before drawing quota.
    assert!(matches!(
        file_capture(&mut ledger, &cap, "https://example.org/", b"# Hi\n", 1_000),
        Err(CurationError::NotGemini(_))
    ));

    // Oversized capture rejected before drawing quota.
    let huge = vec![b'a'; MAX_CAPTURE_BYTES + 1];
    assert_eq!(
        file_capture(&mut ledger, &cap, "gemini://example.org/big", &huge, 1_000),
        Err(CurationError::TooLarge {
            bytes: MAX_CAPTURE_BYTES + 1
        })
    );

    // Invalid UTF-8 rejected before drawing quota.
    assert_eq!(
        file_capture(
            &mut ledger,
            &cap,
            "gemini://example.org/bin",
            &[0xFF, 0xFE],
            1_000
        ),
        Err(CurationError::NotUtf8)
    );

    // Quota of 2: files the page (1) + first link (2), then visibly stops on second link.
    let page = b"# Capsule\n=> gemini://example.org/1 One\n=> gemini://example.org/2 Two\n";
    let filing = file_capture(&mut ledger, &cap, "gemini://example.org/", page, 1_000)?;
    assert_eq!(filing.page.title.as_deref(), Some("Capsule"));
    assert_eq!(filing.filed_link_count(), 1);
    assert_eq!(filing.unfiled_links, 1);
    assert_eq!(filing.total_links_seen(), 2);
    assert!(!filing.is_complete());
    assert!(filing.quota_exhausted().is_some());
    Ok(())
}
