//! Account membership derived from the event store in one read snapshot.
//! Account roles come exclusively from signed group.op actions. A signed
//! group.event can separately carry the administrator's choice of scheme.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::super::{EventStore, EventStoreStorage, compaction, ingest};
use super::{
    AuthId, GroupEvent, GroupRole, Hash, StoreError, author_of, bridge_action, corrupt, load,
    resolve, role_of,
};
use crate::groups::{Body, Outcome, Policy, event, fold};
use id_core::membership::body::{TAG, decode_body};

// Document admission replays every prefix to catch intervening removals.
// Refuse larger histories. Never authorize from a truncated prefix.
const MAX_EVENTS: usize = 256;

impl<B: EventStoreStorage> EventStore<B> {
    /// Reconstruct the complete applied account membership operations
    /// and encryption policy of one group in causal order. The policy
    /// carrier must be a canonical group.event signed by the group admin,
    /// with a matching author, group and signed frontier. Its inner ID
    /// is local to the payload. All output IDs are signed header hashes.
    /// The caller must independently synchronize the store, serialize its
    /// use with ingest and pin the signed document access frontier.
    ///
    /// Returns None for unknown, incomplete, unsupported or over-budget
    /// groups and whenever the membership and policy decisions disagree.
    ///
    /// # Errors
    ///
    /// Returns a store error on failed reads or inconsistent stored bytes.
    pub fn membership_history(&self, group: &Hash) -> Result<Option<Vec<GroupEvent>>, StoreError> {
        self.db.with_read(|rows| {
            let (stored, forks, headers) = load(rows)?;
            let residue = compaction::load_residue_rows(rows)?;
            let mut resolved = resolve(&stored, &forks, &headers, &residue)?;
            let Some(layer) = resolved.membership.as_mut().filter(|m| m.has_group(*group)) else {
                return Ok(None);
            };
            let Some(view) = resolved.projection.as_ref().and_then(|p| p.group(group)) else {
                return Ok(None);
            };
            let mut selected = BTreeMap::new();
            let Some(creator) = stored.iter().find(|s| s.event.id == *group) else {
                return Ok(None);
            };
            let admin = author_of(&creator.event);
            for item in &stored {
                let event = &item.event;
                let ext = &event.header.extensions;
                if event.id != *group && ext.group != Some(*group) {
                    continue;
                }
                if !resolved.applied.contains(&event.id) {
                    continue;
                }
                // Decoding the stored header verified its signature. Recheck the
                // exact body here. An actions-table entry alone can also come
                // from ingest_with_action, which is not proof of authorship.
                if item.action.is_none() {
                    if ext.kind != TAG
                        && ext.kind != event::TAG
                        && event.header.payload_hash.is_none()
                    {
                        continue;
                    }
                    // A withheld payload could conceal a pending removal.
                    // An unprivileged sender cannot introduce one and must
                    // not be able to freeze a group with a bare header.
                    if author_of(event) != admin {
                        let mut after = ext.after.clone();
                        after.extend(event.header.backlink);
                        let authority = layer
                            .access_at_position(&after, *group, author_of(event))
                            .map_err(|err| corrupt(err.to_string()))?;
                        if !authority.is_some_and(|role| role.is_manage()) {
                            continue;
                        }
                    }
                }
                let Some(body) = rows.get("bodies", event.id.as_bytes())? else {
                    return Ok(None);
                };
                ingest::committed(event, &body)
                    .map_err(|_| corrupt("membership body does not match its signed header"))?;
                let action = decode_body(&body).map_err(|err| corrupt(err.to_string()))?;
                if action != item.action {
                    return Ok(None);
                }
                if ext.kind == event::TAG {
                    // This profile has one admin, the creator. The fold
                    // checks that authority again at the causal position.
                    if author_of(event) != admin {
                        if action.is_some() {
                            return Ok(None);
                        }
                        continue;
                    }
                    let Ok(wire) = event::decode(&body) else {
                        return Ok(None);
                    };
                    let event::EventBody::Group(Body::Policy(policy)) = wire.body else {
                        continue;
                    };
                    if wire.author != admin
                        || wire.group != Some(*group)
                        || ext.after != wire.after
                        || wire.after.is_empty()
                        || selected.len() == MAX_EVENTS
                        || policy
                            != (Policy {
                                scheme: policy.scheme.clone(),
                                ..Policy::default()
                            })
                    {
                        return Ok(None);
                    }
                    selected.insert(
                        event.id,
                        GroupEvent {
                            id: event.id,
                            author: admin,
                            group: Some(*group),
                            after: Vec::new(),
                            at: wire.at,
                            body: Body::Policy(policy),
                        },
                    );
                    continue;
                }
                let Some(action) = action else {
                    if ext.kind == TAG {
                        return Ok(None);
                    }
                    continue;
                };
                if selected.len() == MAX_EVENTS || !layer.is_effective(&event.id) {
                    return Ok(None);
                }
                let Some(mapped) = bridge_action(event.id, author_of(event), ext.group, &action)
                else {
                    return Ok(None);
                };
                selected.insert(event.id, mapped);
            }
            let mut parents = HashMap::new();
            for event in stored.iter().map(|s| &s.event).chain(headers.iter()) {
                parents.insert(
                    event.id,
                    (
                        event.header.extensions.after.as_slice(),
                        event.header.backlink,
                    ),
                );
            }
            for item in &residue {
                parents.insert(item.id, (item.after.as_slice(), item.backlink));
            }
            let Some(events) = ordered(&parents, selected) else {
                return Ok(None);
            };
            let Ok(settled) = fold(&events) else {
                return Ok(None);
            };
            let Some(projected) = settled.group(group) else {
                return Ok(None);
            };
            let mut expected = view.clone();
            expected.policy.scheme.clone_from(&projected.policy.scheme);
            if projected != &expected
                || events
                    .iter()
                    .any(|e| settled.outcome(&e.id) != Some(&Outcome::Applied))
            {
                return Ok(None);
            }
            let members = layer.members(*group);
            let agrees = members.len() == view.members.len()
                && members.iter().all(|(id, access)| {
                    let AuthId::Key(key) = id else { return false };
                    let role = role_of(access);
                    view.members.get(key).is_some_and(|actual| {
                        *actual == role
                            || (*actual == GroupRole::Admin && role == GroupRole::Manage)
                    })
                });
            Ok(agrees.then_some(events))
        })
    }
}

// Contract the same signed edges as the admission layer, passing through
// unrelated content, other groups, compacted history and refused operations.
// Retain policy nodes too, since group.op itself cannot express a scheme.
fn ordered(
    parents: &HashMap<Hash, (&[Hash], Option<Hash>)>,
    mut pending: BTreeMap<Hash, GroupEvent>,
) -> Option<Vec<GroupEvent>> {
    let ids: BTreeSet<Hash> = pending.keys().copied().collect();
    for event in pending.values_mut() {
        let mut stack = vec![event.id];
        let mut seen = BTreeSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if id != event.id && ids.contains(&id) {
                event.after.push(id);
            } else {
                let (after, backlink) = parents.get(&id)?;
                stack.extend_from_slice(after);
                stack.extend(*backlink);
            }
        }
        event.after.sort_unstable();
    }
    let mut events = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let (&id, _) = pending
            .iter()
            .find(|(_, event)| event.after.iter().all(|id| !pending.contains_key(id)))?;
        events.push(pending.remove(&id)?);
    }
    Some(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        // Oracle: transitive reachability in the uncontracted signed DAG.
        // Every selected event must retain exactly its selected ancestors.
        #[test]
        fn test_contraction_preserves_membership_causality(
            graph in prop::collection::vec((any::<u16>(), any::<u8>(), any::<bool>()), 1..=16)
        ) {
            let ids: Vec<Hash> = (0..graph.len()).map(|i| Hash::digest(i.to_be_bytes())).collect();
            let mut edges = Vec::new();
            let mut selected = BTreeMap::new();
            let mut full: BTreeMap<Hash, BTreeSet<Hash>> = BTreeMap::new();
            for (index, &(mask, previous, keep)) in graph.iter().enumerate() {
                let id = ids[index];
                let after: Vec<Hash> = (0..index).filter(|&i| mask & (1 << i) != 0)
                    .map(|i| ids[i]).collect();
                let backlink = ids[..index].get(usize::from(previous) % (index + 1)).copied();
                let mut closure = BTreeSet::new();
                for &ancestor in after.iter().chain(&backlink) {
                    closure.insert(ancestor);
                    closure.extend(full[&ancestor].iter().copied());
                }
                full.insert(id, closure);
                edges.push((after, backlink));
                if keep {
                    selected.insert(id, GroupEvent {
                        id, author: [1; 32], group: Some(ids[0]),
                        after: vec![], at: None, body: Body::Join,
                    });
                }
            }
            let parents = ids.iter().copied().zip(edges.iter()
                .map(|(after, backlink)| (after.as_slice(), *backlink))).collect();
            let retained: BTreeSet<_> = selected.keys().copied().collect();
            let Some(events) = ordered(&parents, selected) else {
                return Err(TestCaseError::fail("acyclic graph did not resolve"));
            };
            prop_assert_eq!(events.len(), retained.len());
            let mut projected: BTreeMap<Hash, BTreeSet<Hash>> = BTreeMap::new();
            for event in events {
                let mut closure = BTreeSet::new();
                for parent in event.after {
                    prop_assert!(projected.contains_key(&parent));
                    closure.insert(parent);
                    closure.extend(projected[&parent].iter().copied());
                }
                let expected: BTreeSet<_> = full[&event.id].intersection(&retained).copied().collect();
                prop_assert_eq!(&closure, &expected);
                projected.insert(event.id, closure);
            }
        }
    }
}
