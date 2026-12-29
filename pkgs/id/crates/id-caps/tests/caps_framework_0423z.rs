//! Typed Roc capability request/result generation and purity-boundary tests for `id-caps`.

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::roc_cap_req::{generate_cap_req, generate_cap_result};
use id_caps::world_caps::PurityLevel;

fn make_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

#[test]
fn generate_cap_req_and_result_are_order_independent() -> Result<(), Box<dyn std::error::Error>> {
    let forward = make_doc(&["time.now", "random.u64"]);
    let reversed = make_doc(&["random.u64", "time.now"]);

    let req_fwd = generate_cap_req(&forward, PurityLevel::UnscopedImpure)?;
    let req_rev = generate_cap_req(&reversed, PurityLevel::UnscopedImpure)?;
    assert_eq!(req_fwd, req_rev);
    assert!(req_fwd.contains("CapReq := ["));
    assert!(req_fwd.contains("Req72616E646F6D2E753634"));
    assert!(req_fwd.contains("Req74696D652E6E6F77"));

    let res_fwd = generate_cap_result(&forward, PurityLevel::UnscopedImpure)?;
    let res_rev = generate_cap_result(&reversed, PurityLevel::UnscopedImpure)?;
    assert_eq!(res_fwd, res_rev);
    assert!(res_fwd.contains("CapResult := ["));
    assert!(res_fwd.contains("Refused({ code : Str })"));
    Ok(())
}

#[test]
fn empty_surface_and_purity_escalation_fail_closed() -> Result<(), Box<dyn std::error::Error>> {
    let empty = make_doc(&[]);
    // L1Pure omits the capability module cleanly for an empty surface.
    assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure)?, "");
    assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure)?, "");

    // Non-pure empty declarations must fail closed.
    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());

    // Impure providers under L1Pure must fail closed.
    let impure = make_doc(&["time.now"]);
    assert!(generate_cap_req(&impure, PurityLevel::L1Pure).is_err());
    assert!(generate_cap_result(&impure, PurityLevel::L1Pure).is_err());
    Ok(())
}
