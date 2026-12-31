//! Integration tests for `id_caps::roc_cap_req` (Refs #21984).
//!
//! Verifies closed Roc `CapReq` and `CapResult` declaration generation,
//! pure-profile omission vs non-pure empty refusal, order/duplicate invariance,
//! fail-closed handling of scoped/choice/unsupported expressions, and atomic
//! pair composition.

use std::collections::BTreeMap;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause, ParamVal,
};
use id_caps::roc_cap_req::{
    RocCapabilityDeclarations, compose_capability_declarations, generate_cap_req,
    generate_cap_result,
};
use id_caps::world_caps::PurityLevel;

fn doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required,
        optional,
    }
}

fn conjunctive_doc(caps: &[&str]) -> CapRequirementsDoc {
    doc(
        CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        Vec::new(),
    )
}

#[test]
fn pure_empty_surface_omits_modules_while_impure_empty_fails_closed() {
    let empty = conjunctive_doc(&[]);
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

    // Non-pure empty surfaces must fail closed rather than fabricate an empty ABI.
    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn generate_cap_req_is_order_and_duplicate_invariant_and_includes_optional_clauses() {
    let a = conjunctive_doc(&["time.now", "random.u64", "time.now"]);
    let b = conjunctive_doc(&["random.u64", "time.now"]);

    let req_a = generate_cap_req(&a, PurityLevel::UnscopedImpure);
    let req_b = generate_cap_req(&b, PurityLevel::UnscopedImpure);
    match (req_a, req_b) {
        (Ok(sa), Ok(sb)) => {
            assert_eq!(sa, sb);
            assert!(sa.contains("Req72616E646F6D2E753634"));
            assert!(sa.contains("Req74696D652E6E6F77"));
        }
        other => assert!(false, "expected matching generated CapReq, got {other:?}"),
    }

    // Optional providers remain in the generated request surface.
    let with_opt = doc(
        CapExpr::AllOf(vec![CapExpr::atom("time.now")]),
        vec![OptionalClause {
            id: "net".to_string(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: Some("offline mode".to_string()),
        }],
    );
    match generate_cap_req(&with_opt, PurityLevel::UnscopedImpure) {
        Ok(src) => {
            assert!(src.contains("Req687474702E6665746368({ url : Str })"));
            assert!(src.contains("Req74696D652E6E6F77"));
        }
        Err(err) => assert!(false, "generate_cap_req with optional clause failed: {err}"),
    }
}

#[test]
fn compose_capability_declarations_returns_atomic_pair_or_fails_closed() {
    let supported = conjunctive_doc(&["time.now", "random.u64"]);
    match compose_capability_declarations(&supported, PurityLevel::UnscopedImpure) {
        Ok(Some(RocCapabilityDeclarations {
            cap_req,
            cap_result,
        })) => {
            assert!(cap_req.contains("CapReq := ["));
            assert!(cap_req.contains("Req72616E646F6D2E753634"));
            assert!(cap_req.contains("Req74696D652E6E6F77"));
            assert!(cap_result.contains("CapResult := ["));
            assert!(cap_result.contains("Got72616E646F6D2E753634({ value : U64 })"));
            assert!(cap_result.contains("Got74696D652E6E6F77({ now : U64 })"));
            assert!(cap_result.contains("Refused({ code : Str })"));
        }
        other => assert!(
            false,
            "expected Some(RocCapabilityDeclarations), got {other:?}"
        ),
    }

    // Provider without a proven scalar result schema never yields a partial pair.
    let no_result_schema = conjunctive_doc(&["time.now", "http.fetch"]);
    assert!(generate_cap_req(&no_result_schema, PurityLevel::UnscopedImpure).is_ok());
    assert!(generate_cap_result(&no_result_schema, PurityLevel::UnscopedImpure).is_err());
    assert!(
        compose_capability_declarations(&no_result_schema, PurityLevel::UnscopedImpure).is_err()
    );
}

#[test]
fn scoped_choice_unknown_and_purity_exceeding_declarations_fail_closed() {
    // Impure provider under L1Pure fails closed.
    let impure_under_pure = conjunctive_doc(&["time.now"]);
    assert!(generate_cap_req(&impure_under_pure, PurityLevel::L1Pure).is_err());
    assert!(compose_capability_declarations(&impure_under_pure, PurityLevel::L1Pure).is_err());

    // Scoped capability atom fails closed in unscoped composer.
    let mut params = BTreeMap::new();
    params.insert("max_bytes".to_string(), ParamVal::Int(1024));
    let scoped = doc(CapExpr::atom_with_params("http.fetch", params), Vec::new());
    assert!(generate_cap_req(&scoped, PurityLevel::UnscopedImpure).is_err());

    // AnyOf and Prefer choice combinators fail closed in conjunctive composer.
    let any_of = doc(
        CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    let prefer = doc(
        CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    assert!(generate_cap_req(&any_of, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_req(&prefer, PurityLevel::UnscopedImpure).is_err());

    // Unknown and test-only probe names fail closed.
    assert!(
        generate_cap_req(
            &conjunctive_doc(&["RegistryProbe"]),
            PurityLevel::UnscopedImpure
        )
        .is_err()
    );
    assert!(
        generate_cap_req(
            &conjunctive_doc(&["not.a.real.cap"]),
            PurityLevel::UnscopedImpure
        )
        .is_err()
    );
}
