//! Integration tests for `id_caps::roc_cap_req` closed Roc request/result
//! declaration generation and pure-profile composition (Refs #21984).

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;

fn req_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

#[test]
fn tag_names_use_injective_hex_prefixes_for_known_providers()
-> Result<(), Box<dyn std::error::Error>> {
    let time_now = CapName::parse("time.now")?;
    let random_u64 = CapName::parse("random.u64")?;
    let http_fetch = CapName::parse("http.fetch")?;

    assert_eq!(request_tag_name(time_now), "Req74696D652E6E6F77");
    assert_eq!(result_tag_name(time_now), "Got74696D652E6E6F77");
    assert_eq!(request_tag_name(random_u64), "Req72616E646F6D2E753634");
    assert_eq!(result_tag_name(random_u64), "Got72616E646F6D2E753634");
    assert_eq!(request_tag_name(http_fetch), "Req687474702E6665746368");
    assert_ne!(request_tag_name(time_now), request_tag_name(random_u64));
    assert_ne!(request_tag_name(time_now), result_tag_name(time_now));
    Ok(())
}

#[test]
fn empty_surface_omits_modules_only_for_pure_purity_level() -> Result<(), Box<dyn std::error::Error>>
{
    let empty = req_doc(&[]);
    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)?,
        None
    );

    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
    Ok(())
}

#[test]
fn compose_pair_is_order_independent_and_exposes_tag_predicates()
-> Result<(), Box<dyn std::error::Error>> {
    let time_now = CapName::parse("time.now")?;
    let random_u64 = CapName::parse("random.u64")?;
    let http_fetch = CapName::parse("http.fetch")?;

    let forward = compose_capability_declarations(
        &req_doc(&["time.now", "random.u64"]),
        PurityLevel::UnscopedImpure,
    )?;
    let reversed = compose_capability_declarations(
        &req_doc(&["random.u64", "time.now", "time.now"]),
        PurityLevel::UnscopedImpure,
    )?;
    assert_eq!(forward, reversed);

    let Some(pair) = forward else {
        return Err("expected non-empty composed capability pair".into());
    };
    assert!(pair.has_request_tag(time_now));
    assert!(pair.has_request_tag(random_u64));
    assert!(!pair.has_request_tag(http_fetch));
    assert!(pair.has_result_tag(time_now));
    assert!(pair.has_result_tag(random_u64));
    assert!(!pair.has_result_tag(http_fetch));
    assert!(pair.cap_result.contains("Refused({ code : Str })"));
    Ok(())
}

#[test]
fn optional_clause_request_succeeds_while_untyped_result_fails_atomically()
-> Result<(), Box<dyn std::error::Error>> {
    let mut doc = req_doc(&["time.now"]);
    doc.optional.push(OptionalClause {
        id: "optional-fetch".to_owned(),
        expr: CapExpr::atom("http.fetch"),
        degrade_note: Some("fall back to local cache".to_owned()),
    });

    let req_src = generate_cap_req(&doc, PurityLevel::UnscopedImpure)?;
    assert!(req_src.contains("Req687474702E6665746368({ url : Str })"));
    assert!(req_src.contains("Req74696D652E6E6F77"));

    assert!(generate_cap_result(&doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&doc, PurityLevel::UnscopedImpure).is_err());
    Ok(())
}

#[test]
fn purity_ceiling_choice_expr_and_unknown_provider_fail_closed() {
    let impure = req_doc(&["time.now"]);
    assert!(generate_cap_req(&impure, PurityLevel::L1Pure).is_err());
    assert!(compose_capability_declarations(&impure, PurityLevel::L1Pure).is_err());

    let choice_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());

    let unknown = req_doc(&["nonexistent.provider.v99"]);
    assert!(generate_cap_req(&unknown, PurityLevel::UnscopedImpure).is_err());
}
