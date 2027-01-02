//! Offline-replay verification tests for `id_cli::commands::graph_query`.
//!
//! Covers `serde(deny_unknown_fields)` rejection on `GraphQuerySpec`,
//! `JoinPatternSpec`, `TypedTermSpec`, `RefTermSpec`, and `SortSpec`, plus
//! deterministic round-trip serialization of `TermSpec` and default sort
//! direction without panicking paths.

use id_cli::commands::graph_query::{
    GraphQuerySpec, JoinPatternSpec, RefTermSpec, SortSpec, TermPatternSpec, TermSpec,
    TypedTermSpec,
};
use id_store::graph_query_ir::SortDirection;

#[test]
fn test_graph_query_spec_scan_rejects_unknown_fields() {
    let raw = r#"{"kind":"scan","graph":"0000","extra":true}"#;
    assert!(serde_json::from_str::<GraphQuerySpec>(raw).is_err());
}

#[test]
fn test_graph_query_spec_join_rejects_unknown_fields() {
    let raw = r#"{"kind":"join","patterns":[],"projection":[],"unexpected":1}"#;
    assert!(serde_json::from_str::<GraphQuerySpec>(raw).is_err());
}

#[test]
fn test_join_pattern_spec_rejects_unknown_fields() {
    let raw = r#"{"graph":null,"subject":null,"predicate":null,"object":null,"extra":1}"#;
    assert!(serde_json::from_str::<JoinPatternSpec>(raw).is_err());
}

#[test]
fn test_typed_and_ref_term_specs_reject_unknown_fields() {
    let bad_typed = r#"{"type_tag":1,"text":"hi","extra":2}"#;
    assert!(serde_json::from_str::<TypedTermSpec>(bad_typed).is_err());

    let bad_ref = r#"{"digest":"00","extra":"x"}"#;
    assert!(serde_json::from_str::<RefTermSpec>(bad_ref).is_err());
}

#[test]
fn test_sort_spec_defaults_to_asc_and_rejects_unknown_fields() {
    let parsed: Result<SortSpec, _> = serde_json::from_str(r#"{"variable":"x"}"#);
    assert!(matches!(
        parsed,
        Ok(SortSpec {
            direction: SortDirection::Asc,
            ..
        })
    ));

    let bad = r#"{"variable":"x","direction":"asc","extra":true}"#;
    assert!(serde_json::from_str::<SortSpec>(bad).is_err());
}

#[test]
fn test_term_spec_round_trips_deterministically() {
    let spec = TermSpec::Typed(TypedTermSpec {
        type_tag: 42,
        text: Some("alpha".to_owned()),
        hex: None,
    });
    let json_a = serde_json::to_string(&spec);
    let decoded = json_a
        .as_deref()
        .ok()
        .and_then(|s| serde_json::from_str::<TermSpec>(s).ok());
    assert_eq!(decoded, Some(spec));

    let var_json = r#"{"var":"s"}"#;
    assert!(matches!(
        serde_json::from_str::<TermPatternSpec>(var_json),
        Ok(TermPatternSpec::Var(_))
    ));
}
