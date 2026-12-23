#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::shared_review::{
    DecideError, NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedEditQueue, SpendCharger, SurfaceSpend,
    requesting_agents, surface_delta,
};
use id_caps::work_surfaces::WorkSurfaces;

#[test]
fn empty_work_surfaces_yields_quiet_delta_and_zero_spend() {
    let surfaces = WorkSurfaces::new("world-1");
    let delta = surface_delta(&surfaces, None, 100);
    assert!(delta.is_quiet());

    let spend = SurfaceSpend::from_audit(&[], &[], SURFACE_ACT_CHARGE);
    assert_eq!(spend.agent("a1").tool_calls, 0);
    assert_eq!(spend.role("worker").tool_calls, 0);
    assert!(requesting_agents(&[]).is_empty());
}

#[test]
fn shared_edit_queue_denies_unknown_request_and_expires_cleanly() {
    let mut queue = SharedEditQueue::new(3_600);
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.expire(500).is_empty());

    let err = queue.deny(42, "owner", 500).unwrap_err();
    assert_eq!(err, DecideError::NotPending);
    assert!(!err.code().is_empty());
    assert!(!NOT_PERMITTED.is_empty());
}

#[test]
fn spend_charger_starts_at_zero_and_handles_empty_audit() {
    let surfaces = WorkSurfaces::new("world-1");
    let mut charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
    let mut ledgers = BTreeMap::new();
    let unpaid = charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, 100);
    assert!(unpaid.is_empty());
    assert_eq!(charger.cursor(), 0);
}
