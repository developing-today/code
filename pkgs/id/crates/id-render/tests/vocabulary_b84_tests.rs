#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::vocabulary` (Refs #10192).

use id_render::vocabulary::{
    CONDITIONAL, CONDITIONAL_EMBELLISHMENT, NAME_VALUED_ATTRS, PREDICATE_ATTRS, PRESENTATION_ATTRS,
    REGISTRY, UNIVERSAL_ATTRS, is_embellishment, lookup, nearest_names,
};
use id_render::{Element, Span};

#[test]
fn vocabulary_registry_lookup_finds_document_and_rejects_unknown() {
    assert!(!REGISTRY.is_empty());
    let doc = lookup("document").expect("document spec");
    assert_eq!(doc.role, "document");
    assert!(doc.required.contains(&"version"));
    assert!(lookup("does-not-exist").is_none());
}

#[test]
fn vocabulary_attribute_sets_and_nearest_names_work() {
    assert!(UNIVERSAL_ATTRS.contains(&"assert"));
    assert!(PRESENTATION_ATTRS.contains(&"class"));
    assert!(NAME_VALUED_ATTRS.contains(&"bind"));
    assert_eq!(CONDITIONAL, "conditional");
    assert!(PREDICATE_ATTRS.contains(&"target"));
    assert!(!nearest_names("buton").is_empty());
}

#[test]
fn is_embellishment_identifies_text_and_raw_css_only() {
    assert!(CONDITIONAL_EMBELLISHMENT.contains(&"text"));
    let text_el = Element {
        name: "text".to_owned(),
        attrs: Vec::new(),
        children: Vec::new(),
        span: Span::default(),
    };
    assert!(is_embellishment(&text_el));

    let raw_css = Element {
        name: "raw".to_owned(),
        attrs: vec![("kind".to_owned(), Some("css".to_owned()))],
        children: Vec::new(),
        span: Span::default(),
    };
    assert!(is_embellishment(&raw_css));

    let page_el = Element {
        name: "page".to_owned(),
        attrs: Vec::new(),
        children: Vec::new(),
        span: Span::default(),
    };
    assert!(!is_embellishment(&page_el));
}
