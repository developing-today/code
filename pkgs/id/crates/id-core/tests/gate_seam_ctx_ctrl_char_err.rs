//! Control-character validation oracle for `AdmissionContext::new` (#10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::admission_gate::{AdmissionContext, AdmissionRejection};

#[test]
fn control_characters_rejected_in_all_context_fields() {
    let bad_p = format!("ali{}ce", char::from(0x0a));
    let bad_t = format!("ten{}ant", char::from(0x00));
    let bad_s = format!("write{}scope", char::from(0x09));
    assert!(matches!(
        AdmissionContext::new(bad_p, "tenant-a", "admission:write"),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
    assert!(matches!(
        AdmissionContext::new("alice", bad_t, "admission:write"),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
    assert!(matches!(
        AdmissionContext::new("alice", "tenant-a", bad_s),
        Err(AdmissionRejection::InvalidContext { .. })
    ));
}
