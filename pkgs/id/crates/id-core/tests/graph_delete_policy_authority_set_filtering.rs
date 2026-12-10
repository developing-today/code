#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::delete_policy::{
    ClearAuthority, ClearMarker, ServerDeletePolicy, authorizes_clear_delete,
};

#[test]
fn only_configured_authorities_are_authorized() {
    let empty_policy = ServerDeletePolicy {
        id: "empty".to_owned(),
        clear_authorities: BTreeSet::new(),
        grace_period_seconds: 0,
    };
    let admin_only = ServerDeletePolicy {
        id: "admin-only".to_owned(),
        clear_authorities: BTreeSet::from([
            ClearAuthority::GroupAdmin,
            ClearAuthority::ServerOwner,
        ]),
        grace_period_seconds: 10,
    };

    for authority in [
        ClearAuthority::ClaimAuthor,
        ClearAuthority::GroupAdmin,
        ClearAuthority::ServerOwner,
    ] {
        let marker = ClearMarker {
            event_id: [0x22; 32],
            authority,
            created_at: 100,
        };
        assert!(!authorizes_clear_delete(Some(&empty_policy), &marker, 500));
        let expected = matches!(
            authority,
            ClearAuthority::GroupAdmin | ClearAuthority::ServerOwner
        );
        assert_eq!(
            authorizes_clear_delete(Some(&admin_only), &marker, 500),
            expected
        );
    }
}
