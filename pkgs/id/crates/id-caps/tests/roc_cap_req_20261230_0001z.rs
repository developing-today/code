//! Integration tests for `id_caps::roc_cap_req` covering deterministic Roc
//! `CapReq` / `CapResult` source generation, pure-profile omission, and
//! fail-closed validation of unsupported expressions and purity levels.
//!
//! Refs #21984, Refs #4403.

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::PurityLevel;

fn make_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

#[test]
fn cap_req_and_cap_result_are_order_and_duplicate_invariant() -> Result<(), String> {
    let doc_a = make_doc(&["time.now", "random.u64", "time.now"]);
    let doc_b = make_doc(&["random.u64", "time.now"]);

    let req_a = generate_cap_req(&doc_a, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("req_a failed: {err}"))?;
    let req_b = generate_cap_req(&doc_b, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("req_b failed: {err}"))?;
    assert_eq!(req_a, req_b);
    assert!(req_a.contains("Req72616E646F6D2E753634"));
    assert!(req_a.contains("Req74696D652E6E6F77"));

    let res_a = generate_cap_result(&doc_a, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("res_a failed: {err}"))?;
    let res_b = generate_cap_result(&doc_b, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("res_b failed: {err}"))?;
    assert_eq!(res_a, res_b);
    assert!(res_a.contains("Got72616E646F6D2E753634({ value : U64 })"));
    assert!(res_a.contains("Got74696D652E6E6F77({ now : U64 })"));
    assert!(res_a.contains("Refused({ code : Str })"));

    let pair_a = compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("pair_a failed: {err}"))?;
    let pair_b = compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("pair_b failed: {err}"))?;
    assert_eq!(pair_a, pair_b);
    assert!(pair_a.is_some());

    Ok(())
}

#[test]
fn empty_surface_omits_pair_under_l1_pure_and_fails_closed_under_impure() -> Result<(), String> {
    let empty = make_doc(&[]);

    assert_eq!(
        generate_cap_req(&empty, PurityLevel::L1Pure)
            .map_err(|err| format!("pure req failed: {err}"))?,
        ""
    );
    assert_eq!(
        generate_cap_result(&empty, PurityLevel::L1Pure)
            .map_err(|err| format!("pure result failed: {err}"))?,
        ""
    );
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)
            .map_err(|err| format!("pure compose failed: {err}"))?,
        None
    );

    // Non-pure empty surfaces must fail closed rather than emit an empty union.
    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());

    Ok(())
}

#[test]
fn optional_clauses_merge_into_request_surface_and_reject_choice_expressions() -> Result<(), String>
{
    let mut with_optional = make_doc(&["time.now"]);
    with_optional.optional.push(OptionalClause {
        id: String::from("rng"),
        expr: CapExpr::atom("random.u64"),
        degrade_note: None,
    });

    let composed = compose_capability_declarations(&with_optional, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("compose with optional failed: {err}"))?;
    assert!(composed.is_some());
    if let Some(decls) = composed {
        assert!(decls.cap_req.contains("Req72616E646F6D2E753634"));
        assert!(decls.cap_result.contains("Got72616E646F6D2E753634"));
    }

    // Choice expressions (AnyOf) must fail closed in grant-unaware composition.
    let choice_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());

    Ok(())
}

#[test]
fn purity_escalation_and_unknown_providers_fail_closed() {
    // Requesting an impure provider under L1Pure must fail closed.
    let impure_doc = make_doc(&["time.now"]);
    assert!(generate_cap_req(&impure_doc, PurityLevel::L1Pure).is_err());
    assert!(generate_cap_result(&impure_doc, PurityLevel::L1Pure).is_err());
    assert!(compose_capability_declarations(&impure_doc, PurityLevel::L1Pure).is_err());

    // Unknown provider names must be refused before code generation.
    let unknown_doc = make_doc(&["nonexistent.capability.probe"]);
    assert!(generate_cap_req(&unknown_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&unknown_doc, PurityLevel::UnscopedImpure).is_err());

    // Providers without proven scalar result metadata fail closed on compose.
    let http_doc = make_doc(&["http.fetch"]);
    assert!(generate_cap_req(&http_doc, PurityLevel::UnscopedImpure).is_ok());
    assert!(generate_cap_result(&http_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&http_doc, PurityLevel::UnscopedImpure).is_err());
}
