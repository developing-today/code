//! Spec-derived table-driven integration tests for `id_core::graph::exposure_terms`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::delegation::{Grant, Permission, Permissions, Profile, Scope};
use id_core::graph::exposure_terms::{
    ExposureSummary, chain_exposure_bounds, describe, plain_duration, remaining_exposure_at,
};
use id_core::graph::space_binding::SpaceAddress;

fn mk_grant(not_before: u64, expires: u64, permissions: &[Permission]) -> Grant {
    Grant {
        space: SpaceAddress::for_key([1; 32]).unwrap(),
        grantor_key: [1; 32],
        grantee_key: [2; 32],
        scope: Scope::new(vec![Vec::new()]).unwrap(),
        permissions: Permissions::of(permissions),
        not_before,
        expires,
        nonce: vec![1],
        predecessor: None,
    }
}

fn mk_profile(stale_secs: u64) -> Profile {
    Profile {
        max_revocation_staleness_secs: stale_secs,
        ..Profile::INITIAL
    }
}

#[test]
fn chain_exposure_bounds_intersects_permissions_and_handles_empty_or_single() {
    let profile = mk_profile(200);
    assert!(chain_exposure_bounds(&[], &profile).is_empty());

    let root = mk_grant(
        0,
        1_000,
        &[Permission::Read, Permission::Append, Permission::Delegate],
    );
    assert_eq!(
        chain_exposure_bounds(std::slice::from_ref(&root), &profile),
        root.offline_exposure_bounds(&profile)
    );

    let leaf = mk_grant(100, 400, &[Permission::Read, Permission::Append]);
    let bounds = chain_exposure_bounds(&[root, leaf.clone()], &profile);
    let summaries: Vec<ExposureSummary> = bounds.iter().map(ExposureSummary::from).collect();
    assert_eq!(
        summaries,
        vec![
            ExposureSummary {
                permission: Permission::Read,
                max_after_revocation_secs: 300,
            },
            ExposureSummary {
                permission: Permission::Append,
                max_after_revocation_secs: 200,
            },
        ]
    );
    assert!(bounds.iter().all(|b| b.scope == leaf.scope));
}

#[test]
fn remaining_exposure_at_revocation_time_table() {
    let root = mk_grant(0, 1_000, &[Permission::Read, Permission::Edit]);
    let leaf = mk_grant(0, 800, &[Permission::Read, Permission::Edit]);
    let chain = [root, leaf];
    let profile = mk_profile(60);

    let cases: &[(u64, u64, u64)] = &[
        (0, 800, 60),
        (100, 700, 60),
        (740, 60, 60),
        (790, 10, 10),
        (800, 0, 0),
        (950, 0, 0),
    ];

    for &(revoked_at, expected_read, expected_edit) in cases {
        let rem = remaining_exposure_at(&chain, &profile, revoked_at);
        assert_eq!(
            rem,
            vec![
                ExposureSummary {
                    permission: Permission::Read,
                    max_after_revocation_secs: expected_read,
                },
                ExposureSummary {
                    permission: Permission::Edit,
                    max_after_revocation_secs: expected_edit,
                },
            ],
            "mismatch at revoked_at={revoked_at}"
        );
    }
}

#[test]
fn plain_duration_rounding_and_pluralization_table() {
    let cases: &[(u64, &str)] = &[
        (0, "no time"),
        (1, "1 second"),
        (2, "2 seconds"),
        (59, "59 seconds"),
        (60, "1 minute"),
        (61, "2 minutes"),
        (3_599, "60 minutes"),
        (3_600, "1 hour"),
        (3_601, "2 hours"),
        (24 * 60 * 60, "1 day"),
        (24 * 60 * 60 + 1, "2 days"),
    ];

    for &(secs, expected) in cases {
        assert_eq!(plain_duration(secs), expected, "secs={secs}");
    }
}

#[test]
fn describe_renders_all_five_permissions_zero_and_nonzero() {
    let cases: &[(Permission, &str)] = &[
        (Permission::Read, "read"),
        (Permission::Append, "add to"),
        (Permission::Edit, "edit"),
        (Permission::Moderate, "moderate"),
        (Permission::Delegate, "pass on access to"),
    ];

    for &(permission, verb) in cases {
        let zero = ExposureSummary {
            permission,
            max_after_revocation_secs: 0,
        };
        assert_eq!(
            describe(zero, "shared docs"),
            format!("Once revoked, they cannot {verb} shared docs at all.")
        );

        let one_hour = ExposureSummary {
            permission,
            max_after_revocation_secs: 3_600,
        };
        assert_eq!(
            describe(one_hour, "shared docs"),
            format!(
                "After you revoke access, they may still {verb} shared docs for up to 1 hour while offline."
            )
        );
    }
}
