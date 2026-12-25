//! The `DataScheme` membership: the roster the adapter keeps for the crate.
//!
//! The crate's test membership (`TestDgm`) is not used. The roster follows the control messages the
//! crate processes: `add` and `remove` change it, and `from_welcome` takes the adder's roster from a
//! welcome. The adapter checks it against the group model after each local membership change (see
//! [`super::scheme`]).

use std::collections::{BTreeSet, HashSet};
use std::convert::Infallible;

use p2panda_core::{Hash, VerifyingKey};
use p2panda_encryption::traits::GroupMembership;
use serde::{Deserialize, Serialize};

/// The `DataScheme` membership. A member is its verifying key, and an operation is its envelope hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster;

/// The members one device believes are in the group. Kept sorted, so every device serializes the
/// same members to the same bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterState {
    members: BTreeSet<VerifyingKey>,
}

impl RosterState {
    /// Returns the number of members currently tracked in the roster.
    #[must_use]
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Returns `true` when the roster contains no members.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Returns `true` when `member` is present in the roster.
    #[must_use]
    pub fn contains(&self, member: &VerifyingKey) -> bool {
        self.members.contains(member)
    }

    /// Iterates over the roster's members in deterministic sorted order.
    pub fn iter(&self) -> std::collections::btree_set::Iter<'_, VerifyingKey> {
        self.members.iter()
    }
}

impl Roster {
    /// An empty roster, before a create or a welcome.
    pub const fn initial_state() -> RosterState {
        RosterState {
            members: BTreeSet::new(),
        }
    }
}

impl GroupMembership<VerifyingKey, Hash> for Roster {
    type State = RosterState;

    type Error = Infallible;

    fn create(
        _my_id: VerifyingKey,
        initial_members: &[VerifyingKey],
    ) -> Result<Self::State, Self::Error> {
        Ok(RosterState {
            members: initial_members.iter().copied().collect(),
        })
    }

    /// The welcome carries the adder's roster from before the add, so it lacks the joiner. The
    /// joiner is put back by the crate's `process_welcome`, in the vendored fork (P4.2).
    fn from_welcome(_my_id: VerifyingKey, y: Self::State) -> Result<Self::State, Self::Error> {
        Ok(y)
    }

    fn add(
        mut y: Self::State,
        _adder: VerifyingKey,
        added: VerifyingKey,
        _operation_id: Hash,
    ) -> Result<Self::State, Self::Error> {
        y.members.insert(added);
        Ok(y)
    }

    fn remove(
        mut y: Self::State,
        _remover: VerifyingKey,
        removed: &VerifyingKey,
        _operation_id: Hash,
    ) -> Result<Self::State, Self::Error> {
        y.members.remove(removed);
        Ok(y)
    }

    fn members(y: &Self::State) -> Result<HashSet<VerifyingKey>, Self::Error> {
        Ok(y.members.iter().copied().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p2panda_core::SigningKey;

    fn vk(seed: u8) -> VerifyingKey {
        SigningKey::from_bytes(&[seed; 32]).verifying_key()
    }

    #[test]
    fn roster_state_observability_and_membership_transitions() {
        let initial = Roster::initial_state();
        assert!(initial.is_empty());
        assert_eq!(initial.len(), 0);

        let alice = vk(1);
        let bob = vk(2);
        let carol = vk(3);
        let op1 = Hash::digest(b"op-1");
        let op2 = Hash::digest(b"op-2");

        let Ok(created) = Roster::create(alice, &[bob, alice]) else {
            assert!(false, "Roster::create is infallible");
            return;
        };
        assert!(!created.is_empty());
        assert_eq!(created.len(), 2);
        assert!(created.contains(&alice));
        assert!(created.contains(&bob));
        assert!(!created.contains(&carol));
        assert_eq!(created.iter().count(), 2);

        let Ok(added) = Roster::add(created, alice, carol, op1) else {
            assert!(false, "Roster::add is infallible");
            return;
        };
        assert_eq!(added.len(), 3);
        assert!(added.contains(&carol));

        let Ok(welcomed) = Roster::from_welcome(carol, added.clone()) else {
            assert!(false, "Roster::from_welcome is infallible");
            return;
        };
        assert_eq!(welcomed, added);

        let Ok(removed) = Roster::remove(added, alice, &bob, op2) else {
            assert!(false, "Roster::remove is infallible");
            return;
        };
        assert_eq!(removed.len(), 2);
        assert!(!removed.contains(&bob));

        let Ok(member_set) = Roster::members(&removed) else {
            assert!(false, "Roster::members is infallible");
            return;
        };
        assert_eq!(member_set.len(), 2);
        assert!(member_set.contains(&alice));
        assert!(member_set.contains(&carol));
    }
}
