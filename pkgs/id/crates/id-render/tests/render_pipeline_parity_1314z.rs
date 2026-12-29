//! Cross-platform semantic markup parsing, validation, and web/native/GUI
//! table parity tests for `id-render` (Refs #5855, Refs #7918).

use std::collections::BTreeSet;

use id_render::gui_table::{DEFAULT_STATES, STATE_SETS, state_set};
use id_render::native_table::{CONTROL_ROWS, PLATFORMS, control_row, is_platform};
use id_render::vocabulary::{
    CONDITIONAL, PREDICATE_ATTRS, PRESENTATION_ATTRS, REGISTRY, UNIVERSAL_ATTRS, lookup,
    nearest_names,
};
use id_render::web_table::{ELEMENT_ROWS, element_row};
use id_render::{parse, parse_and_validate, validate};

#[test]
fn parse_and_validate_accepts_minimal_semantic_document_and_rejects_unknown_elements() {
    let valid_src = "<document version=\"1\">\n  <page title=\"Parity\">\n    <text>hello roc</text>\n  </page>\n</document>\n";
    let parsed = parse(valid_src);
    assert!(parsed.is_ok());
    if let Ok(doc) = parsed {
        assert_eq!(doc.version(), Some("1"));
        assert!(validate(&doc).is_ok());
    }

    let validated = parse_and_validate(valid_src);
    assert!(validated.is_ok());

    let invalid_src = "<document version=\"1\">\n  <unknown-widget-1314z>oops</unknown-widget-1314z>\n</document>\n";
    let invalid = parse_and_validate(invalid_src);
    assert!(invalid.is_err());
}

#[test]
fn cross_target_element_and_control_tables_stay_aligned_with_vocabulary() {
    let mut vocab_names = BTreeSet::new();
    for spec in REGISTRY {
        assert!(vocab_names.insert(spec.name));
        assert!(lookup(spec.name).is_some());
    }
    assert_eq!(CONDITIONAL, "conditional");
    assert!(!UNIVERSAL_ATTRS.is_empty());
    assert!(!PRESENTATION_ATTRS.is_empty());
    assert!(!PREDICATE_ATTRS.is_empty());

    let mut web_kinds = BTreeSet::new();
    for row in ELEMENT_ROWS {
        assert!(web_kinds.insert(row.kind));
        assert_eq!(element_row(row.kind).map(|r| r.tag), Some(row.tag));
    }

    let mut native_kinds = BTreeSet::new();
    for row in CONTROL_ROWS {
        assert!(native_kinds.insert(row.kind));
        if let Some(found) = control_row(row.kind) {
            for &platform in PLATFORMS {
                assert!(is_platform(platform));
                assert!(!found.control_on(platform).is_empty());
            }
        }
    }
}

#[test]
fn gui_state_sets_and_nearest_name_diagnostics_stay_deterministic() {
    let mut gui_kinds = BTreeSet::new();
    for &(kind, states) in STATE_SETS {
        assert!(gui_kinds.insert(kind));
        assert_eq!(state_set(kind), states);
        assert!(states.contains(&"default"));
    }
    assert_eq!(state_set("unregistered-kind-1314z"), DEFAULT_STATES);

    let suggestions_a = nearest_names("tex");
    let suggestions_b = nearest_names("tex");
    assert_eq!(suggestions_a, suggestions_b);
    assert!(!suggestions_a.is_empty());
}
