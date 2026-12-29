//! Spec-derived test table: Server-Local Clear Delete Policy (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/delete_policy.rs`.
//!
//! - `authorizes_clear_delete` is deny-by-default when `policy` is `None`.
//! - A configured `ServerDeletePolicy` authorizes deletion if and only if
//!   `policy.clear_authorities.contains(&marker.authority)` AND
//!   `now.saturating_sub(marker.created_at) >= policy.grace_period_seconds`.
//! - Clock skew (`now < marker.created_at`) saturates to 0 elapsed seconds, so
//!   any positive grace period refuses deletion and a zero grace period allows
//!   it only for configured authorities.
//!
//! Coverage statement: covers `ClearAuthority`, `ClearMarker`,
//! `ServerDeletePolicy`, and `authorizes_clear_delete` across missing policy,
//! authority filtering, exact grace boundaries, zero grace, and clock skew.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::delete_policy::{
    ClearAuthority, ClearMarker, ServerDeletePolicy, authorizes_clear_delete,
};

fn marker(authority: ClearAuthority, created_at: u64) -> ClearMarker {
    ClearMarker {
        event_id: [0x55; 32],
        authority,
        created_at,
    }
}

#[test]
fn missing_policy_is_always_deny_by_default() {
    for authority in [
        ClearAuthority::ClaimAuthor,
        ClearAuthority::GroupAdmin,
        ClearAuthority::ServerOwner,
    ] {
        let m = marker(authority, 0);
        assert!(!authorizes_clear_delete(None, &m, 0));
        assert!(!authorizes_clear_delete(None, &m, u64::MAX));
    }
}

#[test]
fn authority_and_grace_period_boundary_table() {
    let policy = ServerDeletePolicy {
        id: "policy-strict".to_owned(),
        clear_authorities: BTreeSet::from([
            ClearAuthority::ClaimAuthor,
            ClearAuthority::ServerOwner,
        ]),
        grace_period_seconds: 300,
    };

    let cases = [
        // (authority, created_at, now, expected)
        (ClearAuthority::ClaimAuthor, 1_000, 1_299, false),
        (ClearAuthority::ClaimAuthor, 1_000, 1_300, true),
        (ClearAuthority::ClaimAuthor, 1_000, 5_000, true),
        (ClearAuthority::ServerOwner, 1_000, 1_300, true),
        // GroupAdmin is not in policy.clear_authorities -> denied even after grace.
        (ClearAuthority::GroupAdmin, 1_000, 5_000, false),
        // Clock skew: now < created_at saturates to 0 < 300 -> denied.
        (ClearAuthority::ClaimAuthor, 1_000, 500, false),
        (ClearAuthority::ClaimAuthor, 1_000, 0, false),
    ];

    for (authority, created_at, now, expected) in cases {
        let m = marker(authority, created_at);
        assert_eq!(
            authorizes_clear_delete(Some(&policy), &m, now),
            expected,
            "authority={authority:?}, created_at={created_at}, now={now}"
        );
    }
}

#[test]
fn zero_grace_and_empty_authorities_table() {
    let zero_grace = ServerDeletePolicy {
        id: "policy-immediate".to_owned(),
        clear_authorities: BTreeSet::from([ClearAuthority::GroupAdmin]),
        grace_period_seconds: 0,
    };
    assert!(authorizes_clear_delete(
        Some(&zero_grace),
        &marker(ClearAuthority::GroupAdmin, 500),
        500
    ));
    // Even with clock skew, saturating_sub(500) = 0 >= 0 for configured authority.
    assert!(authorizes_clear_delete(
        Some(&zero_grace),
        &marker(ClearAuthority::GroupAdmin, 500),
        100
    ));
    // Unconfigured authority is still denied even with zero grace.
    assert!(!authorizes_clear_delete(
        Some(&zero_grace),
        &marker(ClearAuthority::ClaimAuthor, 500),
        1_000
    ));

    let empty_auth = ServerDeletePolicy {
        id: "policy-none".to_owned(),
        clear_authorities: BTreeSet::new(),
        grace_period_seconds: 0,
    };
    assert!(!authorizes_clear_delete(
        Some(&empty_auth),
        &marker(ClearAuthority::ServerOwner, 0),
        1_000
    ));
}
