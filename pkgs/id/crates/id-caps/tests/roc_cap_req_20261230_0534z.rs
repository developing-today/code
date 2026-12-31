//! Integration regression tests for `id_caps::roc_cap_req` (#21984).
//!
//! Verifies order-independent closed Roc `CapReq` / `CapResult` generation,
//! pure-platform empty-surface omission vs. impure empty-surface refusal,
//! purity ceiling enforcement, refusal of choice expressions, and atomic
//! pair composition (never returning a request-only half when result
//! metadata is unavailable).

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
fn empty_surface_omits_for_pure_and_fails_closed_for_impure() {
    let empty = make_doc(&[]);

    let pure_req = generate_cap_req(&empty, PurityLevel::L1Pure);
    assert!(pure_req.is_ok());
    if let Ok(src) = pure_req {
        assert!(src.is_empty());
    }

    let pure_res = generate_cap_result(&empty, PurityLevel::L1Pure);
    assert!(pure_res.is_ok());
    if let Ok(src) = pure_res {
        assert!(src.is_empty());
    }

    let composed = compose_capability_declarations(&empty, PurityLevel::L1Pure);
    assert!(composed.is_ok());
    if let Ok(pair) = composed {
        assert!(pair.is_none());
    }

    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn composed_declarations_are_order_independent_and_deduplicated() {
    let forward = make_doc(&["time.now", "random.u64"]);
    let reversed = make_doc(&["random.u64", "time.now", "time.now"]);

    let pair_a = compose_capability_declarations(&forward, PurityLevel::UnscopedImpure);
    let pair_b = compose_capability_declarations(&reversed, PurityLevel::UnscopedImpure);
    assert!(pair_a.is_ok());
    assert!(pair_b.is_ok());
    if let (Ok(Some(a)), Ok(Some(b))) = (pair_a, pair_b) {
        assert_eq!(a, b);
        assert!(a.cap_req.contains("Req72616E646F6D2E753634"));
        assert!(a.cap_req.contains("Req74696D652E6E6F77"));
        assert!(
            a.cap_result
                .contains("Got72616E646F6D2E753634({ value : U64 })")
        );
        assert!(a.cap_result.contains("Got74696D652E6E6F77({ now : U64 })"));
        assert!(a.cap_result.contains("Refused({ code : Str })"));
    } else {
        assert!(false, "expected composed Some(RocCapabilityDeclarations)");
    }
}

#[test]
fn optional_clause_is_folded_into_request_and_result_surface() {
    let mut doc = make_doc(&["time.now"]);
    doc.optional.push(OptionalClause {
        id: String::from("rng"),
        expr: CapExpr::atom("random.u64"),
        degrade_note: None,
    });

    let combined = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure);
    let direct = compose_capability_declarations(
        &make_doc(&["time.now", "random.u64"]),
        PurityLevel::UnscopedImpure,
    );
    assert!(combined.is_ok());
    assert!(direct.is_ok());
    if let (Ok(a), Ok(b)) = (combined, direct) {
        assert_eq!(a, b);
    }
}

#[test]
fn purity_violation_choice_expr_and_missing_result_schema_fail_closed() {
    // Impure provider under L1Pure must fail closed.
    let time_doc = make_doc(&["time.now"]);
    assert!(generate_cap_req(&time_doc, PurityLevel::L1Pure).is_err());
    assert!(generate_cap_result(&time_doc, PurityLevel::L1Pure).is_err());

    // AnyOf choice expression requires grant-aware composition and fails closed here.
    let choice_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());

    // Provider with request schema but no proven scalar result schema never yields a partial pair.
    let fetch_doc = make_doc(&["http.fetch"]);
    assert!(generate_cap_req(&fetch_doc, PurityLevel::UnscopedImpure).is_ok());
    assert!(generate_cap_result(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&fetch_doc, PurityLevel::UnscopedImpure).is_err());

    // Unknown capability name fails closed.
    let unknown_doc = make_doc(&["nonexistent.provider"]);
    assert!(generate_cap_req(&unknown_doc, PurityLevel::UnscopedImpure).is_err());
}
