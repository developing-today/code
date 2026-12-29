//! Integration tests for `id_caps::roc_cap_req` closed Roc `CapReq` and
//! `CapResult` source generation, tag injectivity, and purity/composition seams.
//!
//! Refs #21984.

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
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

fn conjunctive_doc(caps: &[&str]) -> CapRequirementsDoc {
    make_doc(
        CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
        Vec::new(),
    )
}

#[test]
fn pure_empty_surface_omits_modules_while_impure_empty_fails_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let empty = conjunctive_doc(&[]);

    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)?,
        None
    );

    let non_pure_levels = [
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ];
    for level in non_pure_levels {
        assert!(generate_cap_req(&empty, level).is_err());
        assert!(generate_cap_result(&empty, level).is_err());
        assert!(compose_capability_declarations(&empty, level).is_err());
    }
    Ok(())
}

#[test]
fn request_and_result_tag_encoding_matches_composed_pair() -> Result<(), Box<dyn std::error::Error>>
{
    let time_now = CapName::parse("time.now")?;
    let random_u64 = CapName::parse("random.u64")?;
    let http_fetch = CapName::parse("http.fetch")?;

    assert_eq!(request_tag_name(time_now), "Req74696D652E6E6F77");
    assert_eq!(result_tag_name(time_now), "Got74696D652E6E6F77");
    assert_ne!(request_tag_name(time_now), request_tag_name(random_u64));
    assert_ne!(result_tag_name(time_now), result_tag_name(random_u64));

    let doc = conjunctive_doc(&["time.now", "random.u64"]);
    let composed = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)?;
    let Some(decls) = composed else {
        return Err("expected non-empty RocCapabilityDeclarations".into());
    };

    assert!(decls.has_request_tag(time_now));
    assert!(decls.has_request_tag(random_u64));
    assert!(!decls.has_request_tag(http_fetch));

    assert!(decls.has_result_tag(time_now));
    assert!(decls.has_result_tag(random_u64));
    assert!(!decls.has_result_tag(http_fetch));
    assert!(decls.cap_result.contains("Refused({ code : Str })"));
    assert!(
        decls
            .cap_req
            .starts_with("# Generated from PROVIDER_REGISTRY;")
    );
    assert!(decls.cap_result.starts_with("# Typed result declaration;"));
    Ok(())
}

#[test]
fn optional_clauses_merge_deterministically_into_closed_surfaces()
-> Result<(), Box<dyn std::error::Error>> {
    let required_both = conjunctive_doc(&["random.u64", "time.now"]);
    let split_optional = make_doc(
        CapExpr::AllOf(vec![CapExpr::atom("time.now")]),
        vec![OptionalClause {
            id: "entropy".to_owned(),
            expr: CapExpr::atom("random.u64"),
            degrade_note: Some("falls back to deterministic seed".to_owned()),
        }],
    );

    let from_required =
        compose_capability_declarations(&required_both, PurityLevel::UnscopedImpure)?;
    let from_split = compose_capability_declarations(&split_optional, PurityLevel::UnscopedImpure)?;
    assert_eq!(from_required, from_split);
    Ok(())
}

#[test]
fn choice_and_scoped_expressions_fail_closed_before_emission() {
    let any_of_doc = make_doc(
        CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    assert!(generate_cap_req(&any_of_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&any_of_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&any_of_doc, PurityLevel::UnscopedImpure).is_err());

    let prefer_doc = make_doc(
        CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        Vec::new(),
    );
    assert!(generate_cap_req(&prefer_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&prefer_doc, PurityLevel::UnscopedImpure).is_err());

    let mut params = BTreeMap::new();
    params.insert("scope".to_owned(), ParamVal::Str("eu".to_owned()));
    let scoped_doc = make_doc(
        CapExpr::Atom {
            cap: "time.now".to_owned(),
            params,
        },
        Vec::new(),
    );
    assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&scoped_doc, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn unsupported_result_schema_never_leaks_partial_pair() -> Result<(), Box<dyn std::error::Error>> {
    let fetch_doc = conjunctive_doc(&["http.fetch"]);

    // Request generation succeeds at UnscopedImpure but fails at L1Pure.
    let req_src = generate_cap_req(&fetch_doc, PurityLevel::UnscopedImpure)?;
    assert!(req_src.contains("Req687474702E6665746368"));
    assert!(generate_cap_req(&fetch_doc, PurityLevel::L1Pure).is_err());

    // Result generation and combined composition must both fail closed.
    assert!(generate_cap_result(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
    assert!(compose_capability_declarations(&fetch_doc, PurityLevel::UnscopedImpure).is_err());
    Ok(())
}
