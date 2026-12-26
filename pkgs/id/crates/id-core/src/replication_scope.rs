//! Reader policy as the scope of partial replication (#23072).
//!
//! [`crate::partial_replication`] takes its scope from the caller as a
//! closure and has no authority path of its own. [`PolicyScope`] is that
//! closure for the reader policy of [`crate::reader_policy`]: an object
//! is in a reader's slice only when its collection is registered and the
//! policy, deciding now, lets the reader read that collection's events
//! with a fresh decision. An offline host decides against the last
//! revision it knew, which may only cover copies already delivered, so it
//! puts nothing new into a slice.
//!
//! When the policy changes, [`reconcile`] re-checks every object the
//! peer holds and returns a reason-free scope exit for each one the
//! reader may no longer read, so a revocation reaches the peer without
//! waiting for the objects to change.

use crate::partial_replication::{IssuerStream, ObjectId, Update};
use crate::reader_policy::{Authorization, CollectionId, Operation, ReaderId, ReaderPolicy};

/// The slice one reader may hold under a reader policy.
#[derive(Debug, Clone, Copy)]
pub struct PolicyScope<'a, F> {
    policy: &'a ReaderPolicy,
    reader: ReaderId,
    collection_of: F,
}

impl<'a, F> PolicyScope<'a, F>
where
    F: Fn(&ObjectId) -> Option<CollectionId>,
{
    /// The scope of `reader` under `policy`, where `collection_of` names
    /// the collection an object belongs to, or `None` for an object in
    /// no collection, which is never in a slice.
    pub const fn new(policy: &'a ReaderPolicy, reader: ReaderId, collection_of: F) -> Self {
        Self {
            policy,
            reader,
            collection_of,
        }
    }

    /// Whether `object` is in the reader's slice now.
    pub fn covers(&self, object: &ObjectId) -> bool {
        (self.collection_of)(object).is_some_and(|collection| {
            self.policy
                .decide(&self.reader, &collection, Operation::ReadEvents)
                .authorization()
                .is_some_and(Authorization::may_deliver)
        })
    }
}

/// Re-check every object `stream`'s peer holds against `scope` at `now`,
/// returning a scope exit for each one no longer covered, in object
/// order.
pub fn reconcile<F>(stream: &mut IssuerStream, scope: &PolicyScope<'_, F>, now: u64) -> Vec<Update>
where
    F: Fn(&ObjectId) -> Option<CollectionId>,
{
    let held: Vec<ObjectId> = stream.held().copied().collect();
    let covers = |id: &ObjectId| scope.covers(id);
    held.iter()
        .filter_map(|id| stream.recheck(id, now, &covers))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::id_shape::{ContentId, HashProfile};
    use crate::partial_replication::{
        Change, DeliveredRef, Grant, Lifetime, Operations, PlaceholderKey, Reference, SourceObject,
        UpdateKind,
    };
    use crate::reader_policy::GrantChange;

    const READER: ReaderId = [7; 32];
    const NOTES: CollectionId = [1; 32];
    const MAIL: CollectionId = [2; 32];

    fn object(n: u8, refs: Vec<Reference>) -> SourceObject {
        SourceObject {
            id: [n; 32],
            content: ContentId::new(HashProfile::RawBlake3_256, [n; 32]),
            refs,
        }
    }

    fn world() -> (Vec<SourceObject>, BTreeMap<ObjectId, CollectionId>) {
        let objects = vec![
            object(
                10,
                vec![Reference {
                    field: "reply_to".to_owned(),
                    target: [20; 32],
                    optional: false,
                }],
            ),
            object(11, Vec::new()),
            object(20, Vec::new()),
        ];
        let collections = BTreeMap::from([([10; 32], NOTES), ([11; 32], NOTES), ([20; 32], MAIL)]);
        (objects, collections)
    }

    fn policy(read_notes: bool) -> ReaderPolicy {
        let mut log = vec![GrantChange::Register(NOTES), GrantChange::Register(MAIL)];
        if read_notes {
            log.push(GrantChange::Grant {
                reader: READER,
                collection: NOTES,
                operation: Operation::ReadEvents,
            });
        }
        ReaderPolicy::from_log(&log)
    }

    fn stream() -> IssuerStream {
        let grant = Grant::new(
            [9; 32],
            Operations {
                read: true,
                subscribe: true,
                write: false,
                append: false,
            },
            Lifetime::Standing,
            false,
        )
        .unwrap();
        IssuerStream::new(grant, PlaceholderKey::derive(&[3; 32], &[9; 32]))
    }

    #[test]
    fn the_slice_is_what_the_policy_lets_the_reader_read() {
        let (objects, collections) = world();
        let policy = policy(true);
        let scope = PolicyScope::new(&policy, READER, |id: &ObjectId| {
            collections.get(id).copied()
        });
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        let mut stream = stream();
        let snapshot = stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        let ids: Vec<ObjectId> = snapshot.objects.iter().map(|o| o.id).collect();
        assert_eq!(ids, vec![[10; 32], [11; 32]]);
        assert!(matches!(
            snapshot.objects[0].refs[0],
            DeliveredRef::Placeholder { .. }
        ));
        assert!(
            !scope.covers(&[99; 32]),
            "an object in no collection is never covered"
        );
    }

    #[test]
    fn a_revocation_reaches_the_peer_as_scope_exits() {
        let (objects, collections) = world();
        let collection_of = |id: &ObjectId| collections.get(id).copied();
        let mut granted = policy(true);
        let mut stream = stream();
        {
            let scope = PolicyScope::new(&granted, READER, collection_of);
            let covers = |id: &ObjectId| scope.covers(id);
            let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
            stream.snapshot(0, &objects, &covers, &lookup).unwrap();
            assert_eq!(reconcile(&mut stream, &scope, 1), Vec::new());
        }
        granted.apply(&GrantChange::Revoke {
            reader: READER,
            collection: NOTES,
            operation: Operation::ReadEvents,
        });
        let scope = PolicyScope::new(&granted, READER, collection_of);
        let exits = reconcile(&mut stream, &scope, 2);
        let kinds: Vec<UpdateKind> = exits.into_iter().map(|u| u.kind).collect();
        assert_eq!(
            kinds,
            vec![
                UpdateKind::ScopeExit([10; 32]),
                UpdateKind::ScopeExit([11; 32])
            ]
        );
        assert_eq!(stream.held().count(), 0);
        let covers = |id: &ObjectId| scope.covers(id);
        assert_eq!(stream.emit(Change::Upsert(&objects[1]), 3, &covers), None);
    }

    #[test]
    fn an_offline_host_puts_nothing_new_in_a_slice() {
        let (objects, collections) = world();
        let mut offline = policy(true);
        offline.set_offline(true);
        let scope = PolicyScope::new(&offline, READER, |id: &ObjectId| {
            collections.get(id).copied()
        });
        let covers = |id: &ObjectId| scope.covers(id);
        let lookup = |id: &ObjectId| objects.iter().find(|o| o.id == *id);
        let snapshot = stream().snapshot(0, &objects, &covers, &lookup).unwrap();
        assert_eq!(snapshot.objects.len(), 0);
        let ungranted = policy(false);
        let scope = PolicyScope::new(&ungranted, READER, |id: &ObjectId| {
            collections.get(id).copied()
        });
        assert!(!scope.covers(&[10; 32]));
    }
}
