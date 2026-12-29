//! Additive Roc capability declaration composition parity tests for `id-caps`
//! (Refs #4403, Refs #3447).

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;

#[test]
fn pure_empty_surface_omits_declarations_while_impure_rejects_empty() -> Result<(), String> {
    let empty_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };

    let pure_res = compose_capability_declarations(&empty_doc, PurityLevel::L1Pure)
        .map_err(|e| format!("pure empty surface should succeed: {e}"))?;
    if pure_res.is_some() {
        return Err("pure platform with empty request surface must omit declarations".to_owned());
    }

    if compose_capability_declarations(&empty_doc, PurityLevel::UnscopedImpure).is_ok() {
        return Err("impure purity level with empty request surface must fail closed".to_owned());
    }
    Ok(())
}

#[test]
fn tag_names_are_injective_hex_and_declarations_are_order_deterministic() -> Result<(), String> {
    let time_cap = CapName::parse("time.now").map_err(|e| format!("parse time.now: {e}"))?;
    let http_cap = CapName::parse("http.fetch").map_err(|e| format!("parse http.fetch: {e}"))?;
    // Composition needs caps with a typed result schema; per the current
    // registry contract only time.now and random.u64 have one (http.fetch
    // composition must fail closed), so random.u64 is the second composed cap.
    let rand_cap = CapName::parse("random.u64").map_err(|e| format!("parse random.u64: {e}"))?;

    let req_time = request_tag_name(time_cap);
    let res_time = result_tag_name(time_cap);
    let req_http = request_tag_name(http_cap);
    let res_http = result_tag_name(http_cap);

    if !req_time.starts_with("Req") || !res_time.starts_with("Got") {
        return Err(format!("unexpected tag prefixes: {req_time}, {res_time}"));
    }
    if req_time == req_http || res_time == res_http {
        return Err("distinct capabilities collided on generated Roc tag names".to_owned());
    }

    let doc_ab = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    let doc_ba = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom("random.u64"), CapExpr::atom("time.now")]),
        optional: Vec::new(),
    };

    let decl_ab = compose_capability_declarations(&doc_ab, PurityLevel::UnscopedImpure)
        .map_err(|e| format!("compose ab failed: {e}"))?
        .ok_or_else(|| "expected non-empty declarations for ab".to_owned())?;
    let decl_ba = compose_capability_declarations(&doc_ba, PurityLevel::UnscopedImpure)
        .map_err(|e| format!("compose ba failed: {e}"))?
        .ok_or_else(|| "expected non-empty declarations for ba".to_owned())?;

    if decl_ab != decl_ba {
        return Err("equivalent AllOf orderings produced divergent Roc declarations".to_owned());
    }
    if !decl_ab.has_request_tag(time_cap)
        || !decl_ab.has_result_tag(time_cap)
        || !decl_ab.has_request_tag(rand_cap)
        || !decl_ab.has_result_tag(rand_cap)
    {
        return Err("composed declarations missing expected request/result tags".to_owned());
    }

    let standalone_req = generate_cap_req(&doc_ab, PurityLevel::UnscopedImpure)
        .map_err(|e| format!("generate_cap_req failed: {e}"))?;
    let standalone_res = generate_cap_result(&doc_ab, PurityLevel::UnscopedImpure)
        .map_err(|e| format!("generate_cap_result failed: {e}"))?;
    if decl_ab.cap_req != standalone_req || decl_ab.cap_result != standalone_res {
        return Err("composed declaration pair diverged from standalone generators".to_owned());
    }
    Ok(())
}

#[test]
fn unknown_wildcard_and_probe_capabilities_fail_closed() -> Result<(), String> {
    for invalid in ["RegistryProbe", "*", "<unknown>", "nonexistent.capability"] {
        if CapName::parse(invalid).is_ok() {
            return Err(format!("invalid capability name was accepted: {invalid}"));
        }
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(invalid),
            optional: Vec::new(),
        };
        if compose_capability_declarations(&doc, PurityLevel::UnscopedImpure).is_ok() {
            return Err(format!(
                "compose_capability_declarations accepted invalid capability: {invalid}"
            ));
        }
    }
    Ok(())
}
