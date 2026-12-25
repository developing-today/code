#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_platform_gemini::curator::{
    CURATOR_HOLDER, CuratorDeclaration, LINK_KIND, MAX_CAPTURE_BYTES, MAX_LINKS_PER_PAGE,
    MAX_TITLE_CHARS, PAGE_KIND, outline,
};

#[test]
fn curator_declaration_and_outline_extraction() {
    assert_eq!(CURATOR_HOLDER, "gemini-viewer");
    assert_eq!(PAGE_KIND, "gemini-page");
    assert_eq!(LINK_KIND, "gemini-link");
    assert_eq!(MAX_CAPTURE_BYTES, 1024 * 1024);
    assert_eq!(MAX_LINKS_PER_PAGE, 256);
    assert_eq!(MAX_TITLE_CHARS, 256);

    assert_eq!(
        CuratorDeclaration::from_app_toml("[app]\nid = \"plain\"\n").unwrap(),
        None
    );

    let toml = r#"
[curator]
namespace = "capsules"
kinds = ["gemini-page", "gemini-link"]
quota = 50
"#;
    let decl = CuratorDeclaration::from_app_toml(toml).unwrap().unwrap();
    let _grant = decl.grant(10_000, 7);

    let parsed = outline(
        "# Capsule Home
=> gemini://example.com/a Link A
Body line
",
    );
    assert_eq!(parsed.title.as_deref(), Some("Capsule Home"));
    assert_eq!(parsed.links.len(), 1);
    assert_eq!(parsed.links[0].target, "gemini://example.com/a");
}
