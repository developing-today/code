//! Writer-set objects in the store (writer-set spec §§4–5; issue #6690,
//! follow-up to #5545).
//!
//! The pure projection lives in [`crate::idset::view`]: it runs over a pinned
//! snapshot and never consults live store state. This module is the wiring
//! that lets it run against what a store actually holds:
//!
//! - **Body retention.** Single-event ingest and range sync retain the verified
//!   generic payload and index the writer object in the same transaction. For
//!   stores written by an earlier range receiver, point reads fall back to the
//!   generic body, while `reindex_writer_bodies_page` repairs discovery in
//!   bounded passes without scanning the store on every open.
//! - **Reads.** [`EventStore::stored_writer_set`] and
//!   [`EventStore::stored_rescind`] decode a retained body and cross-check it
//!   against the stored header: kind, author/owner, sequence/version, and the
//!   payload hash commitment. A body that disagrees with its header is
//!   corruption, never a usable object.
//! - **Snapshots.** [`EventStore::group_members_snapshot`] builds the
//!   one-level [`GroupMembers`] a projection needs from the store's resolved
//!   group state (the same load + resolve path as [`EventStore::roster`]),
//!   pinned under the caller's `(frontier, resolution)` tuple.
//! - **Projection + discovery.** [`EventStore::expand_stored_writer_set`]
//!   expands one stored set at its own publishing frontier, and
//!   [`EventStore::discover_writer_sets`] is the subject-first discovery
//!   query over every stored set: filter by scope (the set's subject), each
//!   hit carrying the set and its expanded writers — both sides of the set,
//!   not the set alone.
//!
//! The snapshot a store can offer today is its *resolved* state: the fold of
//! every applied group event it holds. Frontier-historical resolution —
//! membership as of an older causal position — stays with the membership
//! layer's pinned expander ([`crate::idset::expand`]); the tuple recorded on
//! the snapshot names the caller's pin so a result is never presented as
//! resolved under a different snapshot than it was.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::ops::Bound::{Excluded, Unbounded};

use p2panda_core::Hash;
use redb::{ReadableDatabase, ReadableTable};

use crate::groups::Role;
use crate::idset::view::{ExpandedWriters, GroupMembers, ProjectionError, expand_set};
use crate::idset::{IdsetError, Rescind, WriterSet, decode_rescind_body, decode_writer_body};
use id_core::waiting::AuthorKey;

use super::{EventStore, StoreError, WRITER_SET_BODIES, resolve};

/// Why a stored writer-set object cannot be read or expanded.
#[derive(Debug, thiserror::Error)]
pub enum WriterSetStoreError {
    /// The underlying store read or write failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The retained body is not a valid object of its kind.
    #[error(transparent)]
    Body(#[from] IdsetError),
    /// No applied writer-set event has this ID.
    #[error("no stored writer-set event {0}")]
    NoSuchSet(Hash),
    /// The stored event or its retained body disagrees with the other: the
    /// event is not of the expected kind, its author is not the object's
    /// owner, its sequence is not the object's version, or its payload hash
    /// does not commit to the body.
    #[error("stored writer-set event {0} does not match its body")]
    Mismatch(Hash),
    /// The projection could not be evaluated over the store's snapshot.
    #[error(transparent)]
    Projection(#[from] ProjectionError),
}

/// One discovery hit: a stored writer set and the writers it expands to
/// under the query's resolution snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredWriterSet {
    /// The event that published this version of the set.
    pub event_id: Hash,
    /// The set object, as decoded from its retained body.
    pub set: WriterSet,
    /// The set expanded at its publishing frontier under the query's
    /// resolution: who the set admits, after exclusions.
    pub expanded: ExpandedWriters,
}

impl EventStore {
    /// Builds a projection input from a retained signed writer-set or rescind event.
    ///
    /// Returns `None` for absent, unapplied, bodyless, or unrelated events.
    /// Group entries use the current resolved-state snapshots described in this module,
    /// not frontier-historical membership.
    ///
    /// # Errors
    ///
    /// Returns body/header validation, storage, or projection errors.
    pub fn stored_owner_version(
        &self,
        id: &Hash,
        resolution: &Hash,
    ) -> Result<Option<crate::idset::project::OwnerVersion>, WriterSetStoreError> {
        use crate::idset::project::OwnerVersion;

        if let Some(set) = self.stored_writer_set(id)? {
            let event = self
                .event_by_id(id)?
                .ok_or(WriterSetStoreError::NoSuchSet(*id))?;
            let mut frontier = event.header.extensions.after.clone();
            if let Some(backlink) = event.header.backlink
                && !frontier.contains(&backlink)
            {
                frontier.push(backlink);
            }
            let mut groups = Vec::new();
            let mut seen = Vec::new();
            for entry in set.entries.iter().chain(set.excludes.0.iter()) {
                if let crate::idset::Entry::Group { id: group, .. } = entry
                    && !seen.contains(group)
                {
                    seen.push(*group);
                    groups.push(self.group_members_at_frontier(
                        group,
                        frontier.clone(),
                        resolution,
                    )?);
                }
            }
            return Ok(Some(OwnerVersion::admission(
                *id, &set, &frontier, resolution, &groups,
            )?));
        }
        let Some(rescind) = self.stored_rescind(id)? else {
            return Ok(None);
        };
        let Some(event) = self.event_by_id(id)? else {
            return Ok(None);
        };
        let owner = resolve::author_of(&event);
        let seq = u64::from(event.header.seq_num);
        let mut frontier = event.header.extensions.after.clone();
        if let Some(backlink) = event.header.backlink
            && !frontier.contains(&backlink)
        {
            frontier.push(backlink);
        }
        let groups = match &rescind.target {
            crate::idset::Entry::Group { id: group, .. } => {
                vec![self.group_members_at_frontier(group, frontier.clone(), resolution)?]
            }
            _ => Vec::new(),
        };
        Ok(Some(OwnerVersion::rescind(
            *id, seq, owner, &rescind, &frontier, resolution, &groups,
        )?))
    }

    /// The retained body of the event with this ID, when one was ingested
    /// with a writer-set, rescind, or signed view and indexed for discovery.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails.
    pub fn writer_set_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        let txn = self.db.begin_read()?;
        let bodies = txn.open_table(WRITER_SET_BODIES)?;
        let row = bodies.get(id.as_bytes().as_slice())?;
        Ok(row.map(|body| body.value().to_vec()))
    }

    /// The stored writer set published by the event with this ID.
    ///
    /// Returns `None` when the event is not an applied writer-set event or
    /// no body was retained for it. A retained body that disagrees with its
    /// header — kind, owner, version, or the payload hash commitment — is an
    /// error, not an absent set.
    ///
    /// # Errors
    ///
    /// Returns [`WriterSetStoreError::Mismatch`] when the body and the header
    /// disagree, [`WriterSetStoreError::Body`] when the body does not decode,
    /// or a store error when a read fails.
    pub fn stored_writer_set(&self, id: &Hash) -> Result<Option<WriterSet>, WriterSetStoreError> {
        let Some((event, body)) = self.writer_object_parts(id, crate::idset::WRITER_KIND)? else {
            return Ok(None);
        };
        let set = decode_writer_body(&body)?;
        let author = resolve::author_of(&event);
        if set.owner != author || set.version != u64::from(event.header.seq_num) {
            return Err(WriterSetStoreError::Mismatch(*id));
        }
        Ok(Some(set))
    }

    /// The stored rescind published by the event with this ID, under the same
    /// rules as [`EventStore::stored_writer_set`]. A rescind carries no owner
    /// or version of its own — its set is named in the body — so the check is
    /// kind plus the payload hash commitment.
    ///
    /// # Errors
    ///
    /// The same errors as [`EventStore::stored_writer_set`].
    pub fn stored_rescind(&self, id: &Hash) -> Result<Option<Rescind>, WriterSetStoreError> {
        let Some((_event, body)) = self.writer_object_parts(id, crate::idset::RESCIND_KIND)? else {
            return Ok(None);
        };
        Ok(Some(decode_rescind_body(&body)?))
    }

    /// Read an applied signed view descriptor by event ID. This verifies
    /// the descriptor's body commitment and owner, not its referenced set
    /// or frontier, and does not construct or admit a projection.
    ///
    /// # Errors
    /// Returns the same body, header, or store errors as
    /// [`EventStore::stored_writer_set`].
    pub fn stored_view_descriptor(
        &self,
        id: &Hash,
    ) -> Result<Option<crate::idset::ViewDescriptor>, WriterSetStoreError> {
        let Some((event, body)) = self.writer_object_parts(id, crate::idset::VIEW_KIND)? else {
            return Ok(None);
        };
        let descriptor = crate::idset::decode_view_body(&body)?;
        if descriptor.owner != resolve::author_of(&event) {
            return Err(WriterSetStoreError::Mismatch(*id));
        }
        Ok(Some(descriptor))
    }

    /// The event and retained body behind a writer-object read: the event
    /// must be stored, applied, and of `kind`, the body must be retained, and
    /// the header must commit to the body by payload hash.
    fn writer_object_parts(
        &self,
        id: &Hash,
        kind: &str,
    ) -> Result<Option<(id_store::chain::Event, Vec<u8>)>, WriterSetStoreError> {
        let Some(event) = self.event_by_id(id)? else {
            return Ok(None);
        };
        if event.header.extensions.kind != kind || !self.event_applied(id)? {
            return Ok(None);
        }
        let body = match self.writer_set_body(id)? {
            Some(body) => body,
            None => match self.stored_body(id)? {
                Some(body) => body,
                None => return Ok(None),
            },
        };
        if super::ingest::committed(&event, &body).is_err() {
            return Err(WriterSetStoreError::Mismatch(*id));
        }
        Ok(Some((event, body)))
    }

    /// The one-level membership snapshot of `group` from the store's
    /// resolved state, pinned under `(frontier, resolution)`.
    ///
    /// Members and roles come from the group fold over every applied group
    /// event the store holds — the same resolution [`EventStore::roster`]
    /// reports, with roles kept. A group the store does not know resolves to
    /// an empty snapshot: the projection then admits nobody through that
    /// group entry, rather than failing the whole expansion.
    ///
    /// # Errors
    ///
    /// Returns a store error when the resolution cannot be loaded.
    pub fn group_members_snapshot(
        &self,
        group: &Hash,
        frontier: Vec<Hash>,
        resolution: &Hash,
    ) -> Result<GroupMembers, StoreError> {
        let mut txn = self.db.begin_read()?;
        let (stored, forks, headers) = resolve::load(&mut txn)?;
        let residue = super::compaction::load_residue_read(&txn)?;
        let resolved = resolve::resolve(&stored, &forks, &headers, &residue)?;
        let members: BTreeMap<AuthorKey, Role> = resolved
            .projection
            .as_ref()
            .and_then(|projection| projection.group(group))
            .map(|view| view.members.clone())
            .unwrap_or_default();
        Ok(GroupMembers::new(*group, frontier, *resolution, members))
    }

    fn group_members_at_frontier(
        &self,
        group: &Hash,
        frontier: Vec<Hash>,
        resolution: &Hash,
    ) -> Result<GroupMembers, StoreError> {
        use std::collections::{HashMap, HashSet, VecDeque};

        let mut txn = self.db.begin_read()?;
        let (stored, forks, headers) = resolve::load(&mut txn)?;
        let residue = super::compaction::load_residue_read(&txn)?;
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        for item in &stored {
            let mut deps = item.event.header.extensions.after.clone();
            if let Some(backlink) = item.event.header.backlink {
                deps.push(backlink);
            }
            parents.insert(item.event.id, deps);
        }
        for header in &headers {
            let mut deps = header.header.extensions.after.clone();
            if let Some(backlink) = header.header.backlink {
                deps.push(backlink);
            }
            parents.entry(header.id).or_insert(deps);
        }
        for item in &residue {
            let mut deps = item.after.clone();
            if let Some(backlink) = item.backlink {
                deps.push(backlink);
            }
            parents.entry(item.id).or_insert(deps);
        }
        let mut ancestors: HashSet<Hash> = HashSet::new();
        let mut queue: VecDeque<Hash> = VecDeque::new();
        for tip in &frontier {
            if parents.contains_key(tip) && ancestors.insert(*tip) {
                queue.push_back(*tip);
            }
        }
        while let Some(id) = queue.pop_front() {
            if let Some(deps) = parents.get(&id) {
                for dep in deps {
                    if parents.contains_key(dep) && ancestors.insert(*dep) {
                        queue.push_back(*dep);
                    }
                }
            }
        }
        let resolved = if ancestors.is_empty() {
            resolve::resolve(&stored, &forks, &headers, &residue)?
        } else {
            let f_stored: Vec<_> = stored
                .into_iter()
                .filter(|item| ancestors.contains(&item.event.id))
                .collect();
            let f_headers: Vec<_> = headers
                .into_iter()
                .filter(|header| ancestors.contains(&header.id))
                .collect();
            let f_residue: Vec<_> = residue
                .into_iter()
                .filter(|item| ancestors.contains(&item.id))
                .collect();
            resolve::resolve(&f_stored, &forks, &f_headers, &f_residue)?
        };
        let members: BTreeMap<AuthorKey, Role> = resolved
            .projection
            .as_ref()
            .and_then(|projection| projection.group(group))
            .map(|view| view.members.clone())
            .unwrap_or_default();
        Ok(GroupMembers::new(*group, frontier, *resolution, members))
    }

    /// Expands the stored writer set published by `id` at the set event's
    /// own publishing frontier (its signed `after` dependencies and
    /// backlink), under `resolution`.
    ///
    /// With `retro`, only entries marked `include_history` contribute, per
    /// the projection's retro rule; exclusions always apply.
    ///
    /// # Errors
    ///
    /// Returns [`WriterSetStoreError::NoSuchSet`] when no applied writer set
    /// has this ID, or the read/projection error that stopped the expansion.
    pub fn expand_stored_writer_set(
        &self,
        id: &Hash,
        resolution: &Hash,
        retro: bool,
    ) -> Result<ExpandedWriters, WriterSetStoreError> {
        let Some(set) = self.stored_writer_set(id)? else {
            return Err(WriterSetStoreError::NoSuchSet(*id));
        };
        let event = self
            .event_by_id(id)?
            .ok_or(WriterSetStoreError::NoSuchSet(*id))?;
        let mut frontier: Vec<Hash> = event.header.extensions.after.clone();
        if let Some(backlink) = event.header.backlink
            && !frontier.contains(&backlink)
        {
            frontier.push(backlink);
        }
        let mut groups = Vec::new();
        let mut seen = Vec::new();
        for entry in set.entries.iter().chain(set.excludes.0.iter()) {
            if let crate::idset::Entry::Group { id: group, .. } = entry
                && !seen.contains(group)
            {
                seen.push(*group);
                groups.push(self.group_members_at_frontier(group, frontier.clone(), resolution)?);
            }
        }
        Ok(expand_set(&set, &frontier, resolution, &groups, retro)?)
    }

    /// The discovery query (spec §5): every stored writer set whose scope is
    /// `scope` — or every stored set when `scope` is `None` — each expanded
    /// at its publishing frontier under `resolution`. Hits are ordered by
    /// publishing event ID, so the result is deterministic for a given store
    /// state.
    ///
    /// A stored set whose expansion fails is reported as the error that
    /// stopped it: discovery surfaces its hits whole or says why it cannot,
    /// it never silently drops a set.
    ///
    /// # Errors
    ///
    /// Returns the first read or projection error that stops the scan.
    pub fn discover_writer_sets(
        &self,
        scope: Option<&str>,
        resolution: &Hash,
    ) -> Result<Vec<DiscoveredWriterSet>, WriterSetStoreError> {
        let mut ids = Vec::new();
        {
            let txn = self.db.begin_read().map_err(StoreError::from)?;
            let bodies = txn
                .open_table(WRITER_SET_BODIES)
                .map_err(StoreError::from)?;
            for row in bodies.iter().map_err(StoreError::from)? {
                let (key, _body) = row.map_err(StoreError::from)?;
                let bytes: [u8; 32] = key.value().try_into().map_err(|_| {
                    StoreError::Corrupt("a writer-set body key is not a hash".to_owned())
                })?;
                ids.push(Hash::from(bytes));
            }
        }
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let mut hits = Vec::new();
        for id in ids {
            let Some(set) = self.stored_writer_set(&id)? else {
                continue;
            };
            if scope.is_some() && set.scope.as_deref() != scope {
                continue;
            }
            let expanded = self.expand_stored_writer_set(&id, resolution, false)?;
            hits.push(DiscoveredWriterSet {
                event_id: id,
                set,
                expanded,
            });
        }
        Ok(hits)
    }

    /// Bound the existing local writer-set discovery to at most 256 examined
    /// retained rows (and one key of lookahead). `after` is an exclusive
    /// event-ID cursor. The returned cursor is after the last examined row,
    /// so a filtered page can contain zero hits and still have a continuation.
    /// Cursors are local to a caller holding the same scope and resolution;
    /// separate calls do not provide a snapshot over concurrent writes.
    /// The cursor may name a filtered row and is not for a public response.
    ///
    /// # Errors
    ///
    /// Returns the first read or projection error from this page.
    pub fn discover_writer_sets_page(
        &self,
        scope: Option<&str>,
        resolution: &Hash,
        after: Option<&Hash>,
        scan_limit: NonZeroUsize,
    ) -> Result<(Vec<DiscoveredWriterSet>, Option<Hash>), WriterSetStoreError> {
        let limit = scan_limit.get().min(256);
        let bound = after.map_or(Unbounded, |id| Excluded(id.as_bytes().as_slice()));
        let mut ids = Vec::new();
        let more = {
            let txn = self.db.begin_read().map_err(StoreError::from)?;
            let bodies = txn
                .open_table(WRITER_SET_BODIES)
                .map_err(StoreError::from)?;
            let mut rows = bodies.range((bound, Unbounded)).map_err(StoreError::from)?;
            for row in rows.by_ref().take(limit) {
                let (key, _) = row.map_err(StoreError::from)?;
                let bytes: [u8; 32] = key.value().try_into().map_err(|_| {
                    StoreError::Corrupt("a writer-set body key is not a hash".to_owned())
                })?;
                ids.push(Hash::from(bytes));
            }
            rows.next().transpose().map_err(StoreError::from)?.is_some()
        };
        let next = if more { ids.last().copied() } else { None };
        let mut hits = Vec::new();
        for id in ids {
            let Some(set) = self.stored_writer_set(&id)? else {
                continue;
            };
            if scope.is_some() && set.scope.as_deref() != scope {
                continue;
            }
            let expanded = self.expand_stored_writer_set(&id, resolution, false)?;
            hits.push(DiscoveredWriterSet {
                event_id: id,
                set,
                expanded,
            });
        }
        Ok((hits, next))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::idset::project::{Scope, View, project};
    use crate::idset::{Entry, Excludes, encode_writer_body};
    use id_core::membership::AuthId;
    use id_core::waiting::WaitingLimits;
    use id_store::chain::{ChainExt, sign};
    use id_store::event_types::Ingest;
    use p2panda_auth::group::{GroupAction, GroupMember};
    use p2panda_core::SigningKey;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn ingest(
        store: &mut EventStore,
        key: &SigningKey,
        seq: u32,
        backlink: Option<Hash>,
        after: Vec<Hash>,
        kind: &str,
        body: Option<&[u8]>,
    ) -> Hash {
        let event = sign(
            key,
            seq,
            backlink,
            body,
            ChainExt {
                kind: kind.to_owned(),
                group: None,
                after,
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        assert!(matches!(
            store.ingest_with_body(&event.bytes, body, 0).unwrap(),
            Ingest::Accepted { .. }
        ));
        event.id
    }

    fn ingest_group(
        store: &mut EventStore,
        key: &SigningKey,
        seq: u32,
        backlink: Option<Hash>,
        after: Vec<Hash>,
        group: Option<Hash>,
        action: &GroupAction<AuthId, ()>,
    ) -> Hash {
        let body = id_core::membership::body::encode_body(action).unwrap();
        let event = sign(
            key,
            seq,
            backlink,
            Some(&body),
            ChainExt {
                kind: "group.op".to_owned(),
                group,
                after,
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        assert!(matches!(
            store
                .ingest_with_body(&event.bytes, Some(&body), 0)
                .unwrap(),
            Ingest::Accepted { .. }
        ));
        event.id
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]
        /// Oracle: accepting storage never admits a stranger; only explicit
        /// include-history admission counts a claim preceding the set version.
        #[test]
        fn test_retained_history_counts_only_when_explicit(
            seed in 2u8..=200,
            include_history in any::<bool>(),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            let owner = SigningKey::from_bytes(&[1; 32]);
            let stranger = SigningKey::from_bytes(&[seed; 32]);
            let set = WriterSet {
                set_id: Hash::digest(b"view"),
                version: 0,
                owner: *owner.verifying_key().as_bytes(),
                scope: None,
                entries: vec![],
                excludes: Excludes::default(),
            };
            let body = encode_writer_body(&set).unwrap();
            let v0 = ingest(&mut store, &owner, 0, None, vec![], crate::idset::WRITER_KIND, Some(&body));
            let claim = ingest(&mut store, &stranger, 0, None, vec![v0], "didit.record", None);
            let resolution = Hash::digest(b"resolution");
            let first = store.stored_owner_version(&v0, &resolution).unwrap().unwrap();
            let mut view = View {
                view_id: Hash::digest(b"view-config"),
                config_seq: 0,
                config_event: v0,
                owner: set.owner,
                set_id: set.set_id,
                set_seq: 0,
                frontier: vec![claim],
                resolution,
                subject_scope: Scope::Any,
                kind_scope: Scope::Any,
                exceptions: BTreeSet::new(),
            };
            let snapshot = store.causal_snapshot(&[claim]).unwrap();
            let before = project(&view, &[first.clone()], &snapshot, &[claim]).unwrap();
            prop_assert!(before.counted.is_empty());
            prop_assert_eq!(before.uncounted.len(), 1);
            let admitted = WriterSet {
                version: 1,
                entries: vec![Entry::Key {
                    author: *stranger.verifying_key().as_bytes(),
                    include_history,
                }],
                ..set
            };
            let body = encode_writer_body(&admitted).unwrap();
            let v1 = ingest(&mut store, &owner, 1, Some(v0), vec![claim], crate::idset::WRITER_KIND, Some(&body));
            // Reopen: projection inputs really come from persisted signed bodies.
            drop(store);
            let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            let second = store.stored_owner_version(&v1, &resolution).unwrap().unwrap();
            prop_assert_eq!(second.seq, 1);
            view.set_seq = 1;
            view.frontier = vec![v1];
            let snapshot = store.causal_snapshot(&[v1]).unwrap();
            let after = project(&view, &[first, second], &snapshot, &[claim]).unwrap();
            prop_assert_eq!(after.counted.len(), usize::from(include_history));
            prop_assert_eq!(after.uncounted.len(), usize::from(!include_history));
            prop_assert!(store.event_by_id(&claim).unwrap().is_some());
        }
    }

    #[test]
    fn writer_set_group_expansion_uses_its_pinned_membership_frontier() {
        // Oracle: a writer set observes the membership at its signed causal
        // frontier; a later removal changes the current roster, not that set.
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let owner = SigningKey::from_bytes(&[51; 32]);
        let member = SigningKey::from_bytes(&[52; 32]);
        let owner_author = *owner.verifying_key().as_bytes();
        let member_author = *member.verifying_key().as_bytes();
        let create = GroupAction::Create {
            initial_members: vec![
                (
                    GroupMember::Individual(AuthId::Key(owner_author)),
                    p2panda_auth::Access::manage(),
                ),
                (
                    GroupMember::Individual(AuthId::Key(member_author)),
                    p2panda_auth::Access::read(),
                ),
            ],
        };
        let group = ingest_group(&mut store, &owner, 0, None, Vec::new(), None, &create);
        let set = WriterSet {
            set_id: WriterSet::derive_set_id(&owner_author, "grouped"),
            version: 1,
            owner: owner_author,
            scope: Some("grouped".to_owned()),
            entries: vec![Entry::Group {
                id: group,
                role_min: crate::groups::Role::Read,
                include_history: false,
            }],
            excludes: Excludes::default(),
        };
        let set_body = encode_writer_body(&set).unwrap();
        let set_event = ingest(
            &mut store,
            &owner,
            1,
            Some(group),
            vec![group],
            crate::idset::WRITER_KIND,
            Some(&set_body),
        );
        let remove = GroupAction::Remove {
            member: GroupMember::Individual(AuthId::Key(member_author)),
        };
        let removed = ingest_group(
            &mut store,
            &owner,
            2,
            Some(set_event),
            vec![set_event],
            Some(group),
            &remove,
        );

        let resolution = Hash::digest(b"membership-resolution");
        let expanded = store
            .expand_stored_writer_set(&set_event, &resolution, false)
            .unwrap();
        assert!(expanded.contains(&member_author));
        let current = store
            .group_members_snapshot(&group, vec![removed], &resolution)
            .unwrap();
        assert!(!current.members.contains_key(&member_author));
    }

    #[test]
    fn bounded_discovery_resumes_after_an_empty_filtered_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let mut ordered = Vec::new();
        for (seed, scope) in [(42_u8, "alpha"), (43_u8, "beta")] {
            let owner = SigningKey::from_bytes(&[seed; 32]);
            let owner_key = *owner.verifying_key().as_bytes();
            let body = encode_writer_body(&WriterSet {
                set_id: WriterSet::derive_set_id(&owner_key, scope),
                version: 0,
                owner: owner_key,
                scope: Some(scope.to_owned()),
                entries: Vec::new(),
                excludes: Excludes::default(),
            })
            .unwrap();
            let id = ingest(
                &mut store,
                &owner,
                0,
                None,
                vec![],
                crate::idset::WRITER_KIND,
                Some(&body),
            );
            ordered.push((id, scope));
        }
        ordered.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let resolution = Hash::digest(b"pager");
        let scope = Some(ordered[1].1);
        let one = NonZeroUsize::new(1).unwrap();
        let (first, next) = store
            .discover_writer_sets_page(scope, &resolution, None, one)
            .unwrap();
        assert!(first.is_empty());
        assert_eq!(next, Some(ordered[0].0));
        let (second, end) = store
            .discover_writer_sets_page(scope, &resolution, next.as_ref(), one)
            .unwrap();
        assert_eq!(
            second,
            store.discover_writer_sets(scope, &resolution).unwrap()
        );
        assert_eq!(
            second.iter().map(|row| row.event_id).collect::<Vec<_>>(),
            vec![ordered[1].0]
        );
        assert_eq!(end, None);
    }

    #[test]
    fn view_descriptor_is_read_back_after_reopening_without_counting_it_as_a_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let owner = SigningKey::from_bytes(&[1; 32]);
        let view = crate::idset::ViewDescriptor {
            view_id: Hash::digest(b"view"),
            owner: *owner.verifying_key().as_bytes(),
            set_ref: crate::idset::SetRef {
                set_id: Hash::digest(b"set"),
                seq: 3,
                head_hash: Hash::digest(b"set head"),
            },
            config_hash: Hash::digest(b"config"),
            frontier: vec![Hash::digest(b"frontier")],
        };
        let body = crate::idset::encode_view_body(&view).unwrap();
        let id = ingest(
            &mut store,
            &owner,
            0,
            None,
            vec![],
            crate::idset::VIEW_KIND,
            Some(&body),
        );
        let unrelated = ingest(
            &mut store,
            &owner,
            1,
            Some(id),
            vec![],
            "didit.record",
            None,
        );
        drop(store);

        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert_eq!(store.stored_view_descriptor(&id).unwrap(), Some(view));
        assert!(store.stored_writer_set(&id).unwrap().is_none());
        assert!(store.stored_view_descriptor(&unrelated).unwrap().is_none());
    }

    #[test]
    fn test_missing_and_unrelated_versions_are_absent() {
        // Oracle: no retained applied writer body means no projection input.
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let owner = SigningKey::from_bytes(&[1; 32]);
        let event = ingest(&mut store, &owner, 0, None, vec![], "didit.record", None);
        let resolution = Hash::digest(b"resolution");
        assert!(
            store
                .stored_owner_version(&event, &resolution)
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .stored_owner_version(&Hash::digest(b"missing"), &resolution)
                .unwrap()
                .is_none()
        );
    }
}

impl<B: super::EventStoreStorage> EventStore<B> {
    /// Repair one page of the derived writer-object discovery index.
    ///
    /// Older range receivers could retain a committed body without indexing
    /// it. Start with `after = None`, then pass the returned cursor until
    /// it is `None`. A page considers at most 256 stored event IDs and may
    /// repair none. This operation is idempotent, does not rewrite accepted
    /// events, and does not admit a writer or a projection. To audit an
    /// exact store snapshot, run while the caller controls its writers.
    ///
    /// # Errors
    /// Returns a storage or stored-event corruption error.
    pub fn reindex_writer_bodies_page(
        &self,
        after: Option<&Hash>,
        limit: NonZeroUsize,
    ) -> Result<(usize, Option<Hash>), StoreError> {
        self.db.with_write(|rows| {
            let limit = limit.get().min(256);
            let page = rows.scan_page("hashes", after.map(|id| id.as_bytes().as_slice()), limit)?;
            let mut repaired = 0;
            let mut last = None;
            for (key, position) in &page {
                let hash: [u8; 32] = key.as_slice().try_into().map_err(|_| {
                    StoreError::Corrupt("a stored event key is not a hash".to_owned())
                })?;
                last = Some(Hash::from(hash));
                if rows.get("writer_set_bodies", key)?.is_some() {
                    continue;
                }
                let Some(bytes) = rows.get("events", position)? else {
                    continue;
                };
                let event = super::decode_stored(&bytes)?;
                if event.id.as_bytes() != &hash
                    || !super::ingest::is_writer_object(&event.header.extensions.kind)
                {
                    continue;
                }
                let Some(body) = rows.get("bodies", key)? else {
                    continue;
                };
                if super::ingest::committed(&event, &body).is_ok()
                    && super::ingest::validate_view_body(&event, &body).is_ok()
                {
                    rows.put("writer_set_bodies", key, &body)?;
                    repaired += 1;
                }
            }
            let next = if page.len() == limit { last } else { None };
            Ok(((repaired, next), repaired > 0))
        })
    }
}
