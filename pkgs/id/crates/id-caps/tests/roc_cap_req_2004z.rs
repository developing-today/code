//! Integration tests for `id_caps::roc_cap_req`.
//!
//! Verifies closed typed Roc `CapReq`/`CapResult` generation, `L1Pure` empty
//! surface omission, injective tag naming, order/duplicate invariance, and
//! fail-closed rejection of choice, scoped, and unsupported declarations.

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    RocCapabilityDeclarations, compose_capability_declarations, generate_cap_req,
    generate_cap_result, request_tag_name, result_tag_name,
};
use id_caps::world_caps::PurityLevel;

fn doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

#[test]
fn pure_empty_surface_omits_declarations_while_impure_empty_fails_closed() {
    let empty = doc(&[]);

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
fn composed_pair_matches_canonical_tags_and_is_order_and_duplicate_invariant() {
    let d1 = doc(&["time.now", "random.u64", "time.now"]);
    let d2 = doc(&["random.u64", "time.now"]);

    let pair1 = compose_capability_declarations(&d1, PurityLevel::UnscopedImpure)
        .ok()
        .flatten();
    let pair2 = compose_capability_declarations(&d2, PurityLevel::UnscopedImpure)
        .ok()
        .flatten();
    assert!(pair1.is_some());
    assert_eq!(pair1, pair2);

    if let (Some(decls), Ok(time_now), Ok(random_u64), Ok(http_fetch)) = (
        pair1,
        CapName::parse("time.now"),
        CapName::parse("random.u64"),
        CapName::parse("http.fetch"),
    ) {
        assert_eq!(request_tag_name(time_now), "Req74696D652E6E6F77");
        assert_eq!(result_tag_name(time_now), "Got74696D652E6E6F77");
        assert_eq!(request_tag_name(random_u64), "Req72616E646F6D2E753634");
        assert_eq!(result_tag_name(random_u64), "Got72616E646F6D2E753634");

        assert!(decls.has_request_tag(time_now));
        assert!(decls.has_result_tag(time_now));
        assert!(decls.has_request_tag(random_u64));
        assert!(decls.has_result_tag(random_u64));
        assert!(!decls.has_request_tag(http_fetch));
        assert!(!decls.has_result_tag(http_fetch));
        assert!(decls.cap_result.contains("Refused({ code : Str })"));

        let reconstructed = RocCapabilityDeclarations {
            cap_req: decls.cap_req.clone(),
            cap_result: decls.cap_result.clone(),
        };
        assert_eq!(reconstructed, decls);
    }
}

#[test]
fn choice_scoped_and_unsupported_result_surfaces_fail_closed() {
    // Prefer and AnyOf expressions require grant-aware composition.
    let prefer_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&prefer_doc, PurityLevel::UnscopedImpure).is_err());

    let any_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&any_doc, PurityLevel::UnscopedImpure).is_err());

    // Scoped parameters fail closed before emitting untyped payloads.
    let mut params = BTreeMap::new();
    params.insert(
        "allow".to_owned(),
        ParamVal::StrList(vec!["example.com".to_owned()]),
    );
    let scoped_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params("http.fetch", params),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());

    // Optional clause with unsupported result schema prevents partial pair publication.
    let mixed = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("time.now"),
        optional: vec![OptionalClause {
            id: "fetch".to_owned(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: Some("offline mode".to_owned()),
        }],
    };
    assert!(generate_cap_req(&mixed, PurityLevel::UnscopedImpure).is_ok());
    assert!(compose_capability_declarations(&mixed, PurityLevel::UnscopedImpure).is_err());
}
