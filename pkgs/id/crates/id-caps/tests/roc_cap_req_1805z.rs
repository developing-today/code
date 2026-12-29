#![allow(missing_docs)]

use anyhow::Result;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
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
fn pure_empty_surface_omits_declarations_and_non_pure_empty_fails_closed() -> Result<()> {
    let empty = make_doc(&[]);
    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)?,
        None
    );

    for level in [
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ] {
        assert!(generate_cap_req(&empty, level).is_err());
        assert!(generate_cap_result(&empty, level).is_err());
        assert!(compose_capability_declarations(&empty, level).is_err());
    }
    Ok(())
}

#[test]
fn compose_capability_declarations_is_order_and_duplicate_invariant() -> Result<()> {
    let doc_a = make_doc(&["time.now", "random.u64", "time.now"]);
    let doc_b = make_doc(&["random.u64", "time.now"]);

    let pair_a = compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure)?;
    let pair_b = compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure)?;
    assert_eq!(pair_a, pair_b);

    let Some(decls) = pair_a else {
        anyhow::bail!("expected non-empty composed declarations");
    };
    let time_now = CapName::parse("time.now")?;
    let random_u64 = CapName::parse("random.u64")?;
    let http_fetch = CapName::parse("http.fetch")?;

    assert!(decls.has_request_tag(time_now));
    assert!(decls.has_result_tag(time_now));
    assert!(decls.has_request_tag(random_u64));
    assert!(decls.has_result_tag(random_u64));
    assert!(!decls.has_request_tag(http_fetch));
    assert!(!decls.has_result_tag(http_fetch));
    assert!(decls.cap_result.contains("Refused({ code : Str })"));
    Ok(())
}

#[test]
fn optional_request_providers_and_tag_helpers_stay_aligned() -> Result<()> {
    let mut doc = make_doc(&["time.now"]);
    doc.optional.push(OptionalClause {
        id: "rng".to_owned(),
        expr: CapExpr::atom("random.u64"),
        degrade_note: None,
    });

    let req_src = generate_cap_req(&doc, PurityLevel::UnscopedImpure)?;
    let res_src = generate_cap_result(&doc, PurityLevel::UnscopedImpure)?;

    let time_now = CapName::parse("time.now")?;
    let random_u64 = CapName::parse("random.u64")?;

    assert!(req_src.contains(&request_tag_name(time_now)));
    assert!(req_src.contains(&request_tag_name(random_u64)));
    assert!(res_src.contains(&result_tag_name(time_now)));
    assert!(res_src.contains(&result_tag_name(random_u64)));
    assert_eq!(
        req_src
            .lines()
            .filter(|line| line.starts_with("    Req"))
            .count(),
        2
    );
    Ok(())
}

#[test]
fn purity_ceiling_and_unsupported_shapes_fail_closed() {
    assert!(generate_cap_req(&make_doc(&["time.now"]), PurityLevel::L1Pure).is_err());
    assert!(
        compose_capability_declarations(&make_doc(&["http.fetch"]), PurityLevel::UnscopedImpure)
            .is_err()
    );
    assert!(generate_cap_req(&make_doc(&["tiem.now"]), PurityLevel::UnscopedImpure).is_err());
    assert!(
        compose_capability_declarations(&make_doc(&["RegistryProbe"]), PurityLevel::UnscopedImpure)
            .is_err()
    );

    let choice_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
}
