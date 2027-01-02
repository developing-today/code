//! A stored form of a [`GrantSet`] (#14790 slice 2b, first part).
//!
//! [`GrantSet::to_snapshot`] writes a versioned [`GrantSetSnapshot`]
//! holding every grant, every revocation and every served
//! `snapshot_once` grant; the host stores it however it likes.
//! [`GrantSet::from_snapshot`] reads one back and re-checks it as if the
//! grants were being issued again: each grant passes
//! [`Grant::validate`], each delegated grant passes the attenuation
//! check against its parent, and every revocation and served snapshot
//! names a grant in the set. So a damaged or hand-edited snapshot cannot
//! load a grant wider than its parent, a public grant with `write`, or a
//! delegation from a grant that was never delegable.
//!
//! Two checks made when a grant was first issued are not repeated on
//! load, because they depend on the moment of issue: whether the parent
//! was live then, and whether the delegator belonged to the parent's
//! group. The delegator is taken to be the child's issuer, a member of
//! the parent's subject. Expiry and revocation are still checked at
//! every authorization, so loading an expired grant never makes it
//! allow anything.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    Duration, Grant, GrantError, GrantId, GrantSet, Requester, Subject, check_attenuation,
};

/// The snapshot format this crate writes and reads.
pub const SNAPSHOT_FORMAT: u32 = 1;

/// The stored form of a [`GrantSet`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantSetSnapshot {
    /// The snapshot format; [`SNAPSHOT_FORMAT`] for this crate.
    pub format: u32,
    /// Every grant, parents before their children.
    pub grants: Vec<Grant>,
    /// The revoked grants.
    pub revoked: BTreeSet<GrantId>,
    /// The `snapshot_once` grants whose snapshot was served.
    pub consumed: BTreeSet<GrantId>,
}

impl GrantSetSnapshot {
    /// Whether this snapshot carries the format version supported by this crate.
    #[must_use]
    pub const fn is_supported_format(&self) -> bool {
        self.format == SNAPSHOT_FORMAT
    }

    /// Whether the snapshot holds zero grants.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.grants.is_empty()
    }

    /// Total number of grants in this snapshot.
    #[must_use]
    pub const fn grant_count(&self) -> usize {
        self.grants.len()
    }

    /// Number of revoked grant IDs recorded in this snapshot.
    #[must_use]
    pub fn revoked_count(&self) -> usize {
        self.revoked.len()
    }

    /// Number of consumed `snapshot_once` grant IDs recorded in this snapshot.
    #[must_use]
    pub fn consumed_count(&self) -> usize {
        self.consumed.len()
    }

    /// Number of delegated grants (those naming a parent grant) in this snapshot.
    #[must_use]
    pub fn delegated_count(&self) -> usize {
        self.grants.iter().filter(|g| g.parent.is_some()).count()
    }

    /// Number of root grants (those with no parent grant) in this snapshot.
    #[must_use]
    pub fn root_count(&self) -> usize {
        self.grants.iter().filter(|g| g.parent.is_none()).count()
    }
}

/// Why a snapshot did not load. Nothing is loaded when any check fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The snapshot's format is not one this crate reads.
    UnknownFormat(u32),
    /// Two grants share an id.
    DuplicateId(GrantId),
    /// This grant names a parent that is not in the snapshot, or its
    /// parent chain loops.
    UnknownParent(GrantId),
    /// This grant fails the grants model's checks.
    Invalid(GrantId, GrantError),
    /// A revocation or served snapshot names a grant not in the set.
    UnknownId(GrantId),
    /// A served snapshot names a grant that is not `snapshot_once`.
    NotSnapshotOnce(GrantId),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat(format) => write!(f, "unknown grant snapshot format {format}"),
            Self::DuplicateId(id) => write!(f, "grant {id} appears twice"),
            Self::UnknownParent(id) => write!(f, "grant {id} has no loadable parent"),
            Self::Invalid(id, err) => write!(f, "grant {id} is invalid: {err}"),
            Self::UnknownId(id) => write!(f, "{id} names no grant in the snapshot"),
            Self::NotSnapshotOnce(id) => write!(f, "grant {id} is not snapshot_once"),
        }
    }
}

impl LoadError {
    /// Stable machine-readable error code for structured logs and diagnostics.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownFormat(_) => "unknown_format",
            Self::DuplicateId(_) => "duplicate_id",
            Self::UnknownParent(_) => "unknown_parent",
            Self::Invalid(_, _) => "invalid",
            Self::UnknownId(_) => "unknown_id",
            Self::NotSnapshotOnce(_) => "not_snapshot_once",
        }
    }

    /// The offending grant ID, if this load error is associated with a specific
    /// grant.
    #[must_use]
    pub const fn grant_id(&self) -> Option<&GrantId> {
        match self {
            Self::UnknownFormat(_) => None,
            Self::DuplicateId(id)
            | Self::UnknownParent(id)
            | Self::Invalid(id, _)
            | Self::UnknownId(id)
            | Self::NotSnapshotOnce(id) => Some(id),
        }
    }
}

impl std::error::Error for LoadError {}

/// The delegator a stored delegated grant is re-checked against: its
/// issuer, as a member of the parent's group when the parent names one.
fn delegator_for(parent: &Grant, child: &Grant) -> Requester {
    let mut groups = BTreeSet::new();
    if let Subject::Group(group) = &parent.subject {
        groups.insert(group.clone());
    }
    Requester {
        identity: child.issuer.clone(),
        groups,
    }
}

impl GrantSet {
    /// The stored form of this set, parents before their children.
    #[must_use]
    pub fn to_snapshot(&self) -> GrantSetSnapshot {
        let mut ordered: Vec<Grant> = Vec::with_capacity(self.grants.len());
        let mut placed: BTreeSet<&GrantId> = BTreeSet::new();
        // Each pass places every grant whose parent is already placed;
        // a set built through the insert methods always finishes.
        while placed.len() < self.grants.len() {
            let before = placed.len();
            for grant in self.grants.values() {
                if placed.contains(&grant.id) {
                    continue;
                }
                if grant.parent.as_ref().is_none_or(|p| placed.contains(p)) {
                    placed.insert(&grant.id);
                    ordered.push(grant.clone());
                }
            }
            if placed.len() == before {
                break;
            }
        }
        GrantSetSnapshot {
            format: SNAPSHOT_FORMAT,
            grants: ordered,
            revoked: self.revoked.clone(),
            consumed: self.consumed.clone(),
        }
    }

    /// Loads a stored set, re-checking every grant (see the module
    /// docs). Grants may come in any order.
    ///
    /// # Errors
    ///
    /// A [`LoadError`] for the first check that failed; nothing loads.
    pub fn from_snapshot(snapshot: GrantSetSnapshot) -> Result<Self, LoadError> {
        if snapshot.format != SNAPSHOT_FORMAT {
            return Err(LoadError::UnknownFormat(snapshot.format));
        }
        let mut pending: BTreeMap<GrantId, Grant> = BTreeMap::new();
        for grant in snapshot.grants {
            if pending.contains_key(&grant.id) {
                return Err(LoadError::DuplicateId(grant.id));
            }
            pending.insert(grant.id.clone(), grant);
        }
        let mut set = Self::new();
        while !pending.is_empty() {
            let ready: Vec<GrantId> = pending
                .values()
                .filter(|grant| {
                    grant
                        .parent
                        .as_ref()
                        .is_none_or(|p| set.grants.contains_key(p))
                })
                .map(|grant| grant.id.clone())
                .collect();
            if ready.is_empty() {
                // Whatever is left names a missing parent or loops.
                if let Some(stuck) = pending.into_keys().next() {
                    return Err(LoadError::UnknownParent(stuck));
                }
                break;
            }
            for id in ready {
                let Some(grant) = pending.remove(&id) else {
                    continue;
                };
                grant
                    .validate()
                    .map_err(|err| LoadError::Invalid(id.clone(), err))?;
                if let Some(parent_id) = &grant.parent {
                    let parent = set
                        .grants
                        .get(parent_id)
                        .ok_or_else(|| LoadError::UnknownParent(id.clone()))?;
                    check_attenuation(parent, &grant, &delegator_for(parent, &grant))
                        .map_err(|err| LoadError::Invalid(id.clone(), err))?;
                }
                set.grants.insert(id, grant);
            }
        }
        for id in &snapshot.revoked {
            if !set.grants.contains_key(id) {
                return Err(LoadError::UnknownId(id.clone()));
            }
        }
        for id in &snapshot.consumed {
            match set.grants.get(id) {
                None => return Err(LoadError::UnknownId(id.clone())),
                Some(grant) if grant.duration != Duration::SnapshotOnce => {
                    return Err(LoadError::NotSnapshotOnce(id.clone()));
                }
                Some(_) => {}
            }
        }
        set.revoked = snapshot.revoked;
        set.consumed = snapshot.consumed;
        Ok(set)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{Delegation, Operation, Scope};

    fn root_grant(id: &str, duration: Duration, may_delegate: bool) -> Grant {
        Grant {
            id: GrantId(id.to_owned()),
            issuer: "owner".to_owned(),
            subject: Subject::Identity("alice".to_owned()),
            scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
            operations: BTreeSet::from([Operation::Read]),
            duration,
            delegation: Delegation {
                may_delegate,
                may_redelegate: false,
            },
            parent: None,
        }
    }

    #[test]
    fn snapshot_diagnostics_and_load_error_helpers() {
        let empty = GrantSet::new().to_snapshot();
        assert!(empty.is_supported_format());
        assert!(empty.is_empty());
        assert_eq!(empty.grant_count(), 0);
        assert_eq!(empty.root_count(), 0);
        assert_eq!(empty.delegated_count(), 0);
        assert_eq!(empty.revoked_count(), 0);
        assert_eq!(empty.consumed_count(), 0);

        let root = root_grant("g-root", Duration::Standing, true);
        let child = Grant {
            id: GrantId("g-child".to_owned()),
            issuer: "alice".to_owned(),
            subject: Subject::Identity("bob".to_owned()),
            scopes: BTreeSet::from([Scope::Object("doc-1".to_owned())]),
            operations: BTreeSet::from([Operation::Read]),
            duration: Duration::Standing,
            delegation: Delegation::default(),
            parent: Some(GrantId("g-root".to_owned())),
        };
        let once = root_grant("g-once", Duration::SnapshotOnce, false);

        let snapshot = GrantSetSnapshot {
            format: SNAPSHOT_FORMAT,
            grants: vec![root, child, once],
            revoked: BTreeSet::from([GrantId("g-child".to_owned())]),
            consumed: BTreeSet::from([GrantId("g-once".to_owned())]),
        };
        assert!(snapshot.is_supported_format());
        assert!(!snapshot.is_empty());
        assert_eq!(snapshot.grant_count(), 3);
        assert_eq!(snapshot.root_count(), 2);
        assert_eq!(snapshot.delegated_count(), 1);
        assert_eq!(snapshot.revoked_count(), 1);
        assert_eq!(snapshot.consumed_count(), 1);

        let loaded = GrantSet::from_snapshot(snapshot).expect("snapshot loads");
        let roundtrip = loaded.to_snapshot();
        assert_eq!(roundtrip.grant_count(), 3);
        assert_eq!(roundtrip.root_count(), 2);
        assert_eq!(roundtrip.delegated_count(), 1);
        assert_eq!(roundtrip.revoked_count(), 1);
        assert_eq!(roundtrip.consumed_count(), 1);

        let gid = GrantId("g-bad".to_owned());
        assert_eq!(LoadError::UnknownFormat(99).code(), "unknown_format");
        assert_eq!(LoadError::UnknownFormat(99).grant_id(), None);
        assert_eq!(LoadError::DuplicateId(gid.clone()).code(), "duplicate_id");
        assert_eq!(LoadError::DuplicateId(gid.clone()).grant_id(), Some(&gid));
        assert_eq!(
            LoadError::UnknownParent(gid.clone()).code(),
            "unknown_parent"
        );
        assert_eq!(
            LoadError::Invalid(gid.clone(), GrantError::EmptyScope).code(),
            "invalid"
        );
        assert_eq!(
            LoadError::Invalid(gid.clone(), GrantError::EmptyScope).grant_id(),
            Some(&gid)
        );
        assert_eq!(LoadError::UnknownId(gid.clone()).code(), "unknown_id");
        assert_eq!(
            LoadError::NotSnapshotOnce(gid.clone()).code(),
            "not_snapshot_once"
        );
        assert_eq!(
            LoadError::NotSnapshotOnce(gid.clone()).grant_id(),
            Some(&gid)
        );
    }
}
