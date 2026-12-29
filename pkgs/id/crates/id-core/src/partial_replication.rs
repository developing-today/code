//! Partial replication with existence privacy (#5800, IDEA-0206).
//!
//! A peer holds the slice of a graph that a grant covers, without
//! learning what it does not hold. This is the protocol core from
//! `doc/2026-11-16T10-39-25Z_design_id5800_partial_replication_protocol`,
//! pure and I/O-free:
//!
//! - **Subset snapshots** ([`cut_snapshot`]) hold exactly the objects the
//!   grant's scope covers at the cut, and nothing about the rest: no
//!   withheld ids, no totals, no "N of M".
//! - **Dangling references** to objects outside the slice become
//!   [`DeliveredRef::Placeholder`]s: a per-grant keyed hash of the target,
//!   so two references to one withheld object match inside a slice but
//!   cannot be correlated across grants. A reference the schema marks
//!   optional is omitted instead. Closure (pulling referenced objects in)
//!   happens only when the grant itself carries the closure flag.
//! - **Scoped updates** ([`IssuerStream::emit`]) re-evaluate scope at every
//!   emission. A held object that is deleted becomes a tombstone; a held
//!   object that leaves scope for any other reason becomes a reason-free
//!   [`UpdateKind::ScopeExit`]; anything the peer never held and may not
//!   hold produces nothing at all.
//! - **Resync** is always a fresh snapshot of the current scope, never a
//!   range request, so a peer cannot probe outside its slice.
//! - **Revoked or expired grants emit nothing further**, resync included.
//!   A `snapshot_once` grant gets exactly one cut.
//! - **The receiving side** ([`Replica`]) applies updates in epoch order,
//!   detects gaps, and enforces its own object cap by pausing at a kept
//!   position instead of asking the issuer for more.
//! - **Chunked transfer** ([`Snapshot::chunks`], [`ChunkReceiver`]) is
//!   keyed by (grant, epoch, chunk), so an interrupted snapshot resumes
//!   the same cut.
//!
//! Scope is the caller's resolver, passed as a closure: there is no second
//! authority path in here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::id_shape::ContentId;

/// An object's stable id.
pub type ObjectId = [u8; 32];
/// A grant's id.
pub type GrantId = [u8; 32];

/// Most objects one snapshot may hold.
pub const MAX_SLICE_OBJECTS: usize = 1 << 20;
/// Most references one object may carry.
pub const MAX_REFS_PER_OBJECT: usize = 1024;

const PLACEHOLDER_CONTEXT: &str = "id/partial-replication/placeholder/v1";

/// The operations a grant allows (#5799).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Operations {
    /// Read the granted objects.
    pub read: bool,
    /// Receive scoped updates; needs `read`.
    pub subscribe: bool,
    /// Write back to granted objects.
    pub write: bool,
    /// Append to granted collections.
    pub append: bool,
}

/// How long a grant lasts (#5799).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// Until revoked.
    Standing,
    /// Until this time, in milliseconds.
    ExpiresAt(u64),
    /// One snapshot cut, no subscription, no later re-fetch.
    SnapshotOnce,
}

/// One grant, as this protocol needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    id: GrantId,
    operations: Operations,
    lifetime: Lifetime,
    closure: bool,
    revoked: bool,
}

impl Grant {
    /// A grant. `closure` pulls referenced objects into the slice; it is
    /// set here, at grant creation, and off unless asked for.
    ///
    /// # Errors
    ///
    /// [`ReplicationError::InvalidGrant`] without `read`, with
    /// `subscribe` on a `snapshot_once` grant.
    pub fn new(
        id: GrantId,
        operations: Operations,
        lifetime: Lifetime,
        closure: bool,
    ) -> Result<Self, ReplicationError> {
        if !operations.read {
            return Err(ReplicationError::InvalidGrant(
                "a replication grant needs read",
            ));
        }
        if operations.subscribe && lifetime == Lifetime::SnapshotOnce {
            return Err(ReplicationError::InvalidGrant(
                "a snapshot-once grant cannot subscribe",
            ));
        }
        Ok(Self {
            id,
            operations,
            lifetime,
            closure,
            revoked: false,
        })
    }

    /// The grant's id.
    #[must_use]
    pub const fn id(&self) -> &GrantId {
        &self.id
    }

    /// The grant's operations.
    #[must_use]
    pub const fn operations(&self) -> Operations {
        self.operations
    }

    /// Whether the grant still authorizes anything at `now`.
    #[must_use]
    pub const fn is_live(&self, now: u64) -> bool {
        if self.revoked {
            return false;
        }
        match self.lifetime {
            Lifetime::Standing | Lifetime::SnapshotOnce => true,
            Lifetime::ExpiresAt(until) => now < until,
        }
    }

    /// Revokes the grant: nothing further is emitted.
    pub const fn revoke(&mut self) {
        self.revoked = true;
    }
}

/// The issuer's key for one grant's placeholder tokens.
#[derive(Clone, PartialEq, Eq)]
pub struct PlaceholderKey([u8; 32]);

impl fmt::Debug for PlaceholderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlaceholderKey(..)")
    }
}

impl PlaceholderKey {
    /// The key for `grant`, derived from the issuer's secret, so each
    /// grant salts its tokens differently.
    #[must_use]
    pub fn derive(issuer_secret: &[u8; 32], grant: &GrantId) -> Self {
        let mut material = [0u8; 64];
        material[..32].copy_from_slice(issuer_secret);
        material[32..].copy_from_slice(grant);
        Self(blake3::derive_key(PLACEHOLDER_CONTEXT, &material))
    }

    /// The opaque token standing for `target` in this grant's slice.
    #[must_use]
    pub fn token(&self, target: &ObjectId) -> [u8; 32] {
        *blake3::keyed_hash(&self.0, target).as_bytes()
    }
}

/// A reference held in an issuer-side object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// The referencing field.
    pub field: String,
    /// The referenced object.
    pub target: ObjectId,
    /// Whether the data type's schema marks this reference optional, so
    /// a withheld target drops the field instead of placeholdering it.
    pub optional: bool,
}

/// An object as the issuer holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceObject {
    /// The object's id.
    pub id: ObjectId,
    /// The object's content hash.
    pub content: ContentId,
    /// Its references.
    pub refs: Vec<Reference>,
}

/// A reference as the peer receives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveredRef {
    /// The target is in the slice.
    Direct {
        /// The referencing field.
        field: String,
        /// The target.
        target: ObjectId,
    },
    /// The target is outside the slice; the token names it only within
    /// this grant.
    Placeholder {
        /// The referencing field.
        field: String,
        /// The per-grant token.
        token: [u8; 32],
    },
}

/// An object as the peer receives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceObject {
    /// The object's id.
    pub id: ObjectId,
    /// The object's content hash.
    pub content: ContentId,
    /// Its references, rewritten for the slice.
    pub refs: Vec<DeliveredRef>,
}

/// One snapshot cut: the grant's slice at an epoch. It carries no count
/// or total of anything outside the slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The grant it answers.
    pub grant: GrantId,
    /// The issuer's epoch at the cut.
    pub epoch: u64,
    /// The included objects, by id.
    pub objects: Vec<SliceObject>,
}

impl Snapshot {
    /// The manifest: id and content hash of each included object.
    #[must_use]
    pub fn manifest(&self) -> Vec<(ObjectId, ContentId)> {
        self.objects
            .iter()
            .map(|object| (object.id, object.content))
            .collect()
    }

    /// The snapshot as chunks of at most `size` objects, keyed by
    /// (grant, epoch, index). A `size` of 0 is taken as 1.
    #[must_use]
    pub fn chunks(&self, size: usize) -> Vec<Chunk> {
        let size = size.max(1);
        let count = self.objects.len().div_ceil(size).max(1);
        (0..count)
            .map(|index| {
                let start = index * size;
                let end = (start + size).min(self.objects.len());
                Chunk {
                    grant: self.grant,
                    epoch: self.epoch,
                    index: index as u64,
                    last: index + 1 == count,
                    objects: self.objects[start..end].to_vec(),
                }
            })
            .collect()
    }
}

/// One chunk of a snapshot transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The grant.
    pub grant: GrantId,
    /// The snapshot's epoch.
    pub epoch: u64,
    /// The chunk's position.
    pub index: u64,
    /// Whether this is the last chunk.
    pub last: bool,
    /// The chunk's objects.
    pub objects: Vec<SliceObject>,
}

/// Why a step was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicationError {
    /// The grant is malformed.
    InvalidGrant(&'static str),
    /// The grant no longer authorizes anything.
    GrantEnded,
    /// A `snapshot_once` grant was already cut.
    AlreadyCut,
    /// The slice exceeds [`MAX_SLICE_OBJECTS`].
    SliceTooLarge,
    /// An object carries more than [`MAX_REFS_PER_OBJECT`] references.
    TooManyRefs,
    /// A chunk or update belongs to another grant or snapshot.
    Mismatch,
}

impl fmt::Display for ReplicationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGrant(why) => write!(f, "invalid grant: {why}"),
            Self::GrantEnded => f.write_str("grant revoked or expired"),
            Self::AlreadyCut => f.write_str("snapshot-once grant already cut"),
            Self::SliceTooLarge => f.write_str("slice too large"),
            Self::TooManyRefs => f.write_str("object has too many references"),
            Self::Mismatch => f.write_str("chunk or update from another transfer"),
        }
    }
}

impl std::error::Error for ReplicationError {}

fn rewrite(
    object: &SourceObject,
    in_slice: &dyn Fn(&ObjectId) -> bool,
    key: &PlaceholderKey,
) -> Result<SliceObject, ReplicationError> {
    if object.refs.len() > MAX_REFS_PER_OBJECT {
        return Err(ReplicationError::TooManyRefs);
    }
    let refs = object
        .refs
        .iter()
        .filter_map(|reference| {
            if in_slice(&reference.target) {
                Some(DeliveredRef::Direct {
                    field: reference.field.clone(),
                    target: reference.target,
                })
            } else if reference.optional {
                None
            } else {
                Some(DeliveredRef::Placeholder {
                    field: reference.field.clone(),
                    token: key.token(&reference.target),
                })
            }
        })
        .collect();
    Ok(SliceObject {
        id: object.id,
        content: object.content,
        refs,
    })
}

/// Cuts the grant's slice at `epoch`.
///
/// `objects` are candidate objects; `covers` is the resolver's answer to
/// whether the grant covers an id at the cut; `lookup` finds an object by
/// id, used only for closure. A target that `lookup` cannot find is
/// placeholdered exactly like an ungranted one.
///
/// # Errors
///
/// [`ReplicationError::GrantEnded`] for a revoked or expired grant, or
/// a size limit.
pub fn cut_snapshot<'a>(
    grant: &Grant,
    epoch: u64,
    now: u64,
    key: &PlaceholderKey,
    objects: impl IntoIterator<Item = &'a SourceObject>,
    covers: &dyn Fn(&ObjectId) -> bool,
    lookup: &dyn Fn(&ObjectId) -> Option<&'a SourceObject>,
) -> Result<Snapshot, ReplicationError> {
    if !grant.is_live(now) {
        return Err(ReplicationError::GrantEnded);
    }
    let mut slice: BTreeMap<ObjectId, &SourceObject> = BTreeMap::new();
    for object in objects {
        if covers(&object.id) {
            slice.insert(object.id, object);
            if slice.len() > MAX_SLICE_OBJECTS {
                return Err(ReplicationError::SliceTooLarge);
            }
        }
    }
    if grant.closure {
        let mut pending: Vec<ObjectId> = slice
            .values()
            .flat_map(|object| object.refs.iter().map(|reference| reference.target))
            .collect();
        while let Some(target) = pending.pop() {
            if slice.contains_key(&target) {
                continue;
            }
            if let Some(object) = lookup(&target) {
                slice.insert(target, object);
                if slice.len() > MAX_SLICE_OBJECTS {
                    return Err(ReplicationError::SliceTooLarge);
                }
                pending.extend(object.refs.iter().map(|reference| reference.target));
            }
        }
    }
    let in_slice = |id: &ObjectId| slice.contains_key(id);
    let objects = slice
        .values()
        .map(|object| rewrite(object, &in_slice, key))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Snapshot {
        grant: grant.id,
        epoch,
        objects,
    })
}

/// A change at the issuer, offered to a grant's stream.
#[derive(Debug, Clone, Copy)]
pub enum Change<'a> {
    /// The object was created or changed.
    Upsert(&'a SourceObject),
    /// The object was deleted.
    Delete(ObjectId),
}

/// What one update tells the peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateKind {
    /// Hold this object as given.
    Upsert(SliceObject),
    /// A held object was deleted.
    Tombstone(ObjectId),
    /// A held object is no longer in the slice. No reason is given.
    ScopeExit(ObjectId),
}

/// One scoped update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    /// The grant.
    pub grant: GrantId,
    /// The update's epoch; the peer applies updates in epoch order.
    pub epoch: u64,
    /// What changed.
    pub kind: UpdateKind,
}

/// The issuer's side of one grant: the epoch and which objects the peer
/// holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuerStream {
    grant: Grant,
    key: PlaceholderKey,
    epoch: u64,
    held: BTreeSet<ObjectId>,
    cut: bool,
}

impl IssuerStream {
    /// A stream for `grant`, before its first cut.
    #[must_use]
    pub const fn new(grant: Grant, key: PlaceholderKey) -> Self {
        Self {
            grant,
            key,
            epoch: 0,
            held: BTreeSet::new(),
            cut: false,
        }
    }

    /// The grant.
    #[must_use]
    pub const fn grant(&self) -> &Grant {
        &self.grant
    }

    /// The grant, to revoke it.
    pub const fn grant_mut(&mut self) -> &mut Grant {
        &mut self.grant
    }

    /// The current epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The objects the peer holds, as of the last cut and updates.
    pub fn held(&self) -> impl Iterator<Item = &ObjectId> {
        self.held.iter()
    }

    /// Cuts a snapshot at the current epoch: the first cut, or a resync.
    /// The peer then holds exactly the snapshot's objects.
    ///
    /// # Errors
    ///
    /// [`ReplicationError::GrantEnded`] once revoked or expired,
    /// [`ReplicationError::AlreadyCut`] for a second cut of a
    /// `snapshot_once` grant, or a size limit.
    pub fn snapshot<'a>(
        &mut self,
        now: u64,
        objects: impl IntoIterator<Item = &'a SourceObject>,
        covers: &dyn Fn(&ObjectId) -> bool,
        lookup: &dyn Fn(&ObjectId) -> Option<&'a SourceObject>,
    ) -> Result<Snapshot, ReplicationError> {
        if self.cut && self.grant.lifetime == Lifetime::SnapshotOnce {
            return Err(ReplicationError::AlreadyCut);
        }
        let snapshot = cut_snapshot(
            &self.grant,
            self.epoch,
            now,
            &self.key,
            objects,
            covers,
            lookup,
        )?;
        self.cut = true;
        self.held = snapshot.objects.iter().map(|object| object.id).collect();
        Ok(snapshot)
    }

    /// Offers one change. Scope is re-evaluated now through `covers`.
    /// Returns the update to send, or `None` when the peer must learn
    /// nothing: the grant ended or does not subscribe, there was no cut
    /// yet, or the change concerns an object the peer neither holds nor
    /// may hold.
    #[must_use]
    pub fn emit(
        &mut self,
        change: Change<'_>,
        now: u64,
        covers: &dyn Fn(&ObjectId) -> bool,
    ) -> Option<Update> {
        if !self.cut || !self.grant.is_live(now) || !self.grant.operations.subscribe {
            return None;
        }
        let kind = match change {
            Change::Upsert(object) if covers(&object.id) => {
                let slice = rewrite(object, covers, &self.key).ok()?;
                self.held.insert(object.id);
                UpdateKind::Upsert(slice)
            }
            Change::Upsert(object) => {
                if !self.held.remove(&object.id) {
                    return None;
                }
                UpdateKind::ScopeExit(object.id)
            }
            Change::Delete(id) => {
                if !self.held.remove(&id) {
                    return None;
                }
                UpdateKind::Tombstone(id)
            }
        };
        self.epoch += 1;
        Some(Update {
            grant: self.grant.id,
            epoch: self.epoch,
            kind,
        })
    }

    /// Re-checks one held object's scope without a content change (a
    /// grant narrowed, an object left a collection); a held object no
    /// longer covered gets a scope exit.
    #[must_use]
    pub fn recheck(
        &mut self,
        id: &ObjectId,
        now: u64,
        covers: &dyn Fn(&ObjectId) -> bool,
    ) -> Option<Update> {
        if !self.cut || !self.grant.is_live(now) || !self.grant.operations.subscribe {
            return None;
        }
        if covers(id) || !self.held.remove(id) {
            return None;
        }
        self.epoch += 1;
        Some(Update {
            grant: self.grant.id,
            epoch: self.epoch,
            kind: UpdateKind::ScopeExit(*id),
        })
    }
}

/// What applying one update did at the peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The update changed the replica.
    Applied,
    /// The update was at or before the replica's epoch; nothing changed.
    Duplicate,
    /// An epoch is missing; the replica waits for a fresh snapshot.
    NeedsResync,
    /// The replica's cap is reached; it paused at its epoch.
    Paused,
}

/// The peer's side: the held slice, its epoch and its own cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replica {
    grant: GrantId,
    epoch: u64,
    objects: BTreeMap<ObjectId, SliceObject>,
    cap: usize,
    needs_resync: bool,
    paused: bool,
}

impl Replica {
    /// A replica of `snapshot`, holding at most `cap` objects. A snapshot
    /// over the cap loads nothing and leaves the replica paused.
    #[must_use]
    pub fn load(snapshot: Snapshot, cap: usize) -> Self {
        let paused = snapshot.objects.len() > cap;
        let objects = if paused {
            BTreeMap::new()
        } else {
            snapshot
                .objects
                .into_iter()
                .map(|object| (object.id, object))
                .collect()
        };
        Self {
            grant: snapshot.grant,
            epoch: snapshot.epoch,
            objects,
            cap,
            needs_resync: false,
            paused,
        }
    }

    /// The replica's epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The held objects.
    #[must_use]
    pub const fn objects(&self) -> &BTreeMap<ObjectId, SliceObject> {
        &self.objects
    }

    /// Whether the replica waits for a fresh snapshot.
    #[must_use]
    pub const fn needs_resync(&self) -> bool {
        self.needs_resync
    }

    /// Whether the replica paused on its cap.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused
    }

    /// Raises the cap, unpausing when the held slice fits again.
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
        if self.objects.len() < cap {
            self.paused = false;
        }
    }

    /// Applies one update in epoch order.
    ///
    /// # Errors
    ///
    /// [`ReplicationError::Mismatch`] for another grant's update.
    pub fn apply(&mut self, update: Update) -> Result<Applied, ReplicationError> {
        if update.grant != self.grant {
            return Err(ReplicationError::Mismatch);
        }
        if update.epoch <= self.epoch {
            return Ok(Applied::Duplicate);
        }
        if self.needs_resync || update.epoch != self.epoch + 1 {
            self.needs_resync = true;
            return Ok(Applied::NeedsResync);
        }
        match update.kind {
            UpdateKind::Upsert(object) => {
                if !self.objects.contains_key(&object.id) && self.objects.len() >= self.cap {
                    self.paused = true;
                    return Ok(Applied::Paused);
                }
                self.objects.insert(object.id, object);
            }
            UpdateKind::Tombstone(id) | UpdateKind::ScopeExit(id) => {
                self.objects.remove(&id);
            }
        }
        self.epoch = update.epoch;
        Ok(Applied::Applied)
    }
}

/// Receives one snapshot's chunks in order and resumes after an
/// interruption without a new cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkReceiver {
    grant: GrantId,
    epoch: u64,
    next: u64,
    objects: Vec<SliceObject>,
    done: bool,
}

impl ChunkReceiver {
    /// A receiver for the snapshot of `grant` cut at `epoch`.
    #[must_use]
    pub const fn new(grant: GrantId, epoch: u64) -> Self {
        Self {
            grant,
            epoch,
            next: 0,
            objects: Vec::new(),
            done: false,
        }
    }

    /// The next chunk index to ask for: the resume position.
    #[must_use]
    pub const fn next(&self) -> u64 {
        self.next
    }

    /// Accepts one chunk; returns the acknowledgement key (grant, epoch,
    /// index). A chunk already received is acknowledged again and changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`ReplicationError::Mismatch`] for another transfer's chunk or one
    /// ahead of the resume position.
    pub fn accept(&mut self, chunk: Chunk) -> Result<(GrantId, u64, u64), ReplicationError> {
        let foreign = chunk.grant != self.grant || chunk.epoch != self.epoch;
        if foreign || chunk.index > self.next {
            return Err(ReplicationError::Mismatch);
        }
        let ack = (chunk.grant, chunk.epoch, chunk.index);
        if chunk.index < self.next || self.done {
            return Ok(ack);
        }
        self.objects.extend(chunk.objects);
        self.next += 1;
        self.done = chunk.last;
        Ok(ack)
    }

    /// The whole snapshot, once the last chunk arrived.
    #[must_use]
    pub fn finish(self) -> Option<Snapshot> {
        self.done.then_some(Snapshot {
            grant: self.grant,
            epoch: self.epoch,
            objects: self.objects,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::id_shape::HashProfile;

    fn oid(n: u8) -> ObjectId {
        [n; 32]
    }

    fn object(n: u8, refs: &[(u8, bool)]) -> SourceObject {
        SourceObject {
            id: oid(n),
            content: ContentId::of_bytes(HashProfile::RawBlake3_256, &[n]).unwrap(),
            refs: refs
                .iter()
                .map(|&(target, optional)| Reference {
                    field: format!("ref{target}"),
                    target: oid(target),
                    optional,
                })
                .collect(),
        }
    }

    const SUBSCRIBE: Operations = Operations {
        read: true,
        subscribe: true,
        write: false,
        append: false,
    };

    fn grant(id: u8, closure: bool) -> Grant {
        Grant::new([id; 32], SUBSCRIBE, Lifetime::Standing, closure).unwrap()
    }

    fn key(id: u8) -> PlaceholderKey {
        PlaceholderKey::derive(&[42; 32], &[id; 32])
    }

    /// Objects 1..=6; the grant covers 1, 2 and 3. 1 refers to 2 (in) and
    /// to 5 twice (out); 3 refers to 6 optionally (out).
    fn world() -> Vec<SourceObject> {
        vec![
            object(1, &[(2, false), (5, false), (5, false)]),
            object(2, &[]),
            object(3, &[(6, true)]),
            object(4, &[]),
            object(5, &[(4, false)]),
            object(6, &[]),
        ]
    }

    fn covers(id: &ObjectId) -> bool {
        id[0] <= 3
    }

    fn cut(grant: &Grant, key: &PlaceholderKey, objects: &[SourceObject]) -> Snapshot {
        cut_snapshot(grant, 0, 0, key, objects, &covers, &|id| {
            objects.iter().find(|object| object.id == *id)
        })
        .unwrap()
    }

    #[test]
    fn grant_needs_read_and_snapshot_once_cannot_subscribe() {
        assert!(Grant::new([0; 32], Operations::default(), Lifetime::Standing, false).is_err());
        assert!(Grant::new([0; 32], SUBSCRIBE, Lifetime::SnapshotOnce, false).is_err());
    }

    #[test]
    fn snapshot_holds_only_the_slice_with_placeholders() {
        let objects = world();
        let snapshot = cut(&grant(1, false), &key(1), &objects);
        let ids: Vec<u8> = snapshot.objects.iter().map(|object| object.id[0]).collect();
        assert_eq!(ids, [1, 2, 3]);
        let first = &snapshot.objects[0];
        assert!(matches!(&first.refs[0], DeliveredRef::Direct { target, .. } if *target == oid(2)));
        let tokens: Vec<[u8; 32]> = first
            .refs
            .iter()
            .filter_map(|reference| match reference {
                DeliveredRef::Placeholder { token, .. } => Some(*token),
                DeliveredRef::Direct { .. } => None,
            })
            .collect();
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0], tokens[1], "same withheld target, same token");
        assert_ne!(tokens[0], oid(5), "token never embeds the target id");
        assert!(snapshot.objects[2].refs.is_empty(), "optional ref omitted");
        // No withheld id appears anywhere in the snapshot.
        let debug = format!("{snapshot:?}");
        for withheld in [4u8, 5, 6] {
            assert!(!debug.contains(&format!("{:?}", oid(withheld))));
        }
    }

    #[test]
    fn placeholders_do_not_correlate_across_grants() {
        assert_ne!(key(1).token(&oid(5)), key(2).token(&oid(5)));
    }

    #[test]
    fn closure_pulls_references_only_when_the_grant_says() {
        let objects = world();
        let snapshot = cut(&grant(1, true), &key(1), &objects);
        let ids: Vec<u8> = snapshot.objects.iter().map(|object| object.id[0]).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn missing_and_ungranted_targets_look_the_same() {
        let objects = world();
        let k = key(1);
        let with_target = cut(&grant(1, false), &k, &objects);
        let without: Vec<SourceObject> = objects
            .iter()
            .filter(|object| object.id != oid(5))
            .cloned()
            .collect();
        let without_target = cut(&grant(1, false), &k, &without);
        assert_eq!(with_target, without_target);
    }

    #[test]
    fn stream_tombstones_exits_and_stays_silent_outside_scope() {
        let objects = world();
        let mut stream = IssuerStream::new(grant(1, false), key(1));
        let lookup = |id: &ObjectId| objects.iter().find(|object| object.id == *id);
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        // An ungranted object changing says nothing.
        assert_eq!(stream.emit(Change::Upsert(&objects[3]), 1, &covers), None);
        assert_eq!(stream.emit(Change::Delete(oid(4)), 1, &covers), None);
        // A held object deleted is a tombstone.
        let update = stream.emit(Change::Delete(oid(2)), 1, &covers).unwrap();
        assert_eq!(update.kind, UpdateKind::Tombstone(oid(2)));
        assert_eq!(update.epoch, 1);
        // A held object leaving scope is a reason-free exit.
        let narrowed = |id: &ObjectId| id[0] == 1;
        let update = stream.recheck(&oid(3), 2, &narrowed).unwrap();
        assert_eq!(update.kind, UpdateKind::ScopeExit(oid(3)));
        // An object entering scope arrives as an upsert.
        let widened = |id: &ObjectId| id[0] <= 4;
        let update = stream
            .emit(Change::Upsert(&objects[3]), 3, &widened)
            .unwrap();
        assert!(matches!(update.kind, UpdateKind::Upsert(ref slice) if slice.id == oid(4)));
        assert_eq!(stream.epoch(), 3);
    }

    #[test]
    fn revoked_and_expired_grants_emit_nothing() {
        let objects = world();
        let lookup = |id: &ObjectId| objects.iter().find(|object| object.id == *id);
        let mut stream = IssuerStream::new(grant(1, false), key(1));
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        stream.grant_mut().revoke();
        assert_eq!(stream.emit(Change::Delete(oid(1)), 1, &covers), None);
        assert_eq!(
            stream.snapshot(1, &objects, &covers, &lookup),
            Err(ReplicationError::GrantEnded)
        );
        let expiring = Grant::new([9; 32], SUBSCRIBE, Lifetime::ExpiresAt(10), false).unwrap();
        let mut stream = IssuerStream::new(expiring, key(9));
        stream.snapshot(5, &objects, &covers, &lookup).unwrap();
        assert_eq!(stream.emit(Change::Delete(oid(1)), 10, &covers), None);
    }

    #[test]
    fn snapshot_once_is_cut_exactly_once() {
        let objects = world();
        let lookup = |id: &ObjectId| objects.iter().find(|object| object.id == *id);
        let read = Operations {
            read: true,
            ..Operations::default()
        };
        let once = Grant::new([3; 32], read, Lifetime::SnapshotOnce, false).unwrap();
        let mut stream = IssuerStream::new(once, key(3));
        stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        assert_eq!(
            stream.snapshot(1, &objects, &covers, &lookup),
            Err(ReplicationError::AlreadyCut)
        );
        assert_eq!(stream.emit(Change::Delete(oid(1)), 1, &covers), None);
    }

    #[test]
    fn replica_applies_in_order_detects_gaps_and_pauses_on_cap() {
        let objects = world();
        let lookup = |id: &ObjectId| objects.iter().find(|object| object.id == *id);
        let mut stream = IssuerStream::new(grant(1, false), key(1));
        let snapshot = stream.snapshot(0, &objects, &covers, &lookup).unwrap();
        let mut replica = Replica::load(snapshot, 3);
        let widened = |id: &ObjectId| id[0] <= 4;
        let delete = stream.emit(Change::Delete(oid(2)), 1, &covers).unwrap();
        let add = stream
            .emit(Change::Upsert(&objects[3]), 1, &widened)
            .unwrap();
        let add_more = stream
            .emit(Change::Upsert(&objects[4]), 1, &|_| true)
            .unwrap();
        assert_eq!(replica.apply(delete.clone()).unwrap(), Applied::Applied);
        assert_eq!(replica.apply(delete).unwrap(), Applied::Duplicate);
        assert_eq!(replica.apply(add).unwrap(), Applied::Applied);
        assert_eq!(replica.objects().len(), 3);
        assert_eq!(replica.apply(add_more.clone()).unwrap(), Applied::Paused);
        assert!(replica.paused());
        assert_eq!(replica.epoch(), 2, "paused at its kept position");
        replica.set_cap(10);
        assert_eq!(replica.apply(add_more).unwrap(), Applied::Applied);
        // Skipping an epoch asks for a fresh snapshot, never a range.
        let skipped = stream.emit(Change::Delete(oid(1)), 1, &covers).unwrap();
        let after = stream.emit(Change::Delete(oid(3)), 1, &covers).unwrap();
        assert_eq!(skipped.epoch, 4);
        assert_eq!(replica.apply(after).unwrap(), Applied::NeedsResync);
        assert!(replica.needs_resync());
        let fresh = stream.snapshot(2, &objects, &|_| true, &lookup).unwrap();
        let replica = Replica::load(fresh, 10);
        assert_eq!(replica.epoch(), stream.epoch());
        assert!(!replica.needs_resync());
    }

    #[test]
    fn chunked_transfer_resumes_the_same_cut() {
        let objects = world();
        let snapshot = cut(&grant(1, true), &key(1), &objects);
        let chunks = snapshot.chunks(4);
        assert_eq!(chunks.len(), 2);
        let mut receiver = ChunkReceiver::new(snapshot.grant, snapshot.epoch);
        receiver.accept(chunks[0].clone()).unwrap();
        // A retry of the first chunk is acknowledged and ignored.
        assert_eq!(
            receiver.accept(chunks[0].clone()).unwrap(),
            (snapshot.grant, 0, 0)
        );
        assert_eq!(receiver.next(), 1);
        let mut other = chunks[1].clone();
        other.epoch = 7;
        assert_eq!(receiver.accept(other), Err(ReplicationError::Mismatch));
        receiver.accept(chunks[1].clone()).unwrap();
        assert_eq!(receiver.finish().unwrap(), snapshot);
    }
}
