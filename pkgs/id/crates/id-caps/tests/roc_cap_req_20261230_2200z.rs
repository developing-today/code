//! Integration tests for `id_caps::roc_cap_req` closed Roc request/result
//! declaration generation, purity gating, and canonical tag encoding.
//!
//! Refs #21984.

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;

fn make_doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required,
        optional,
    }
}

fn all_of(caps: &[&str]) -> CapRequirementsDoc {
    make_doc(
        CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        Vec::new(),
    )
}

#[test]
fn pure_empty_doc_omits_declarations_while_impure_empty_fails_closed() {
    let empty = all_of(&[]);

    assert_eq!(
        generate_cap_req(&empty, PurityLevel::L1Pure).ok(),
        Some(String::new())
    );
    assert_eq!(
        generate_cap_result(&empty, PurityLevel::L1Pure).ok(),
        Some(String::new())
    );
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure).ok(),
        Some(None)
    );

    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn composed_declarations_expose_canonical_hex_tags_and_helpers() {
    let doc = all_of(&["time.now", "random.u64"]);
    let composed = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure);
    assert!(composed.is_ok());

    let time_cap = CapName::parse("time.now");
    let rand_cap = CapName::parse("random.u64");
    let fetch_cap = CapName::parse("http.fetch");
    assert!(time_cap.is_ok());
    assert!(rand_cap.is_ok());
    assert!(fetch_cap.is_ok());

    if let (Ok(Some(decls)), Ok(time_c), Ok(rand_c), Ok(fetch_c)) =
        (composed, time_cap, rand_cap, fetch_cap)
    {
        assert_eq!(request_tag_name(time_c), "Req74696D652E6E6F77");
        assert_eq!(result_tag_name(time_c), "Got74696D652E6E6F77");
        assert_eq!(request_tag_name(rand_c), "Req72616E646F6D2E753634");
        assert_eq!(result_tag_name(rand_c), "Got72616E646F6D2E753634");

        assert!(decls.has_request_tag(time_c));
        assert!(decls.has_request_tag(rand_c));
        assert!(!decls.has_request_tag(fetch_c));

        assert!(decls.has_result_tag(time_c));
        assert!(decls.has_result_tag(rand_c));
        assert!(!decls.has_result_tag(fetch_c));

        assert!(decls.cap_result.contains("Refused({ code : Str })"));
    } else {
        assert!(
            false,
            "expected composed declarations and valid CapName parses"
        );
    }
}

#[test]
fn optional_clauses_merge_deterministically_regardless_of_declaration_order() {
    let doc_a = make_doc(
        CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("time.now")]),
        vec![OptionalClause {
            id: "net".to_string(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: Some("offline mode".to_string()),
        }],
    );
    let doc_b = all_of(&["http.fetch", "time.now"]);

    let req_a = generate_cap_req(&doc_a, PurityLevel::UnscopedImpure);
    let req_b = generate_cap_req(&doc_b, PurityLevel::UnscopedImpure);
    assert!(req_a.is_ok());
    assert!(req_b.is_ok());
    if let (Ok(a), Ok(b)) = (req_a, req_b) {
        assert_eq!(a, b);
        assert_eq!(a.lines().filter(|l| l.starts_with("    Req")).count(), 2);
    }
}

#[test]
fn choice_expressions_and_unknown_or_probe_providers_fail_closed() {
    let any_doc = make_doc(
        CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    assert!(generate_cap_req(&any_doc, PurityLevel::UnscopedImpure).is_err());

    let prefer_doc = make_doc(
        CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    assert!(generate_cap_req(&prefer_doc, PurityLevel::UnscopedImpure).is_err());

    let unknown_doc = all_of(&["nonexistent.capability"]);
    assert!(generate_cap_req(&unknown_doc, PurityLevel::UnscopedImpure).is_err());

    let probe_doc = all_of(&["RegistryProbe"]);
    assert!(generate_cap_req(&probe_doc, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn purity_ceiling_and_missing_result_schema_never_emit_partial_pairs() {
    let time_doc = all_of(&["time.now"]);
    assert!(generate_cap_req(&time_doc, PurityLevel::L1Pure).is_err());
    assert!(compose_capability_declarations(&time_doc, PurityLevel::L1Pure).is_err());

    let fetch_doc = all_of(&["http.fetch"]);
    let fetch_req = generate_cap_req(&fetch_doc, PurityLevel::UnscopedImpure);
    assert!(fetch_req.is_ok());
    if let Ok(src) = fetch_req {
        assert!(src.contains("url : Str"));
    }
    assert!(generate_cap_result(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
}
