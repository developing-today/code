//! Integration contract tests for `id-render` cross-platform translatability
//! family table and core AST/diagnostic primitives (`Refs #5849`, `Refs #5855`,
//! `Refs #7918`).

use id_render::translatability::{PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT};
use id_render::{BuildError, Element, Span};

#[test]
fn platform_family_matrix_dimensions_and_identifiers_are_pinned() {
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(
        TOTAL_CELL_COUNT,
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT
    );
    assert_eq!(PlatformFamily::ALL.len(), PlatformFamily::COUNT);

    let expected = [
        (PlatformFamily::WebHtml, 0, "web-html"),
        (PlatformFamily::Wasm, 1, "wasm"),
        (PlatformFamily::NativeGui, 2, "native-gui"),
        (PlatformFamily::TerminalTui, 3, "terminal-tui"),
        (PlatformFamily::PlainStdio, 4, "plain-stdio"),
        (PlatformFamily::Gemini, 5, "gemini"),
        (PlatformFamily::Gopher, 6, "gopher"),
    ];
    for (family, idx, label) in expected {
        assert_eq!(PlatformFamily::ALL[idx], family);
        assert_eq!(family.index(), idx);
        assert_eq!(family.as_str(), label);
    }
}

#[test]
fn element_attribute_lookup_and_build_error_positions_hold() {
    let err = BuildError::new("unexpected closing tag", 4, 15);
    assert_eq!(err.message, "unexpected closing tag");
    assert_eq!(err.line, 4);
    assert_eq!(err.col, 15);

    let element = Element {
        name: String::from("button"),
        attrs: vec![
            (String::from("disabled"), None),
            (String::from("id"), Some(String::from("submit-btn"))),
        ],
        children: Vec::new(),
        span: Span { line: 2, col: 3 },
    };

    assert!(element.has_attr("disabled"));
    assert_eq!(element.attr("disabled"), None);
    assert!(element.has_attr("id"));
    assert_eq!(element.attr("id"), Some("submit-btn"));
    assert!(!element.has_attr("aria-label"));
    assert_eq!(element.attr("aria-label"), None);
}
