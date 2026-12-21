#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{AccessKind, IpEvidence, IpOutcome, IpVerdict, judge};

#[test]
fn ip_alone_steps_up_new_access_and_leaves_existing_untouched() {
    let ev = IpEvidence::Known(IpVerdict {
        country: Some(String::from("DE")),
        region: None,
        inside_boundary: Some(false),
    });

    assert_eq!(
        judge(None, None, &ev, AccessKind::New, None),
        Ok(IpOutcome::StepUp)
    );
    assert_eq!(
        judge(None, None, &ev, AccessKind::Existing, None),
        Ok(IpOutcome::NoEffect)
    );
    assert_eq!(
        judge(Some(false), Some(true), &ev, AccessKind::New, None),
        Ok(IpOutcome::Consistent)
    );
}
