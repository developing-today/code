//! Integration tests for `id_caps::roc_cap_req` closed Roc capability
//! declarations, pure-profile omission, atomic pair composition, deterministic
//! hex tag encoding, and fail-closed admission boundaries (Refs #21984, #26114, #4403).

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn doc(required: &[&str], optional: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(required.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: optional
            .iter()
            .enumerate()
            .map(|(idx, cap)| OptionalClause {
                id: format!("opt-{idx}"),
                expr: CapExpr::atom(*cap),
                degrade_note: None,
            })
            .collect(),
    }
}

#[test]
fn pure_empty_surface_omits_declarations_and_non_pure_empty_fails_closed() -> TestResult {
    let empty = doc(&[], &[]);

    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)?,
        None
    );

    for non_pure in [
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ] {
        assert!(generate_cap_req(&empty, non_pure).is_err());
        assert!(generate_cap_result(&empty, non_pure).is_err());
        assert!(compose_capability_declarations(&empty, non_pure).is_err());
    }
    Ok(())
}

#[test]
fn composed_pair_is_order_invariant_and_reports_canonical_hex_tags() -> TestResult {
    let time_cap = CapName::parse("time.now")?;
    let rand_cap = CapName::parse("random.u64")?;
    let fetch_cap = CapName::parse("http.fetch")?;

    assert_eq!(request_tag_name(time_cap), "Req74696D652E6E6F77");
    assert_eq!(result_tag_name(time_cap), "Got74696D652E6E6F77");
    assert_eq!(request_tag_name(rand_cap), "Req72616E646F6D2E753634");
    assert_eq!(result_tag_name(rand_cap), "Got72616E646F6D2E753634");

    let doc_a = doc(&["time.now", "random.u64"], &["time.now"]);
    let doc_b = doc(&["random.u64"], &["time.now", "random.u64"]);

    let Some(composed_a) =
        compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure)?
    else {
        return Err("expected Some(RocCapabilityDeclarations) for non-empty profile".into());
    };
    let Some(composed_b) =
        compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure)?
    else {
        return Err("expected Some(RocCapabilityDeclarations) for reordered profile".into());
    };

    assert_eq!(composed_a, composed_b);
    assert!(composed_a.has_request_tag(time_cap));
    assert!(composed_a.has_result_tag(time_cap));
    assert!(composed_a.has_request_tag(rand_cap));
    assert!(composed_a.has_result_tag(rand_cap));
    assert!(!composed_a.has_request_tag(fetch_cap));
    assert!(!composed_a.has_result_tag(fetch_cap));
    assert!(composed_a.cap_result.contains("Refused({ code : Str }),"));
    Ok(())
}

#[test]
fn compose_never_returns_partial_pair_when_result_schema_is_missing() -> TestResult {
    let fetch_only = doc(&["http.fetch"], &[]);
    let req_source = generate_cap_req(&fetch_only, PurityLevel::UnscopedImpure)?;
    assert!(req_source.contains("Req687474702E6665746368({ url : Str }),"));

    let Err(res_err) = generate_cap_result(&fetch_only, PurityLevel::UnscopedImpure) else {
        return Err("expected generate_cap_result to fail for http.fetch".into());
    };
    assert!(format!("{res_err}").contains("no typed result schema: http.fetch"));

    assert!(compose_capability_declarations(&fetch_only, PurityLevel::UnscopedImpure).is_err());
    Ok(())
}

#[test]
fn scoped_choice_and_unknown_declarations_fail_closed() {
    let mut params = BTreeMap::new();
    params.insert("max_bytes".to_owned(), ParamVal::Int(1024));
    let scoped_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params("http.fetch", params),
        optional: vec![],
    };
    let scoped_err = generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure);
    assert!(scoped_err.is_err());
    if let Err(err) = scoped_err {
        assert!(format!("{err}").contains("scoped capability requires grant-aware composition"));
    }

    let any_of_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: vec![],
    };
    assert!(generate_cap_req(&any_of_doc, PurityLevel::UnscopedImpure).is_err());

    let prefer_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: vec![],
    };
    assert!(generate_cap_req(&prefer_doc, PurityLevel::UnscopedImpure).is_err());

    let typo_doc = doc(&["time.now", "not.a.real.cap"], &[]);
    let typo_err = generate_cap_req(&typo_doc, PurityLevel::UnscopedImpure);
    assert!(typo_err.is_err());
    if let Err(err) = typo_err {
        assert!(format!("{err}").contains("unknown capability `not.a.real.cap`"));
    }

    let probe_doc = doc(&["RegistryProbe"], &[]);
    assert!(generate_cap_req(&probe_doc, PurityLevel::UnscopedImpure).is_err());
}
