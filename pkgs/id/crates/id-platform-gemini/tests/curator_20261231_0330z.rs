//! Additive contract tests for `id_platform_gemini::curator` (Refs #18845).

use id_caps::creation_cap::{CreationCap, CreationRights, Namespace, ObjectKind};
use id_platform_gemini::curator::{
    CURATOR_HOLDER, CuratorDeclaration, DeclarationError, GemLink, LINK_KIND, MAX_CAPTURE_BYTES,
    MAX_LINKS_PER_PAGE, MAX_TITLE_CHARS, PAGE_KIND, outline,
};

#[test]
fn curator_declaration_parses_app_toml_and_rejects_invalid_tables()
-> Result<(), Box<dyn std::error::Error>> {
    // No [curator] table => plain viewer (Ok(None)).
    assert_eq!(
        CuratorDeclaration::from_app_toml("name = \"viewer\"\n")?,
        None
    );

    // Valid [curator] table derives OBJECTS | LINKS rights and grant metadata.
    let toml_src = r#"
[curator]
namespace = "research"
kinds = ["gemini-page", "gemini-link"]
quota = 25
"#;
    let parsed = CuratorDeclaration::from_app_toml(toml_src)?;
    let Some(decl) = parsed else {
        assert!(parsed.is_some());
        return Ok(());
    };
    assert_eq!(decl.namespace, Namespace::new("research")?);
    assert_eq!(decl.quota, 25);
    assert!(decl.kinds.contains(&ObjectKind::new(PAGE_KIND)?));
    assert!(decl.kinds.contains(&ObjectKind::new(LINK_KIND)?));
    assert_eq!(
        decl.rights,
        CreationRights::OBJECTS.union(CreationRights::LINKS)
    );

    let grant = decl.grant(9_999, 42);
    assert_eq!(grant.holder, CURATOR_HOLDER);
    assert_eq!(grant.quota, 25);
    assert_eq!(grant.expires_at, 9_999);
    assert_eq!(grant.nonce, 42);

    // Matching issued cap is admitted; wider quota or wrong holder is refused.
    let good_cap = CreationCap::issue(grant)?;
    assert!(decl.admits(&good_cap));

    let wide_cap = CreationCap {
        quota: 26,
        ..good_cap.clone()
    };
    assert!(!decl.admits(&wide_cap));

    let wrong_holder = CreationCap {
        holder: "other-app".to_owned(),
        ..good_cap
    };
    assert!(!decl.admits(&wrong_holder));

    // Error paths: NoKinds, UnknownKind, ZeroQuota, and unknown TOML fields.
    assert_eq!(
        CuratorDeclaration::from_app_toml("[curator]\nnamespace = \"r\"\nkinds = []\nquota = 1\n"),
        Err(DeclarationError::NoKinds)
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"r\"\nkinds = [\"unknown-kind\"]\nquota = 1\n"
        ),
        Err(DeclarationError::UnknownKind("unknown-kind".to_owned()))
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"r\"\nkinds = [\"gemini-page\"]\nquota = 0\n"
        ),
        Err(DeclarationError::ZeroQuota)
    );
    assert!(matches!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"r\"\nkinds = [\"gemini-page\"]\nquota = 1\nextra = true\n"
        ),
        Err(DeclarationError::Toml(_))
    ));
    Ok(())
}

#[test]
fn gemtext_outline_skips_preformatted_blocks_and_scrubs_control_chars() {
    assert_eq!(MAX_CAPTURE_BYTES, 1024 * 1024);
    assert_eq!(MAX_LINKS_PER_PAGE, 256);
    assert_eq!(MAX_TITLE_CHARS, 256);

    assert!(outline("").is_empty());

    let doc = concat!(
        "```\n",
        "# Not A Heading\n",
        "=> gemini://ignored.example/pre Ignored\n",
        "```\n",
        "# Real\x07 Title\n",
        "=> gemini://example.org/a   First\tLabel\n",
        "=> gemini://example.org/b\n",
        "=>   \n",
        "## Secondary Heading\n",
    );
    let out = outline(doc);
    assert!(!out.is_empty());
    assert_eq!(out.title.as_deref(), Some("Real Title"));
    assert_eq!(out.link_count(), 2);
    assert_eq!(
        out.links,
        vec![
            GemLink {
                target: "gemini://example.org/a".to_owned(),
                label: Some("FirstLabel".to_owned()),
            },
            GemLink {
                target: "gemini://example.org/b".to_owned(),
                label: None,
            },
        ]
    );
}
