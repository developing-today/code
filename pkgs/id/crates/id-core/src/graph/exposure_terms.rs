//! Offline exposure in product terms (IDEA-0057, #22108).
//!
//! [`Grant::offline_exposure_bounds`] bounds stale offline use of one
//! grant. This module finishes the picture for a product surface:
//!
//! - [`chain_exposure_bounds`] intersects the bounds along a delegation
//!   chain, root first: a permission survives only if every link grants
//!   it, and its bound is the smallest of the links'.
//! - [`remaining_exposure_at`] answers "if the owner revokes now, how
//!   long can this chain still act offline?", from each link's absolute
//!   expiry rather than its whole lifetime.
//! - [`ExposureSummary`] and [`describe`] state a bound per permission
//!   and resource class with no resource names in it, so it may be shown
//!   to a user or recorded as diagnostic data, unlike
//!   [`OfflineExposureBound`], whose scope can name private resources.

use super::delegation::{Grant, OfflineExposureBound, Permission, Profile};

const PERMISSIONS: [Permission; 5] = [
    Permission::Read,
    Permission::Append,
    Permission::Edit,
    Permission::Moderate,
    Permission::Delegate,
];

/// The offline-use bound of a whole chain, root first, per permission.
/// The scope of each bound is the leaf's, which every valid chain's
/// ancestors contain. An empty chain has no bounds.
#[must_use]
pub fn chain_exposure_bounds(chain: &[Grant], profile: &Profile) -> Vec<OfflineExposureBound> {
    let Some(leaf) = chain.last() else {
        return Vec::new();
    };
    PERMISSIONS
        .into_iter()
        .filter(|permission| chain.iter().all(|grant| grant.permissions.has(*permission)))
        .filter_map(|permission| {
            let max_after_revocation_secs = chain
                .iter()
                .filter_map(|grant| {
                    grant
                        .offline_exposure_bounds(profile)
                        .into_iter()
                        .find(|bound| bound.permission == permission)
                        .map(|bound| bound.max_after_revocation_secs)
                })
                .min()?;
            Some(OfflineExposureBound {
                permission,
                scope: leaf.scope.clone(),
                max_after_revocation_secs,
            })
        })
        .collect()
}

/// How long the chain can still act offline if revoked at `revoked_at`.
///
/// `revoked_at` is UTC unix seconds, and the local authority frontier is
/// assumed current at that instant. A permission whose chain has already
/// expired is reported with zero.
#[must_use]
pub fn remaining_exposure_at(
    chain: &[Grant],
    profile: &Profile,
    revoked_at: u64,
) -> Vec<ExposureSummary> {
    let Some(expires) = chain.iter().map(|grant| grant.expires).min() else {
        return Vec::new();
    };
    let remaining = expires.saturating_sub(revoked_at);
    chain_exposure_bounds(chain, profile)
        .into_iter()
        .map(|bound| ExposureSummary {
            permission: bound.permission,
            max_after_revocation_secs: if bound.permission == Permission::Read {
                remaining
            } else {
                remaining.min(profile.max_revocation_staleness_secs)
            },
        })
        .collect()
}

/// A bound with no resource names: safe to show or record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExposureSummary {
    /// The permission.
    pub permission: Permission,
    /// Most seconds of offline use after a remote revocation.
    pub max_after_revocation_secs: u64,
}

impl From<&OfflineExposureBound> for ExposureSummary {
    fn from(bound: &OfflineExposureBound) -> Self {
        Self {
            permission: bound.permission,
            max_after_revocation_secs: bound.max_after_revocation_secs,
        }
    }
}

const fn action(permission: Permission) -> &'static str {
    match permission {
        Permission::Read => "read",
        Permission::Append => "add to",
        Permission::Edit => "edit",
        Permission::Moderate => "moderate",
        Permission::Delegate => "pass on access to",
    }
}

/// A duration in the largest whole unit that fits, rounded up so the
/// stated bound is never shorter than the real one.
#[must_use]
pub fn plain_duration(secs: u64) -> String {
    const UNITS: [(u64, &str); 4] = [
        (24 * 60 * 60, "day"),
        (60 * 60, "hour"),
        (60, "minute"),
        (1, "second"),
    ];
    if secs == 0 {
        return "no time".to_owned();
    }
    let (size, name) = UNITS
        .into_iter()
        .find(|(size, _)| secs >= *size)
        .unwrap_or((1, "second"));
    let count = secs.div_ceil(size);
    if count == 1 {
        format!("1 {name}")
    } else {
        format!("{count} {name}s")
    }
}

/// One line for a user: what the holder can still do offline after
/// access is revoked, for a resource class the caller names (such as
/// "notes in this space").
#[must_use]
pub fn describe(summary: ExposureSummary, resource_class: &str) -> String {
    if summary.max_after_revocation_secs == 0 {
        return format!(
            "Once revoked, they cannot {} {resource_class} at all.",
            action(summary.permission)
        );
    }
    format!(
        "After you revoke access, they may still {} {resource_class} for up to {} while offline.",
        action(summary.permission),
        plain_duration(summary.max_after_revocation_secs)
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::graph::delegation::{Permissions, Scope};
    use crate::graph::space_binding::SpaceAddress;

    fn grant(not_before: u64, expires: u64, permissions: &[Permission]) -> Grant {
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

    fn profile(stale_secs: u64) -> Profile {
        Profile {
            max_revocation_staleness_secs: stale_secs,
            ..Profile::INITIAL
        }
    }

    #[test]
    fn a_chain_keeps_only_shared_permissions_at_the_smallest_bound() {
        let root = grant(
            0,
            1_000,
            &[Permission::Read, Permission::Append, Permission::Delegate],
        );
        let leaf = grant(100, 400, &[Permission::Read, Permission::Append]);
        let bounds = chain_exposure_bounds(&[root.clone(), leaf.clone()], &profile(200));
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
        assert!(bounds.iter().all(|bound| bound.scope == leaf.scope));
        assert_eq!(chain_exposure_bounds(&[], &profile(200)), Vec::new());
        assert_eq!(
            chain_exposure_bounds(std::slice::from_ref(&root), &profile(200)),
            root.offline_exposure_bounds(&profile(200))
        );
    }

    #[test]
    fn revoking_late_in_a_chain_leaves_less_exposure() {
        let root = grant(0, 1_000, &[Permission::Read, Permission::Edit]);
        let leaf = grant(0, 800, &[Permission::Read, Permission::Edit]);
        let chain = [root, leaf];
        let early = remaining_exposure_at(&chain, &profile(60), 100);
        assert_eq!(early[0].max_after_revocation_secs, 700);
        assert_eq!(early[1].max_after_revocation_secs, 60);
        let late = remaining_exposure_at(&chain, &profile(60), 790);
        assert_eq!(late[0].max_after_revocation_secs, 10);
        assert_eq!(late[1].max_after_revocation_secs, 10);
        let after = remaining_exposure_at(&chain, &profile(60), 900);
        assert!(after.iter().all(|s| s.max_after_revocation_secs == 0));
    }

    #[test]
    fn durations_round_up_to_the_largest_unit() {
        assert_eq!(plain_duration(0), "no time");
        assert_eq!(plain_duration(1), "1 second");
        assert_eq!(plain_duration(59), "59 seconds");
        assert_eq!(plain_duration(61), "2 minutes");
        assert_eq!(plain_duration(3_600), "1 hour");
        assert_eq!(plain_duration(24 * 60 * 60), "1 day");
        assert_eq!(plain_duration(24 * 60 * 60 + 1), "2 days");
    }

    #[test]
    fn descriptions_name_the_action_and_class_and_no_resource() {
        let read = ExposureSummary {
            permission: Permission::Read,
            max_after_revocation_secs: 24 * 60 * 60,
        };
        assert_eq!(
            describe(read, "notes in this space"),
            "After you revoke access, they may still read notes in this space for up to 1 day while offline."
        );
        let none = ExposureSummary {
            permission: Permission::Edit,
            max_after_revocation_secs: 0,
        };
        assert_eq!(
            describe(none, "notes"),
            "Once revoked, they cannot edit notes at all."
        );
    }
}
