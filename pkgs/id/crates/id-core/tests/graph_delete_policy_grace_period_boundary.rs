#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::delete_policy::{
    ClearAuthority, ClearMarker, ServerDeletePolicy, authorizes_clear_delete,
};

#[test]
fn grace_period_is_inclusive_at_exact_elapsed_threshold() {
    let policy = ServerDeletePolicy {
        id: "grace-60".to_owned(),
        clear_authorities: BTreeSet::from([ClearAuthority::ClaimAuthor]),
        grace_period_seconds: 60,
    };
    let marker = ClearMarker {
        event_id: [0x33; 32],
        authority: ClearAuthority::ClaimAuthor,
        created_at: 1_000,
    };

    assert!(!authorizes_clear_delete(Some(&policy), &marker, 1_000));
    assert!(!authorizes_clear_delete(Some(&policy), &marker, 1_059));
    assert!(authorizes_clear_delete(Some(&policy), &marker, 1_060));
    assert!(authorizes_clear_delete(Some(&policy), &marker, 1_061));
}
