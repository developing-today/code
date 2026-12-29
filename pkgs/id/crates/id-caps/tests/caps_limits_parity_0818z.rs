//! Typed Roc capability declaration and pure-profile composition integration
//! tests for `id_caps::roc_cap_req` covering empty pure platforms, closed
//! `CapReq`/`CapResult` pairs, order invariance, and fail-closed refusal of
//! unsupported or misspelled providers.
//!
//! Refs #4403.

use anyhow::Result;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::roc_cap_req::{
    RocCapabilityDeclarations, compose_capability_declarations, generate_cap_req,
    generate_cap_result,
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
fn pure_empty_requirements_omit_capability_modules_and_impure_empty_fails_closed() -> Result<()> {
    let empty = req_doc(&[]);
    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)?,
        None
    );

    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
    Ok(())
}

#[test]
fn composed_capability_declarations_are_closed_deterministic_and_order_invariant() -> Result<()> {
    let a = req_doc(&["time.now", "random.u64"]);
    let b = req_doc(&["random.u64", "time.now", "time.now"]);

    let composed_a = compose_capability_declarations(&a, PurityLevel::UnscopedImpure)?;
    let composed_b = compose_capability_declarations(&b, PurityLevel::UnscopedImpure)?;
    assert_eq!(composed_a, composed_b);

    let expected_single = RocCapabilityDeclarations {
        cap_req: "# Generated from PROVIDER_REGISTRY; not a capability grant.\nCapReq := [\n    Req74696D652E6E6F77,\n].{}\n".to_owned(),
        cap_result: "# Typed result declaration; not a wire decoder or grant.\nCapResult := [\n    Got74696D652E6E6F77({ now : U64 }),\n    Refused({ code : Str }),\n].{}\n".to_owned(),
    };
    assert_eq!(
        compose_capability_declarations(&req_doc(&["time.now"]), PurityLevel::UnscopedImpure)?,
        Some(expected_single)
    );
    Ok(())
}

#[test]
fn refuses_unsupported_result_schema_pure_effects_and_unknown_provider_names() {
    assert!(
        compose_capability_declarations(&req_doc(&["http.fetch"]), PurityLevel::UnscopedImpure)
            .is_err()
    );
    assert!(generate_cap_req(&req_doc(&["time.now"]), PurityLevel::L1Pure).is_err());
    assert!(generate_cap_result(&req_doc(&["time.now"]), PurityLevel::L1Pure).is_err());

    let typo = generate_cap_req(&req_doc(&["time.noww"]), PurityLevel::UnscopedImpure);
    assert!(typo.is_err());
    if let Err(err) = typo {
        assert!(err.to_string().contains("time.noww"));
    }
}
