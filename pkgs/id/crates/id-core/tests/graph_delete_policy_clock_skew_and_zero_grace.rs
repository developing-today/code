#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::delete_policy::{
    ClearAuthority, ClearMarker, ServerDeletePolicy, authorizes_clear_delete,
};

#[test]
fn clock_before_marker_saturates_to_zero_without_underflow() {
    let marker = ClearMarker {
        event_id: [0x44; 32],
        authority: ClearAuthority::ServerOwner,
        created_at: 500,
    };
    let positive_grace = ServerDeletePolicy {
        id: "grace-1".to_owned(),
        clear_authorities: BTreeSet::from([ClearAuthority::ServerOwner]),
        grace_period_seconds: 1,
    };
    let zero_grace = ServerDeletePolicy {
        id: "grace-0".to_owned(),
        clear_authorities: BTreeSet::from([ClearAuthority::ServerOwner]),
        grace_period_seconds: 0,
    };

    assert!(!authorizes_clear_delete(Some(&positive_grace), &marker, 0));
    assert!(!authorizes_clear_delete(
        Some(&positive_grace),
        &marker,
        499
    ));
    assert!(authorizes_clear_delete(Some(&zero_grace), &marker, 500));
    assert!(authorizes_clear_delete(Some(&zero_grace), &marker, 499));
}
