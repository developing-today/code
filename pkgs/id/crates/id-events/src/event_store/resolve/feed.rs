//! Account membership derived from the event store in one read snapshot.
//! Only the settled, account-key group.op profile has an unambiguous
//! mapping to both p2panda-auth and document access history.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{EventStore, EventStoreStorage, compaction, ingest};
use super::{AuthId, GroupEvent, GroupRole, Hash, Membership, StoreError, author_of,
    bridge_action, corrupt, load, resolve, role_of};
use crate::groups::{Outcome, fold};
use id_core::membership::body::{TAG, decode_body};

// Document admission replays every prefix to catch intervening removals.
// Refuse larger histories. Never authorize from a truncated prefix.
const MAX_EVENTS: usize = 256;

impl<B: EventStoreStorage> EventStore<B> {
    /// Reconstruct the complete applied account membership operations of
    /// one group in deterministic causal order. IDs are signed header hashes.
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
            let resolved = resolve(&stored, &forks, &headers, &residue)?;
            let Some(layer) = resolved.membership.as_ref().filter(|m| m.has_group(*group)) else {
                return Ok(None);
            };
            let Some(view) = resolved.projection.as_ref().and_then(|p| p.group(group)) else {
                return Ok(None);
            };
            let mut selected = BTreeMap::new();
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
                if item.action.is_none() && ext.kind != TAG && event.header.payload_hash.is_none() {
                    continue;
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
                let Some(action) = action else {
                    if ext.kind == TAG {
                        return Ok(None);
                    }
                    continue;
                };
                if selected.len() == MAX_EVENTS || !layer.is_effective(&event.id) {
                    return Ok(None);
                }
                let Some(mapped) = bridge_action(event.id, author_of(event), ext.group, &action) else {
                    return Ok(None);
                };
                selected.insert(event.id, mapped);
            }
            let Some(events) = ordered(layer, selected) else { return Ok(None) };
            let Ok(settled) = fold(&events) else { return Ok(None) };
            if settled.group(group) != Some(view)
                || events.iter().any(|e| settled.outcome(&e.id) != Some(&Outcome::Applied))
            {
                return Ok(None);
            }
            let members = layer.members(*group);
            let agrees = members.len() == view.members.len() && members.iter().all(|(id, access)| {
                let AuthId::Key(key) = id else { return false };
                let role = role_of(access);
                view.members.get(key).is_some_and(|actual| {
                    *actual == role || (*actual == GroupRole::Admin && role == GroupRole::Manage)
                })
            });
            Ok(agrees.then_some(events))
        })
    }
}

// Use the admission gate's per-group causal frontier, including backlinks
// and paths through content. Contract refused placeholders to their parents.
fn ordered(layer: &Membership, mut pending: BTreeMap<Hash, GroupEvent>) -> Option<Vec<GroupEvent>> {
    let ids: BTreeSet<Hash> = pending.keys().copied().collect();
    for event in pending.values_mut() {
        let mut stack = layer.dependencies(&event.id)?.to_vec();
        let mut seen = BTreeSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if ids.contains(&id) {
                event.after.push(id);
            } else {
                stack.extend_from_slice(layer.dependencies(&id)?);
            }
        }
        event.after.sort_unstable();
    }
    let mut events = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let id = pending.iter().find(|(_, event)| {
            event.after.iter().all(|id| !pending.contains_key(id))
        })?.0.to_owned();
        events.push(pending.remove(&id)?);
    }
    Some(events)
}
