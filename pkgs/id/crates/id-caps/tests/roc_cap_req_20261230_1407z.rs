//! Integration tests for `id_caps::roc_cap_req` (#21984).

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;

fn doc_all_of(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

#[test]
fn pure_empty_doc_omits_declarations_and_impure_empty_fails_closed() {
    let empty = doc_all_of(&[]);

    assert_eq!(
        generate_cap_req(&empty, PurityLevel::L1Pure)
            .ok()
            .as_deref(),
        Some("")
    );
    assert_eq!(
        generate_cap_result(&empty, PurityLevel::L1Pure)
            .ok()
            .as_deref(),
        Some("")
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
fn request_and_result_tag_names_are_hex_encoded_and_distinct() {
    let time_now = CapName::parse("time.now");
    let random_u64 = CapName::parse("random.u64");
    assert!(time_now.is_ok());
    assert!(random_u64.is_ok());

    if let (Ok(t), Ok(r)) = (time_now, random_u64) {
        assert_eq!(request_tag_name(t), "Req74696D652E6E6F77");
        assert_eq!(result_tag_name(t), "Got74696D652E6E6F77");
        assert_eq!(request_tag_name(r), "Req72616E646F6D2E753634");
        assert_eq!(result_tag_name(r), "Got72616E646F6D2E753634");
        assert_ne!(request_tag_name(t), request_tag_name(r));
        assert_ne!(result_tag_name(t), result_tag_name(r));
    }
}

#[test]
fn declaration_output_is_canonical_independent_of_input_order() {
    let forward = doc_all_of(&["time.now", "random.u64"]);
    let reversed = doc_all_of(&["random.u64", "time.now"]);

    let pair_a = compose_capability_declarations(&forward, PurityLevel::UnscopedImpure);
    let pair_b = compose_capability_declarations(&reversed, PurityLevel::UnscopedImpure);
    assert!(pair_a.is_ok());
    assert!(pair_b.is_ok());

    if let (Ok(Some(a)), Ok(Some(b))) = (pair_a, pair_b) {
        assert_eq!(a, b);
        assert!(a.cap_result.contains("Refused({ code : Str })"));
        if let (Ok(t), Ok(r)) = (CapName::parse("time.now"), CapName::parse("random.u64")) {
            assert!(a.has_request_tag(t));
            assert!(a.has_result_tag(t));
            assert!(a.has_request_tag(r));
            assert!(a.has_result_tag(r));
        }
    }
}

#[test]
fn choice_expressions_unknown_caps_and_purity_violations_fail_closed() {
    let choice_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());

    let unknown_doc = doc_all_of(&["nonexistent.provider"]);
    assert!(generate_cap_req(&unknown_doc, PurityLevel::UnscopedImpure).is_err());

    let impure_doc = doc_all_of(&["time.now"]);
    assert!(generate_cap_req(&impure_doc, PurityLevel::L1Pure).is_err());
    assert!(generate_cap_result(&impure_doc, PurityLevel::L1Pure).is_err());
}
