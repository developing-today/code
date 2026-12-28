//! Integration tests for [`CuratorDeclaration`] parsing/granting and
//! Gemtext [`outline`] extraction (#18845).

use id_platform_gemini::curator::{
    CURATOR_HOLDER, CuratorDeclaration, DeclarationError, GemLink, LINK_KIND, MAX_TITLE_CHARS,
    PAGE_KIND, outline,
};

#[test]
fn curator_declaration_parses_valid_and_rejects_invalid_tables() -> Result<(), String> {
    // Plain viewer with no [curator] table parses to None.
    let none = CuratorDeclaration::from_app_toml("name = \"plain-viewer\"\n")
        .map_err(|err| err.to_string())?;
    assert!(none.is_none());

    // Valid dual-kind declaration.
    let valid_toml = format!(
        "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = 64\n"
    );
    let parsed = CuratorDeclaration::from_app_toml(&valid_toml)
        .map_err(|err| err.to_string())?;
    assert!(parsed.is_some());
    if let Some(decl) = parsed {
        assert_eq!(decl.quota, 64);
        assert_eq!(decl.kinds.len(), 2);
        let grant = decl.grant(9_999, 7);
        assert_eq!(grant.holder, CURATOR_HOLDER);
        assert_eq!(grant.quota, 64);
    }

    // Empty kinds rejected.
    let empty_kinds = "[curator]\nnamespace = \"capsules\"\nkinds = []\nquota = 10\n";
    assert_eq!(
        CuratorDeclaration::from_app_toml(empty_kinds),
        Err(DeclarationError::NoKinds)
    );

    // Unknown kind rejected.
    let bad_kind = "[curator]\nnamespace = \"capsules\"\nkinds = [\"html-page\"]\nquota = 10\n";
    assert_eq!(
        CuratorDeclaration::from_app_toml(bad_kind),
        Err(DeclarationError::UnknownKind("html-page".to_owned()))
    );

    // Zero quota rejected.
    let zero_quota = format!(
        "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\"]\nquota = 0\n"
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(&zero_quota),
        Err(DeclarationError::ZeroQuota)
    );
    Ok(())
}

#[test]
fn gemtext_outline_respects_preformatted_blocks_control_chars_and_title_cap() {
    let empty = outline("just plain prose\nno heading or links");
    assert!(empty.is_empty());
    assert_eq!(empty.link_count(), 0);

    let gemtext = "\
## Subheading before title is ignored
```preformatted
# Not a title
=> gemini://ignored.example/inside-code
```
# Capsule\x07 Home
=> gemini://example.org/a   First Link
=> gemini://example.org/b
=>   \t
# Second H1 is ignored
";
    let parsed = outline(gemtext);
    assert!(!parsed.is_empty());
    assert_eq!(parsed.title.as_deref(), Some("Capsule Home"));
    assert_eq!(parsed.link_count(), 2);
    assert_eq!(
        parsed.links,
        vec![
            GemLink {
                target: "gemini://example.org/a".to_owned(),
                label: Some("First Link".to_owned()),
            },
            GemLink {
                target: "gemini://example.org/b".to_owned(),
                label: None,
            },
        ]
    );

    // Titles longer than MAX_TITLE_CHARS are truncated cleanly.
    let overlong_title = format!("# {}", "x".repeat(MAX_TITLE_CHARS + 32));
    let capped = outline(&overlong_title);
    assert_eq!(
        capped.title.as_ref().map(|title| title.chars().count()),
        Some(MAX_TITLE_CHARS)
    );
}
