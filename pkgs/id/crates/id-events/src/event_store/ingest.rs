//! Ingest: how an event received from a peer is verified, decided, and stored.
//!
//! [`EventStore::ingest`] runs one event through these steps:
//!
//! 1. **Verify.** [`chain::decode`] checks the canonical encoding and the signature
//!    (through `AnyHeader::decode`, which uses `verify_strict`), then the extension's
//!    rules. Anything that fails is refused as [`Refusal::Malformed`].
//! 2. **Duplicate.** An event whose ID is stored, or is one of its author's fork proof
//!    headers, changes nothing.
//! 3. **Fork point.** If the author has a fork proof at the event's own sequence number,
//!    the proof keeps the two lowest IDs there: an event that joins them replaces the
//!    proof (step 4), and one that displaces neither header is refused as
//!    [`Refusal::Frozen`]. An event above the fork point is not refused for sitting
//!    there: it goes on to the steps below, and is kept as voided evidence when it links.
//! 4. **Fork.** If the author has another event at the same sequence number, stored or
//!    held, the two are a fork, whatever their backlinks and dependencies. The proof for that
//!    sequence number holds the two lowest IDs there, and the proofs at higher points stay. The
//!    applied events from the lowest point on are voided, and no others. The proof headers
//!    become present, which releases the events that waited for them.
//! 5. **Accept.** The next sequence number, whose backlink is the applied head, is applied
//!    once every `after` hash is present.
//! 6. **Wait or park.** An event ahead of its chain, or with an `after` hash that is not
//!    applied yet, is held in the waiting pool and its row, under the caps, and decided again
//!    when its dependencies are present. An event whose backlink can never be the applied head
//!    is parked: held for good, so that a conflict with it is still seen.
//!
//! Each call runs in one redb write transaction. It holds every decision the call causes: the
//! event, each event it releases, the expiry of due events, and the waiting rows. The call
//! commits all of them or none. A refused event writes nothing. A duplicate writes nothing, except
//! that a stored event first received without its body takes the action of the body that arrives.
//!
//! # Applied state and forks
//!
//! The applied state depends on the set of events a store has received, not on their
//! arrival order. An event is applied when it sits below its author's fork point, its
//! backlink is the applied event before it, and every `after` hash is present. The fork
//! point is the lowest sequence number where the author has two distinct events, and the
//! proof holds the two lowest IDs there.
//!
//! An event that is stored but not applied is voided. A fork voids the author's events
//! from its fork point on, and nothing else. A voided event is kept, because it still counts
//! as the author's event at its sequence number, so a later conflict with it is still a fork.
//! The applied prefix of a chain is the events below its next sequence number, so the chain
//! row is what marks the voids.
//!
//! # Fork proofs are evidence
//!
//! A fork proof is kept. An author has one proof at each sequence number where it has forked,
//! and these rules hold for all of them:
//!
//! - A proof header is present and held for good. It is never applied, and an `after` hash that
//!   names it is satisfied, so an event that names a header is valid.
//! - A fork at a lower sequence number adds its own proof and does not remove the proofs above
//!   it. The lowest point is the fork point: it freezes the chain and voids the author's events
//!   from there on.
//! - A proof is replaced only by a conflict at its own sequence number. The replacement keeps
//!   the two lowest IDs there, and a header it drops stays present and held. It is still a node of
//!   the resolution, so an event that names it stays valid.
//!
//! An `after` hash is present when the store holds the event it names, applied or voided, or
//! when it is one of a fork's proof headers. A held event waits for each `after` hash that is
//! not present, so an event of another author that names a voided event still applies. This is
//! the Phase 1 rule. It has no membership or authority model to void by, so authority-based
//! voiding (decision 1) replaces it in Phase 2 (P2.3).

//! A session checkpoint's  is a dependency of the same kind (#3794): the
//! checkpoint waits while the predecessor is absent, and a stored predecessor is verified —
//! the same author's checkpoint, the same session header, the previous segment number —
//! before the checkpoint may apply. A predecessor that fails the verification refuses the
//! checkpoint as malformed.
//!
//! Held events count too. Two held events at one sequence number are a fork, though
//! neither is applied. Held events are rows on disk, so a restart keeps them, and a conflict
//! with an event held before the restart is still seen. An event the caps or the age limit
//! drops is forgotten, and sync sends it again. A held event that a fork makes a proof header
//! stays held for good: it never applies, and the proof keeps its conflicts seen.
//!
//! # Known limit: a rival refused by a cap
//!
//! A conflict is found only against an event the store holds. A rival refused by its author's
//! cap is not held, so when the other event arrives, no conflict is seen. The fork is seen when
//! the refused rival is sent again, while the other event is still held. The behaviour is
//! pinned by `test_a_rival_refused_by_the_cap_is_seen_only_when_sent_again`.
//!
//! # Events above a fork point are kept as evidence
//!
//! An event above its author's fork point is decided on its own conflicts, backlink, and
//! dependencies, like any other event. When it links, it is stored as voided evidence: the
//! resolution never applies it, but it is present, so an `after` hash that names it is
//! satisfied in every arrival order — the same state as when it arrived before the fork and
//! the fork voided it. One whose backlink can never link is parked, and one that waits is
//! held, as below the fork point. Only an event at a fork proof's own sequence number that
//! displaces neither of the proof's two headers is refused as frozen: the position holds
//! one event, and the headers are the events present there.
//!
//! The property tests in `tests/event_store_properties.rs` check the applied state against
//! this definition, for every arrival order.

use std::collections::{BTreeMap, HashMap, VecDeque};

use id_core::id_shape::ContentId;
use p2panda_auth::group::GroupAction;
use p2panda_core::{Hash, SeqNum};
use redb::{ReadableTable, ReadableTableMetadata, WriteTransaction};

use super::resolve::{self, decode_action, encode_action, encode_device_op};
use super::waiting_rows::{Hold, Mirror};
use super::{
    ACTIONS, APPLIED, CHAINS, COMPACTED, Chain, DEVICE_OPS, EVENTS, EventStore, FORKS, ForkProof,
    HASHES, PROOF_HEADERS, PROOF_IDS, StoreError, corrupt, decode_stored, lowest_proof,
    position_key, proof_at, store_body, store_chain, store_event, store_fork,
};
use super::{Ingest, Refusal};
use id_core::membership::AuthId;
use id_core::membership::body::decode_body;
use id_core::rejection::Reason;
use id_core::waiting::{AuthorKey, WaitingPool};
use id_store::chain::{self, Event};
use id_store::documents::{is_document_kind, is_removal_kind};
use id_store::event_rows::{RowRead, RowWrite};
use id_store::tag_claims::is_tag_kind;

/// What the store decides for one event, before the waiting pool sees it.
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// Stored and applied.
    Accept,
    /// Already stored, or a proof header. Nothing written.
    Duplicate,
    /// A conflict. The proof is written, and the fork point is `seq`. Its two headers are
    /// present now, so the events that waited for them are released.
    Fork { seq: SeqNum, proof: [Hash; 2] },
    /// Waits for these dependencies, none of which is applied. The caller holds the event.
    Wait(Vec<Hash>),
    /// Can never apply, but is held so that a conflict with it is seen. The caller holds it.
    Park,
    /// Refused. Nothing written.
    Refuse(Refusal),
}

impl<B: super::EventStoreStorage> EventStore<B> {
    /// Rebuilds device-operation rows from retained bodies when opening an older store.
    /// Bodies that were never retained cannot be recovered; the caller reports that limit.
    ///
    /// Memory stays bounded however long the stored history is (#11299): `EVENTS` is
    /// scanned one page at a time and each recovered row is written as it is found, inside
    /// the same startup transaction, so nothing proportional to the history is held. Only
    /// the waiting rows are collected first, and the waiting pool is capped by
    /// [`WaitingLimits`](id_core::waiting::WaitingLimits).
    pub(super) fn recover_device_ops(txn: &WriteTransaction) -> Result<(usize, bool), StoreError> {
        recover_device_ops_rows(&mut &*txn)
    }

    /// Verifies one received event and applies what it allows.
    ///
    /// `now_ms` is the clock. The events due at it expire first, so the caps and the rivals
    /// see only the events still held. It is a parameter so tests can run on a fake clock.
    ///
    /// # Errors
    ///
    /// Returns a redb or corruption error. A refusal is not an error: it comes back as
    /// [`Ingest::Refused`]. After an error the waiting events are rebuilt from disk. If that
    /// fails too, the store refuses further calls until it is reopened.
    pub fn ingest(&mut self, bytes: &[u8], now_ms: u64) -> Result<Ingest, StoreError> {
        self.ingest_with_action(bytes, None, now_ms)
    }

    /// Verifies one received event with its body, and applies what it allows. This is the
    /// production path. The membership action comes from the body, by the body codec in
    /// [`id_core::membership::body`]:
    ///
    /// - A body that is not a group operation, or no body at all, makes the event content.
    /// - A body that claims to be a group operation decodes to its action, or it is refused.
    /// - A body that is not the one the header commits to, by BLAKE3 hash and size, is refused.
    /// - A writer-set, rescind, or view descriptor event's verified body is retained with the store
    ///   (`writer_set_bodies`), so the stored object can be read back and projected
    ///   (issue #6690; see the `writer_set` submodule).
    /// - A device operation carried by a `group.event` body is recorded with the store
    ///   (`device_ops`), so the resolution can fold it as a group device event (issue
    ///   #5656). The membership body codec does not carry device operations, so without
    ///   this channel a device grant could never reach the event-store fold. A body that
    ///   claims to be a `group.event` device operation but does not decode, or names an
    ///   author other than the event's signer, is refused.
    /// - A tag event (kind `tag.set` or `tag.clear`) takes no body. Its operation is in its
    ///   header (#182), so a payload on a tag event is refused. Its tag takes no membership
    ///   action, and the fold reads it from the stored header (see `claims`).
    /// - A document event (kind `document.put`) takes no body either. Its content is a blob that
    ///   the header names by hash, so a payload beside it is refused (P5.4).
    /// - A removal event (kind `document.remove`) takes no body. It names its document in its
    ///   header, so a payload beside it is refused (P5.6).
    ///
    /// # Errors
    ///
    /// Returns a redb or corruption error, as [`EventStore::ingest`] does.
    pub fn ingest_with_body(
        &mut self,
        bytes: &[u8],
        body: Option<&[u8]>,
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        self.ingest_with_body_material(bytes, body, None, now_ms)
    }

    /// Ingest a commitment-only talk-post record and its opaque body material
    /// in the same backend transaction. Material is inserted only when the
    /// event-store decision accepts the event, so a refusal cannot leave an
    /// orphan sidecar.
    pub fn ingest_with_talk_body_material(
        &mut self,
        bytes: &[u8],
        body: &[u8],
        commitment: &ContentId,
        material: &[u8],
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        self.ingest_with_body_material(bytes, Some(body), Some((commitment, material)), now_ms)
    }

    fn ingest_with_body_material(
        &mut self,
        bytes: &[u8],
        body: Option<&[u8]>,
        material: Option<(&ContentId, &[u8])>,
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        let event = match chain::decode(bytes) {
            Ok(event) => event,
            Err(err) => return Ok(Ingest::Refused(Refusal::Malformed(err.to_string()))),
        };
        if material.is_some() && event.header.extensions.kind != id_store::talk_page::TALK_POST_KIND
        {
            return Ok(Ingest::Refused(Refusal::Malformed(
                "talk body material requires a talk-post event".to_owned(),
            )));
        }
        let kind = &event.header.extensions.kind;
        let action = if is_tag_kind(kind) || is_document_kind(kind) || is_removal_kind(kind) {
            if body.is_some() {
                return Ok(Ingest::Refused(Refusal::Malformed(
                    "a tag, document or removal event carries its content in its header, not in a body"
                        .to_owned(),
                )));
            }
            None
        } else {
            match body_action(&event, body) {
                Ok(action) => action,
                Err(refusal) => return Ok(Ingest::Refused(refusal)),
            }
        };
        self.ingest_event(event, action.as_ref(), body, material, now_ms)
    }

    /// Verifies one received event, which may be a group operation, and applies what it allows.
    /// `action` is the membership change of a group operation, handed in by the caller. The store
    /// does not read bodies here. Other events take no action. The production path is
    /// [`EventStore::ingest_with_body`], and the scenario tests use this one.
    ///
    /// # Errors
    ///
    /// Returns a redb or corruption error, as [`EventStore::ingest`] does.
    pub fn ingest_with_action(
        &mut self,
        bytes: &[u8],
        action: Option<&GroupAction<AuthId, ()>>,
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        let event = match chain::decode(bytes) {
            Ok(event) => event,
            Err(err) => return Ok(Ingest::Refused(Refusal::Malformed(err.to_string()))),
        };
        self.ingest_event(event, action, None, None, now_ms)
    }

    /// Runs a decoded event through the store's transaction, with its action.
    fn ingest_event(
        &mut self,
        event: Event,
        action: Option<&GroupAction<AuthId, ()>>,
        body: Option<&[u8]>,
        talk_material: Option<(&ContentId, &[u8])>,
        now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        self.transact_shared(now_ms, |mirror| {
            let (staged, changed) =
                ingest_in(mirror, event, action, body, now_ms, Labels::AsStored)?;
            let outcome = staged.finish(mirror.txn)?;
            let material_changed = if let Some((commitment, material)) = talk_material
                && matches!(&outcome, Ingest::Accepted { .. })
            {
                super::body_material::put_rows(mirror.txn, commitment, material)?
            } else {
                false
            };
            Ok((outcome, changed || material_changed))
        })
    }

    /// Decides already verified events, in order, in one write transaction. The outcomes are those
    /// that [`EventStore::ingest`] gives for each event in turn, and the stored state is the same.
    ///
    /// The batch resolves once, after its last event, unless a conflict is possible in it (see
    /// [`batch_may_fork`]). A fork is the one case where an event's label depends on the state
    /// after the events before it, so a batch that may fork resolves after each store.
    ///
    /// # Errors
    ///
    /// Returns a redb or corruption error. Then nothing in the batch is committed.
    pub(crate) fn ingest_events(
        &mut self,
        events: Vec<Event>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let events = events.into_iter().map(|event| (event, None)).collect();
        self.ingest_events_inner(events, now_ms)
    }

    /// Decides already verified events with their bodies, in order, in one write transaction,
    /// as [`EventStore::ingest_events`]. Each body is checked against its event's signed
    /// header (BLAKE3 hash and size) before anything is stored: a body that is not the
    /// committed one refuses its event in place and stores nothing. This is the range-sync
    /// receiver's entry point — sync carries the body of an event whose header commits
    /// to one.
    pub(crate) fn ingest_events_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let mut refusals: Vec<Option<Ingest>> = Vec::with_capacity(events.len());
        let mut accepted: Vec<(Event, Option<Vec<u8>>)> = Vec::with_capacity(events.len());
        for (event, body) in events {
            match body {
                Some(body) if committed(&event, &body).is_err() => {
                    refusals.push(Some(Ingest::Refused(Refusal::Malformed(
                        "the body is not the one the header commits to, by hash and size"
                            .to_owned(),
                    ))));
                }
                body => {
                    refusals.push(None);
                    accepted.push((event, body));
                }
            }
        }
        let mut stored = self.ingest_events_inner(accepted, now_ms)?.into_iter();
        let mut outcomes = Vec::with_capacity(refusals.len());
        for refusal in refusals {
            outcomes.push(match refusal {
                None => stored
                    .next()
                    .ok_or_else(|| corrupt("a batch lost an outcome"))?,
                Some(refused) => refused,
            });
        }
        Ok(outcomes)
    }

    /// The shared batch path of [`EventStore::ingest_events`] and
    /// [`EventStore::ingest_events_with_bodies`]: decides the events in one transaction,
    /// storing each event's verified body with it.
    fn ingest_events_inner(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let fork_check: Vec<Event> = events.iter().map(|(event, _body)| event.clone()).collect();
        self.transact_shared(now_ms, |mirror| {
            let labels = if batch_may_fork(mirror, &fork_check)? {
                Labels::AsStored
            } else {
                Labels::AtEnd
            };
            // Bodies are stored with their events, but a group operation's action is not
            // derived from a batch body: it is attached later, when the body arrives through
            // the production path (`attach_action`).
            let mut staged = Vec::with_capacity(events.len());
            let mut changed = false;
            for (event, body) in events {
                let (outcome, did_change) =
                    ingest_in(mirror, event, None, body.as_deref(), now_ms, labels)?;
                changed |= did_change;
                staged.push(outcome);
            }
            if staged
                .iter()
                .any(|item| matches!(item, Staged::Stored { .. }))
            {
                refresh_rows(mirror.txn)?;
            }
            let outcomes = staged
                .into_iter()
                .map(|item| item.finish(mirror.txn))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((outcomes, changed))
        })
    }

    /// Decides a batch of received bytes, in order, in one write transaction. Bytes that do not
    /// verify are refused in their place and change nothing, as [`EventStore::ingest`] refuses
    /// them. The outcomes are those of calling [`EventStore::ingest`] on each entry in turn.
    ///
    /// # Errors
    ///
    /// Returns a redb or corruption error. Then nothing in the batch is committed.
    pub fn ingest_batch(
        &mut self,
        batch: &[Vec<u8>],
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let mut decoded = Vec::with_capacity(batch.len());
        // `Some` is a refusal for an entry that does not decode. `None` takes the next outcome of
        // the decoded events.
        let mut refusals: Vec<Option<Ingest>> = Vec::with_capacity(batch.len());
        for bytes in batch {
            match chain::decode(bytes) {
                Ok(event) => {
                    refusals.push(None);
                    decoded.push(event);
                }
                Err(err) => {
                    let refused = Ingest::Refused(Refusal::Malformed(err.to_string()));
                    refusals.push(Some(refused));
                }
            }
        }
        let mut stored = self.ingest_events(decoded, now_ms)?.into_iter();
        let mut outcomes = Vec::with_capacity(batch.len());
        for refusal in refusals {
            outcomes.push(match refusal {
                None => stored
                    .next()
                    .ok_or_else(|| corrupt("a batch lost an outcome"))?,
                Some(refused) => refused,
            });
        }
        Ok(outcomes)
    }

    /// Drops the waiting events due at `now_ms`, with their rows. Returns how many were dropped.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the write fails. The waiting events are then rebuilt from disk.
    pub fn expire_waiting(&mut self, now_ms: u64) -> Result<usize, StoreError> {
        self.transact_shared(now_ms, |mirror| {
            let expired = mirror.expire(now_ms)?;
            Ok((expired, expired > 0))
        })
    }

    /// The number of events held, waiting or parked, across all authors.
    pub fn waiting_len(&self) -> usize {
        self.waiting.len()
    }

    /// The number of events `author` has held.
    pub fn waiting_count(&self, author: &AuthorKey) -> usize {
        self.waiting.waiting_count(*author)
    }

    /// Whether the event with this ID is held, waiting or parked.
    pub fn is_waiting(&self, id: &Hash) -> bool {
        self.waiting.contains(id)
    }
}

/// The first bytes of every `group.event` body: a CBOR array of seven (v1) or eight
/// (v2, with the `at` timestamp) items, then the family's tag as a text string. A body
/// that starts with these bytes claims to be a group-layer event in the wire family
/// of [`crate::groups::event`].
const GROUP_EVENT_CLAIM_V1: &[u8] = b"\x87\x6bgroup.event";
const GROUP_EVENT_CLAIM_V2: &[u8] = b"\x88\x6bgroup.event";

/// The device operation an event's body carries, with the group the body names (issue
/// #5656). `Ok(None)` when the body is absent, is not a `group.event` body, or is a
/// `group.event` body of any other kind: those stay content, exactly as before. The
/// caller has already verified the body is the one the header commits to (see
/// [`body_action`]). A body that claims to be a `group.event` device operation and
/// does not decode is refused, as is one whose named author is not the event's
/// signer: the grant a device operation records is the signer's, so a body naming
/// another author is not the operation it claims to be.
fn body_device_op(
    event: &Event,
    body: Option<&[u8]>,
) -> Result<Option<(crate::groups::DeviceOp, Option<Hash>)>, Refusal> {
    let kind = &event.header.extensions.kind;
    if is_tag_kind(kind) || is_document_kind(kind) || is_removal_kind(kind) {
        return Ok(None);
    }
    let Some(body) = body else {
        return Ok(None);
    };
    if !body.starts_with(GROUP_EVENT_CLAIM_V1) && !body.starts_with(GROUP_EVENT_CLAIM_V2) {
        return Ok(None);
    }
    let wire =
        crate::groups::event::decode(body).map_err(|err| Refusal::Malformed(err.to_string()))?;
    let crate::groups::event::EventBody::Group(crate::groups::Body::Device(op)) = wire.body else {
        return Ok(None);
    };
    if wire.author != author_of(event) {
        return Err(Refusal::Malformed(
            "a device operation body names an author other than the event's signer".to_owned(),
        ));
    }
    Ok(Some((op, wire.group)))
}

/// The membership action an event's body carries. `Ok(None)` makes the event content: it has no
/// body, or its body is not a group operation. A body that is not the one the header commits to is
/// refused, and so is a body that claims to be a group operation and does not decode.
fn body_action(
    event: &Event,
    body: Option<&[u8]>,
) -> Result<Option<GroupAction<AuthId, ()>>, Refusal> {
    let Some(body) = body else {
        return Ok(None);
    };
    committed(event, body)?;
    decode_body(body).map_err(|err| Refusal::Malformed(err.to_string()))
}

/// Refuses a body that is not the one the header commits to, by BLAKE3 hash and size.
pub(super) fn committed(event: &Event, body: &[u8]) -> Result<(), Refusal> {
    let committed = event.header.payload_hash == Some(Hash::digest(body))
        && u32::try_from(body.len()).is_ok_and(|len| len == event.header.payload_size);
    if committed {
        Ok(())
    } else {
        Err(Refusal::Malformed(
            "the body is not the one the header commits to, by hash and size".to_owned(),
        ))
    }
}

/// The payload must be safe to interpret as a view descriptor, not just
/// byte-matched to the signed commitment. A missing body can arrive later.
pub(super) fn validate_view_body(event: &Event, body: &[u8]) -> Result<(), Refusal> {
    if crate::idset::is_view_kind(&event.header.extensions.kind) {
        let descriptor = crate::idset::decode_view_body(body)
            .map_err(|error| Refusal::Malformed(error.to_string()))?;
        if descriptor.owner != author_of(event) {
            return Err(Refusal::Malformed(
                "view descriptor owner does not match the signer".to_owned(),
            ));
        }
    }
    Ok(())
}

/// The small discovery index covers only these three signed object kinds.
pub(super) fn is_writer_object(kind: &str) -> bool {
    crate::idset::is_writer_kind(kind)
        || crate::idset::is_rescind_kind(kind)
        || crate::idset::is_view_kind(kind)
}

fn retain_ingested_body(
    txn: &mut dyn RowWrite,
    id: &Hash,
    body: &[u8],
    writer_object: bool,
) -> Result<(), StoreError> {
    store_body(&mut *txn, id, body)?;
    if writer_object {
        txn.put("writer_set_bodies", id.as_bytes(), body)?;
    }
    Ok(())
}

/// How a call labels the events it stores: applied, or voided. The label is the resolution's answer
/// for the store at that point, so it can change as later events arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Labels {
    /// Resolve after each store, and read the label then. A single event is labelled this way.
    AsStored,
    /// Read the labels after the batch's one resolution. Only for a batch that cannot fork: a
    /// plain event stored later does not change the label of an event stored before it.
    AtEnd,
}

/// An event's outcome before its label is read. A call in [`Labels::AsStored`] has the label
/// already, so its outcome is ready. A stored event in [`Labels::AtEnd`] waits for the batch's
/// resolution. `released` are the events the store released with it, which are candidates for
/// `released` and are filtered by their labels at the end.
enum Staged {
    Ready(Ingest),
    Stored { id: Hash, released: Vec<Hash> },
}

impl Staged {
    /// Whether the event is kept: stored, or held. A refused event and a fork are not.
    #[allow(dead_code)]
    fn keeps(&self) -> bool {
        matches!(
            self,
            Self::Stored { .. }
                | Self::Ready(
                    Ingest::Accepted { .. }
                        | Ingest::Voided { .. }
                        | Ingest::Duplicate { .. }
                        | Ingest::Waiting { .. },
                )
        )
    }

    /// The outcome, with its labels read from the store as it is now.
    fn finish<T: RowRead + ?Sized>(self, txn: &mut T) -> Result<Ingest, StoreError> {
        match self {
            Self::Ready(outcome) => Ok(outcome),
            Self::Stored { id, released } => {
                let mut applied_released = Vec::with_capacity(released.len());
                for hash in released {
                    if is_applied_rows(txn, &hash)? {
                        applied_released.push(hash);
                    }
                }
                if is_applied_rows(txn, &id)? {
                    Ok(Ingest::Accepted {
                        id,
                        released: applied_released,
                    })
                } else {
                    Ok(Ingest::Voided {
                        id,
                        released: applied_released,
                    })
                }
            }
        }
    }
}

/// Whether a batch can fork, so that one of its events could change the label of an event stored
/// before it. A fork needs two events at one position: a stored or held event and an arrival, two
/// arrivals, or an author who already has a fork proof. The check is conservative. It can call a
/// batch that does not fork a forking one, and never the other way round.
fn batch_may_fork(m: &mut Mirror<'_>, events: &[Event]) -> Result<bool, StoreError> {
    let mut positions: HashMap<(AuthorKey, SeqNum), Hash> = HashMap::new();
    for event in events {
        let author = author_of(event);
        let seq = event.header.seq_num;
        if read_proof_rows(m.txn, &author)?.is_some() {
            return Ok(true);
        }
        if positions
            .insert((author, seq), event.id)
            .is_some_and(|prev| prev != event.id)
        {
            return Ok(true);
        }
        if stored_id_at_rows(m.txn, &author, seq)?.is_some_and(|stored_id| stored_id != event.id) {
            return Ok(true);
        }
        if m.pool
            .held_by(&author)
            .any(|held| held.header.seq_num == seq && held.id != event.id)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Decides a received event inside the call's transaction, and the events it releases. Returns
/// the outcome, and whether the call changed anything. A call that expired events has changed
/// something, even if its own event was refused.
fn ingest_in(
    m: &mut Mirror<'_>,
    event: Event,
    action: Option<&GroupAction<AuthId, ()>>,
    body: Option<&[u8]>,
    now: u64,
    labels: Labels,
) -> Result<(Staged, bool), StoreError> {
    if let Some(body) = body
        && let Err(refusal) = validate_view_body(&event, body)
    {
        return Ok((Staged::Ready(Ingest::Refused(refusal)), false));
    }
    let expired = m.expire(now)?;
    let id = event.id;
    let author = author_of(&event);
    let device = match body_device_op(&event, body) {
        Ok(device) => device,
        Err(refusal) => return Ok((Staged::Ready(Ingest::Refused(refusal)), expired > 0)),
    };
    let rivals = held_rivals(m.pool, &event);
    let settled = settle(
        m,
        event,
        action,
        body,
        device.as_ref(),
        &rivals,
        now,
        false,
        labels,
    )?;
    // First durable receipt (#7612 slice 2): every outcome except a
    // refusal means this call durably received the event, so its clock is
    // the event's receipt unless an earlier ingest already recorded one.
    // A refusal stores nothing and records nothing.
    if !matches!(settled, Settled::Refused(_)) {
        super::first_receipts::record_first_receipt(&mut *m.txn, &id, now)?;
    }
    let attached = matches!(settled, Settled::Duplicate { attached: true });
    let changed = expired > 0
        || attached
        || !matches!(settled, Settled::Duplicate { .. } | Settled::Refused(_));
    let staged = match settled {
        Settled::Stored { applied, released } => {
            let released = drain(m, released.into(), now, labels)?;
            match applied {
                Some(true) => Staged::Ready(Ingest::Accepted { id, released }),
                Some(false) => Staged::Ready(Ingest::Voided { id, released }),
                None => Staged::Stored { id, released },
            }
        }
        Settled::Duplicate { .. } => Staged::Ready(Ingest::Duplicate { id }),
        Settled::Fork { seq, released } => {
            drain(m, released.into(), now, labels)?;
            Staged::Ready(Ingest::Fork { author, seq })
        }
        Settled::Held | Settled::Skipped => {
            drain(m, VecDeque::new(), now, labels)?;
            Staged::Ready(Ingest::Waiting { id })
        }
        Settled::Refused(refusal) => Staged::Ready(Ingest::Refused(refusal)),
    };
    Ok((staged, changed))
}

/// What one decision did, once the pool and the rows agree with it.
enum Settled {
    /// Stored. `applied` is the label when the call reads it now, and `None` when the batch reads
    /// it at its end. `released` are the events that waited only for it, each due a decision.
    Stored {
        applied: Option<bool>,
        released: Vec<Event>,
    },
    /// Already stored, or a fork proof header. Nothing changed, unless `attached`: a stored event
    /// that was first stored without its body takes the action of the body that arrived now.
    Duplicate { attached: bool },
    /// A conflict at `seq`. The proof headers are present now, and `released` are the events
    /// that waited only for them, each due a decision.
    Fork { seq: SeqNum, released: Vec<Event> },
    /// Held, waiting or parked.
    Held,
    /// The pool did not keep the event. See [`Hold::Skipped`].
    Skipped,
    /// Refused. Nothing is held.
    Refused(Refusal),
}

/// Decides `event` inside the transaction, and brings the pool and the rows into line with the
/// decision. `from_pool` is true for an event the pool released: it is no longer held, so a final
/// decision removes its row. Otherwise the event is new, or it is held and still is, so a
/// decision that leaves it held keeps its row.
fn settle(
    m: &mut Mirror<'_>,
    event: Event,
    action: Option<&GroupAction<AuthId, ()>>,
    body: Option<&[u8]>,
    device: Option<&(crate::groups::DeviceOp, Option<Hash>)>,
    rivals: &[Event],
    now: u64,
    from_pool: bool,
    labels: Labels,
) -> Result<Settled, StoreError> {
    let id = event.id;
    let writer_object = is_writer_object(&event.header.extensions.kind);
    let settled = match decide_in(&mut *m.txn, &event, rivals)? {
        Decision::Accept => {
            if let Some(action) = action {
                store_action_rows(&mut *m.txn, &id, action)?;
            }
            if let Some(body) = body {
                retain_ingested_body(&mut *m.txn, &id, body, writer_object)?;
            }
            if let Some((op, group)) = device {
                store_device_op_rows(&mut *m.txn, &id, op, group.as_ref())?;
            }
            // In a store with no group state every stored event applies, so the label is known
            // now, whatever the batch does later. Otherwise the label waits for the resolution.
            let applied = match labels {
                Labels::AsStored => {
                    if plain_rows(&mut *m.txn)? {
                        apply_plain_rows(&mut *m.txn, &event)?;
                    } else {
                        refresh_rows(&mut *m.txn)?;
                    }
                    Some(is_applied_rows(&mut *m.txn, &id)?)
                }
                Labels::AtEnd if plain_rows(&mut *m.txn)? => {
                    apply_plain_rows(&mut *m.txn, &event)?;
                    Some(true)
                }
                Labels::AtEnd => None,
            };
            Settled::Stored {
                applied,
                released: m.release(&id, now)?,
            }
        }
        Decision::Duplicate => {
            drop_released(m, &event, from_pool)?;
            let device_attached = is_stored_rows(&mut *m.txn, &id)? && device.is_some();
            if device_attached && let Some((op, group)) = device {
                store_device_op_rows(&mut *m.txn, &id, op, group.as_ref())?;
                refresh_rows(&mut *m.txn)?;
            }
            // A body that arrives after its event was stored header-only is stored now:
            // the header commits to it by hash and size, so it is the author's body.
            // Storing it counts as attached, so the call commits: a duplicate that
            // changed nothing would have its transaction aborted.
            let mut stored_body = false;
            if let Some(body) = body {
                if is_stored_rows(&mut *m.txn, &id)? {
                    retain_ingested_body(&mut *m.txn, &id, body, writer_object)?;
                    stored_body = true;
                }
            }
            Settled::Duplicate {
                attached: attach_action_rows(&mut *m.txn, &id, action)?
                    || stored_body
                    || device_attached,
            }
        }
        Decision::Fork { seq, proof } => {
            if labels == Labels::AtEnd {
                // A batch that may not fork cannot reach a fork. Its labels were not read as they
                // stored, so the batch is refused rather than labelled wrongly.
                return Err(corrupt("a batch that cannot fork found a fork"));
            }
            drop_released(m, &event, from_pool)?;
            refresh_rows(&mut *m.txn)?;
            let mut released = Vec::new();
            for header in proof {
                released.extend(m.present_proof(&header, now)?);
            }
            Settled::Fork { seq, released }
        }
        Decision::Refuse(refusal) => {
            drop_released(m, &event, from_pool)?;
            Settled::Refused(refusal)
        }
        Decision::Wait(deps) => {
            let hold = m.hold(event, deps, false, now)?;
            if hold == Hold::Held {
                // #2916: the action is written only once the event is
                // actually held. Writing it before the hold persisted the
                // refused event's action whenever the same call committed
                // for an unrelated reason (e.g. an expiry).
                if let Some(action) = action {
                    store_action_rows(&mut *m.txn, &id, action)?;
                }
                if let Some(body) = body {
                    retain_ingested_body(&mut *m.txn, &id, body, writer_object)?;
                }
                if let Some((op, group)) = device {
                    store_device_op_rows(&mut *m.txn, &id, op, group.as_ref())?;
                }
            }
            held(hold)
        }
        Decision::Park => {
            let hold = m.hold(event, Vec::new(), true, now)?;
            if hold == Hold::Held {
                if let Some(action) = action {
                    store_action_rows(&mut *m.txn, &id, action)?;
                }
                if let Some(body) = body {
                    retain_ingested_body(&mut *m.txn, &id, body, writer_object)?;
                }
                if let Some((op, group)) = device {
                    store_device_op_rows(&mut *m.txn, &id, op, group.as_ref())?;
                }
            }
            held(hold)
        }
    };
    Ok(settled)
}

/// Shared startup recovery. The native adapter and tenant transactions run the
/// same policy, retaining only one page of stored events at a time.
pub(super) fn recover_device_ops_rows<T: RowWrite + ?Sized>(
    txn: &mut T,
) -> Result<(usize, bool), StoreError> {
    if txn.get("meta", super::DEVICE_OPS_RECOVERED_KEY)?.is_some() {
        return Ok((0, false));
    }
    let mut recovered = 0;
    let mut incomplete = false;
    let mut after_key = None;
    const PAGE_SIZE: usize = 256;
    loop {
        let page = txn.scan_page("events", after_key.as_deref(), PAGE_SIZE)?;
        let page_len = page.len();
        for (_, bytes) in &page {
            let event = decode_stored(bytes)?;
            recover_one(txn, &event, &mut recovered, &mut incomplete)?;
        }
        if page_len < PAGE_SIZE {
            break;
        }
        after_key = page.last().map(|(key, _)| key.clone());
    }
    for row in super::waiting_rows::all(txn)? {
        let event = chain::decode(&row.bytes).map_err(|err| corrupt(err.to_string()))?;
        recover_one(txn, &event, &mut recovered, &mut incomplete)?;
    }
    txn.put("meta", super::DEVICE_OPS_RECOVERED_KEY, b"1")?;
    Ok((recovered, incomplete))
}

/// Recovers one event's device-operation row from its retained, verified body, if it has
/// none yet. A group event whose body was never retained marks the recovery incomplete.
fn recover_one<T: RowWrite + ?Sized>(
    txn: &mut T,
    event: &Event,
    recovered: &mut usize,
    incomplete: &mut bool,
) -> Result<(), StoreError> {
    let has_device_op = txn.get("device_ops", event.id.as_bytes())?.is_some();
    if has_device_op {
        return Ok(());
    }
    let Some(body) = txn.get("bodies", event.id.as_bytes())? else {
        *incomplete |=
            event.header.payload_hash.is_some() && event.header.extensions.kind == "group.event";
        return Ok(());
    };
    if committed(event, &body).is_err() {
        return Ok(());
    }
    if let Some((op, group)) =
        body_device_op(event, Some(&body)).map_err(|refusal| corrupt(format!("{refusal:?}")))?
    {
        txn.put(
            "device_ops",
            event.id.as_bytes(),
            &encode_device_op(&op, group.as_ref())?,
        )?;
        *recovered += 1;
    }
    Ok(())
}

/// Writes a verified device operation in the same transaction as its ingest decision.
fn store_device_op(
    txn: &WriteTransaction,
    id: &Hash,
    op: &crate::groups::DeviceOp,
    group: Option<&Hash>,
) -> Result<(), StoreError> {
    let encoded = encode_device_op(op, group)?;
    txn.open_table(DEVICE_OPS)?
        .insert(id.as_bytes().as_slice(), encoded.as_slice())?;
    Ok(())
}

fn store_device_op_rows(
    txn: &mut dyn RowWrite,
    id: &Hash,
    op: &crate::groups::DeviceOp,
    group: Option<&Hash>,
) -> Result<(), StoreError> {
    txn.put("device_ops", id.as_bytes(), &encode_device_op(op, group)?)
}

/// The action of a held or stored group operation, from the actions table. A held event keeps
/// its action there from the moment it arrives, so a release does not need the caller again.
fn stored_action(
    txn: &WriteTransaction,
    id: &Hash,
) -> Result<Option<GroupAction<AuthId, ()>>, StoreError> {
    let actions = txn.open_table(ACTIONS)?;
    let row = actions.get(id.as_bytes().as_slice())?;
    row.map(|row| decode_action(row.value())).transpose()
}

fn stored_action_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    id: &Hash,
) -> Result<Option<GroupAction<AuthId, ()>>, StoreError> {
    txn.get("actions", id.as_bytes())?
        .map(|row| decode_action(&row))
        .transpose()
}

fn store_action_rows(
    txn: &mut dyn RowWrite,
    id: &Hash,
    action: &GroupAction<AuthId, ()>,
) -> Result<(), StoreError> {
    txn.put("actions", id.as_bytes(), &encode_action(action)?)
}

fn attach_action_rows(
    txn: &mut dyn RowWrite,
    id: &Hash,
    action: Option<&GroupAction<AuthId, ()>>,
) -> Result<bool, StoreError> {
    let Some(action) = action else {
        return Ok(false);
    };
    if !is_stored_rows(txn, id)? || stored_action_rows(txn, id)?.is_some() {
        return Ok(false);
    }
    store_action_rows(txn, id, action)?;
    refresh_rows(txn)?;
    Ok(true)
}

fn plain_rows<T: RowRead + ?Sized>(txn: &mut T) -> Result<bool, StoreError> {
    Ok(
        txn.scan_page("actions", None, 1)?.is_empty()
            && txn.scan_page("forks", None, 1)?.is_empty(),
    )
}

fn apply_plain_rows(txn: &mut dyn RowWrite, event: &Event) -> Result<(), StoreError> {
    let author = author_of(event);
    txn.put("applied", event.id.as_bytes(), &[])?;
    set_prefix_rows(txn, &author, event.header.seq_num + 1, false)
}

fn refresh_rows(txn: &mut dyn RowWrite) -> Result<(), StoreError> {
    let (stored, forks, headers) = resolve::load(txn)?;
    let residue = super::compaction::load_residue_rows(txn)?;
    let resolved = resolve::resolve(&stored, &forks, &headers, &residue)?;

    for (key, _) in txn.scan_all("applied")? {
        txn.remove("applied", &key)?;
    }
    for id in &resolved.applied {
        txn.put("applied", id.as_bytes(), &[])?;
    }

    let mut order: Vec<(AuthorKey, SeqNum, bool)> = stored
        .iter()
        .map(|item| {
            (
                author_of(&item.event),
                item.event.header.seq_num,
                resolved.applied.contains(&item.event.id),
            )
        })
        .collect();
    order.extend(
        residue
            .iter()
            .map(|item| (item.author, item.seq, resolved.applied.contains(&item.id))),
    );
    order.sort_unstable();
    let mut next: BTreeMap<AuthorKey, SeqNum> = forks.keys().map(|author| (*author, 0)).collect();
    for (author, seq, applied) in order {
        let run = next.entry(author).or_insert(0);
        if applied && seq == *run {
            *run += 1;
        }
    }
    for (author, prefix) in next {
        set_prefix_rows(txn, &author, prefix, forks.contains_key(&author))?;
    }
    Ok(())
}

fn set_prefix_rows(
    txn: &mut dyn RowWrite,
    author: &AuthorKey,
    next_seq: SeqNum,
    frozen: bool,
) -> Result<(), StoreError> {
    if next_seq == 0 && !frozen {
        txn.remove("chains", author.as_slice())?;
        return Ok(());
    }
    let head = next_seq
        .checked_sub(1)
        .map(|last| {
            if let Some(event) = stored_at_rows(txn, author, last)? {
                return Ok(event.id);
            }
            super::compaction::residue_at_rows(txn, author, last)?
                .map(|residue| residue.id)
                .ok_or_else(|| corrupt("an applied sequence number has no stored event"))
        })
        .transpose()?;
    super::store_chain(
        &mut *txn,
        author,
        super::Chain {
            next_seq,
            head,
            frozen,
        },
    )
}

/// Settles a released event that the decision does not apply. A fork proof header never applies,
/// so it is held for good again. Any other event is refused, and its row goes.
fn drop_released(m: &mut Mirror<'_>, event: &Event, from_pool: bool) -> Result<(), StoreError> {
    if !from_pool {
        return Ok(());
    }
    if is_proof_header_rows(m.txn, &author_of(event), &event.id)? {
        m.park_proof(&event.id)
    } else {
        m.drop_row(&event.id)
    }
}

const fn held(hold: Hold) -> Settled {
    match hold {
        Hold::Held => Settled::Held,
        Hold::Full => Settled::Refused(Refusal::WaitingFull),
        Hold::Skipped => Settled::Skipped,
    }
}

/// Decides the events in `queue`, and each event they release, until none is left. Returns the
/// IDs of the events applied, in order.
fn drain(
    m: &mut Mirror<'_>,
    mut queue: VecDeque<Event>,
    now: u64,
    labels: Labels,
) -> Result<Vec<Hash>, StoreError> {
    let mut stored = Vec::new();
    queue.extend(m.pool.take_ready());
    while let Some(event) = queue.pop_front() {
        let id = event.id;
        let rivals = held_rivals(m.pool, &event);
        let action = stored_action_rows(m.txn, &id)?;
        match settle(
            m,
            event,
            action.as_ref(),
            None,
            None,
            &rivals,
            now,
            true,
            labels,
        )? {
            Settled::Stored { applied, released } => {
                // A label that is not read yet keeps the event as a candidate. Its label decides
                // whether it stays in the list, once the batch has resolved.
                if applied != Some(false) {
                    stored.push(id);
                }
                queue.extend(released);
            }
            Settled::Fork { released, .. } => queue.extend(released),
            Settled::Duplicate { .. } | Settled::Held | Settled::Skipped | Settled::Refused(_) => {}
        }
        queue.extend(m.pool.take_ready());
    }
    Ok(stored)
}

/// The held events that conflict with `event`: the author's other events at its sequence number.
fn held_rivals(pool: &WaitingPool<Hash, Event>, event: &Event) -> Vec<Event> {
    let author = author_of(event);
    let seq = event.header.seq_num;
    pool.held_by(&author)
        .filter(|held| held.header.seq_num == seq && held.id != event.id)
        .cloned()
        .collect()
}

/// Decides `event` inside `txn`, and writes what the decision needs. `rivals` are the
/// held events of the same author at the same sequence number.
fn decide_in(
    txn: &mut dyn RowWrite,
    event: &Event,
    rivals: &[Event],
) -> Result<Decision, StoreError> {
    let author = author_of(event);
    let seq = event.header.seq_num;
    if is_stored_rows(txn, &event.id)? || is_proof_header_rows(txn, &author, &event.id)? {
        return Ok(Decision::Duplicate);
    }
    // Every other event the store knows of at this sequence number: stored, or held.
    let mut conflicts: Vec<Event> = rivals.to_vec();
    if let Some(stored) = stored_at_rows(txn, &author, seq)? {
        conflicts.push(stored);
    }
    // A proof at the event's own sequence number governs it, wherever that point sits:
    // the proof keeps the two lowest IDs there, and an arrival that displaces neither
    // header is refused as frozen. It cannot be kept as evidence instead: the position
    // holds one event, and the two headers are the events present there.
    if let Some(proof) = read_proof_at_rows(txn, &author, seq)? {
        conflicts.extend([proof.first.clone(), proof.second.clone(), event.clone()]);
        let (first, second) = two_lowest(conflicts)?;
        if first.id == proof.first.id && second.id == proof.second.id {
            return Ok(Decision::Refuse(Refusal::Frozen));
        }
        store_fork(&mut *txn, &author, seq, &first, &second)?;
        return Ok(Decision::Fork {
            seq,
            proof: [first.id, second.id],
        });
    }
    // A compacted position keeps its event as residue: present, applied, and
    // never overwritten. A rival there can never be proven a fork — a proof is
    // written from stored bytes, and the bytes are gone — so it is parked, the
    // answer a fork proof header's rival gets (#3797).
    if super::compaction::residue_at_rows(txn, &author, seq)?.is_some() {
        return Ok(Decision::Park);
    }
    // Above the author's fork point the event is not refused for sitting there. It is
    // decided on its own conflicts, backlink, and dependencies below, and kept as voided
    // evidence when it links, so an `after` hash that names it is present in every
    // arrival order — the state it would be in had it arrived before the fork. The
    // resolution never applies it: it sits at or above the fork point.
    if !conflicts.is_empty() {
        // The first conflict at this sequence number, at any point of the chain.
        conflicts.push(event.clone());
        let (first, second) = two_lowest(conflicts)?;
        store_fork(&mut *txn, &author, seq, &first, &second)?;
        return Ok(Decision::Fork {
            seq,
            proof: [first.id, second.id],
        });
    }

    // The backlink must be the stored event before this one. Voided events are stored, so a
    // backlink does not need to be applied. A backlink that is present at another position, or
    // that is missing where there is no backlink, can never link, so the event is parked. A fork
    // proof header is present but never stored, so it is parked too: waiting for it would wait on
    // a dependency that is already present.
    let mut waits = missing_deps_rows(txn, &event.header.extensions.after)?;
    // A session checkpoint names its predecessor checkpoint (#3794), and the predecessor is
    // a dependency like an `after` hash: absent, the checkpoint waits for it; present only
    // as a fork proof header, it can never link, so the checkpoint is parked. A stored
    // predecessor must be this author's checkpoint carrying the same session header (the
    // session's signed-once binding) at the previous segment number — anything else is a
    // broken segment chain, and the checkpoint is refused.
    if let Some(checkpoint) = &event.header.extensions.checkpoint {
        if let Some(prev_id) = checkpoint.segment.prev_checkpoint {
            match stored_by_id_rows(txn, &prev_id)? {
                Some(prev) => {
                    let predecessor = author_of(&prev) == author
                        && prev.header.extensions.checkpoint.as_ref().is_some_and(
                            |prev_checkpoint| {
                                prev_checkpoint.header == checkpoint.header
                                    && prev_checkpoint.segment.segment_seq + 1
                                        == checkpoint.segment.segment_seq
                            },
                        );
                    if !predecessor {
                        return Ok(Decision::Refuse(Refusal::Malformed(
                            "a session checkpoint's prev_checkpoint is not the previous                              segment's checkpoint of the same session"
                                .to_owned(),
                        )));
                    }
                }
                None if is_present_rows(txn, &prev_id)? => return Ok(Decision::Park),
                None => waits.push(prev_id),
            }
        }
    }
    if seq > 0 {
        let linked = match event.header.backlink {
            Some(backlink) => {
                stored_id_at_rows(txn, &author, seq - 1)?
                    .is_some_and(|before_id| before_id == backlink)
                    || super::compaction::residue_at_rows(txn, &author, seq - 1)?
                        .is_some_and(|residue| residue.id == backlink)
            }
            None => false,
        };
        if !linked {
            match event.header.backlink {
                Some(backlink) if !is_present_rows(txn, &backlink)? => waits.push(backlink),
                _ => return Ok(Decision::Park),
            }
        }
    }
    if waits.is_empty() {
        accept(txn, event)
    } else {
        Ok(Decision::Wait(waits))
    }
}

/// Stores `event`. Whether it applies is decided by [`refresh`], which the caller runs next.
fn accept(txn: &mut dyn RowWrite, event: &Event) -> Result<Decision, StoreError> {
    store_event(&mut *txn, event)?;
    Ok(Decision::Accept)
}

/// Writes the action of a group operation, so the resolution can read it again.
fn store_action(
    txn: &WriteTransaction,
    id: &Hash,
    action: &GroupAction<AuthId, ()>,
) -> Result<(), StoreError> {
    let encoded = encode_action(action)?;
    let mut actions = txn.open_table(ACTIONS)?;
    actions.insert(id.as_bytes().as_slice(), encoded.as_slice())?;
    Ok(())
}

/// Attaches the action of a group operation to a stored event that has none. Such an event was
/// first stored without its body, so it applied as content. The header commits to the body by hash
/// and size, so the body that arrives later is the one the author signed. A stored event that has
/// an action keeps it. Returns whether an action was attached, and then the resolution is run again.
fn attach_action(
    txn: &WriteTransaction,
    id: &Hash,
    action: Option<&GroupAction<AuthId, ()>>,
) -> Result<bool, StoreError> {
    let Some(action) = action else {
        return Ok(false);
    };
    if !is_stored(txn, id)? || stored_action(txn, id)?.is_some() {
        return Ok(false);
    }
    store_action(txn, id, action)?;
    refresh(txn)?;
    Ok(true)
}

/// Recomputes which stored events apply, and writes the result: the applied table, and each
/// chain row as the leading run of applied events from sequence zero. The result is a function of
/// the stored events and the fork proofs, so every arrival order writes the same rows.
/// Whether the store holds no group state: no membership action and no fork. Then every stored
/// event applies (`resolve` has no membership layer to void one), so an accepted event is the
/// only change, and [`refresh`] would only rewrite what is already true. Reloading and re-resolving
/// every stored event on each accept made a session quadratic in its length.
fn plain(txn: &WriteTransaction) -> Result<bool, StoreError> {
    let actions = txn.open_table(ACTIONS)?;
    let forks = txn.open_table(FORKS)?;
    Ok(actions.is_empty()? && forks.is_empty()?)
}

/// Applies an accepted event in a store with no group state. This is what [`refresh`] would
/// write: the event is applied, and its author's applied prefix now runs through it.
fn apply_plain(txn: &WriteTransaction, event: &Event) -> Result<(), StoreError> {
    let author = author_of(event);
    txn.open_table(APPLIED)?
        .insert(event.id.as_bytes().as_slice(), [].as_slice())?;
    set_prefix(txn, &author, event.header.seq_num + 1, false)
}

pub(super) fn refresh(txn: &WriteTransaction) -> Result<(), StoreError> {
    let mut rows = txn;
    let (stored, forks, headers) = resolve::load(&mut rows)?;
    let residue = {
        let compacted = txn.open_table(COMPACTED)?;
        super::compaction::load_residue(&compacted)?
    };
    let resolved = resolve::resolve(&stored, &forks, &headers, &residue)?;

    let mut applied_table = txn.open_table(APPLIED)?;
    let mut previous = Vec::new();
    for entry in applied_table.iter()? {
        let (key, _) = entry?;
        previous.push(key.value().to_vec());
    }
    for key in previous {
        applied_table.remove(key.as_slice())?;
    }
    for id in &resolved.applied {
        applied_table.insert(id.as_bytes().as_slice(), [].as_slice())?;
    }
    drop(applied_table);

    let mut order: Vec<(AuthorKey, SeqNum, bool)> = stored
        .iter()
        .map(|item| {
            let event = &item.event;
            (
                author_of(event),
                event.header.seq_num,
                resolved.applied.contains(&event.id),
            )
        })
        .collect();
    // A compacted position counts toward its author's prefix like the stored
    // event it was: the resolution still applies it (#3797).
    order.extend(
        residue
            .iter()
            .map(|item| (item.author, item.seq, resolved.applied.contains(&item.id))),
    );
    order.sort_unstable();
    let mut next: BTreeMap<AuthorKey, SeqNum> = forks.keys().map(|author| (*author, 0)).collect();
    for (author, seq, applied) in order {
        let run = next.entry(author).or_insert(0);
        if applied && seq == *run {
            *run += 1;
        }
    }
    for (author, prefix) in next {
        set_prefix(txn, &author, prefix, forks.contains_key(&author))?;
    }
    Ok(())
}

/// The ID of the event at `author`'s `seq`: the stored event's, or the
/// compaction residue's when the position's bytes were reclaimed (#3797).
///
/// # Errors
///
/// Returns [`StoreError::Corrupt`] when the position holds neither.
fn id_at(txn: &WriteTransaction, author: &AuthorKey, seq: SeqNum) -> Result<Hash, StoreError> {
    if let Some(id) = stored_id_at(txn, author, seq)? {
        return Ok(id);
    }
    match super::compaction::residue_at(&txn.open_table(COMPACTED)?, author, seq)? {
        Some(residue) => Ok(residue.id),
        None => Err(corrupt("an applied sequence number has no stored event")),
    }
}

/// Writes `author`'s chain row for an applied prefix of `next_seq` events. A chain with
/// no applied event and no fork has no row.
fn set_prefix(
    txn: &WriteTransaction,
    author: &AuthorKey,
    next_seq: SeqNum,
    frozen: bool,
) -> Result<(), StoreError> {
    if next_seq == 0 && !frozen {
        let mut chains = txn.open_table(CHAINS)?;
        chains.remove(author.as_slice())?;
        return Ok(());
    }
    let head = next_seq
        .checked_sub(1)
        .map(|last| id_at(txn, author, last))
        .transpose()?;
    store_chain(
        txn,
        author,
        Chain {
            next_seq,
            head,
            frozen,
        },
    )
}

/// The two events with the lowest IDs among `candidates`, in ID order. The candidates
/// may repeat an event.
fn two_lowest(mut candidates: Vec<Event>) -> Result<(Event, Event), StoreError> {
    candidates.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    candidates.dedup_by(|a, b| a.id == b.id);
    let mut lowest = candidates.into_iter();
    match (lowest.next(), lowest.next()) {
        (Some(first), Some(second)) => Ok((first, second)),
        _ => Err(corrupt("a fork needs two distinct events")),
    }
}

fn author_of(event: &Event) -> AuthorKey {
    *event.header.verifying_key.as_bytes()
}

fn is_stored(txn: &WriteTransaction, id: &Hash) -> Result<bool, StoreError> {
    let hashes = txn.open_table(HASHES)?;
    let found = hashes.get(id.as_bytes().as_slice())?.is_some();
    Ok(found)
}

fn is_stored_rows<T: RowRead + ?Sized>(txn: &mut T, id: &Hash) -> Result<bool, StoreError> {
    Ok(txn.get("hashes", id.as_bytes())?.is_some())
}

/// Whether `id` is a fork proof header of `author`. A header stays one after a later proof drops
/// it, so the check reads the presence index, not the current proof.
pub(super) fn is_proof_header(
    txn: &WriteTransaction,
    author: &AuthorKey,
    id: &Hash,
) -> Result<bool, StoreError> {
    let proof_ids = txn.open_table(PROOF_IDS)?;
    let indexed = proof_ids.get(id.as_bytes().as_slice())?;
    Ok(indexed.is_some_and(|row| row.value() == author.as_slice()))
}

/// Row-backend form of [`is_proof_header`], used by the shared transaction
/// driver during waiting-pool reconstruction.
pub(super) fn is_proof_header_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    author: &AuthorKey,
    id: &Hash,
) -> Result<bool, StoreError> {
    Ok(txn
        .get("proof_ids", id.as_bytes())?
        .is_some_and(|indexed| indexed.as_slice() == author.as_slice()))
}

/// The proof at `author`'s lowest fork point, which freezes the chain.
fn read_proof(txn: &WriteTransaction, author: &AuthorKey) -> Result<Option<ForkProof>, StoreError> {
    lowest_proof(&txn.open_table(FORKS)?, author)
}

/// The proof at `author`'s `seq`, if the author has forked there.
fn read_proof_at(
    txn: &WriteTransaction,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<ForkProof>, StoreError> {
    proof_at(&txn.open_table(FORKS)?, author, seq)
}

fn read_proof_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    author: &AuthorKey,
) -> Result<Option<ForkProof>, StoreError> {
    super::lowest_proof_rows(txn, author)
}

fn read_proof_at_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<ForkProof>, StoreError> {
    super::proof_at_rows(txn, author, seq)
}

/// The stored event at `author`'s `seq`, applied or voided, if there is one.
fn stored_at(
    txn: &WriteTransaction,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<Event>, StoreError> {
    let events = txn.open_table(EVENTS)?;
    let row = events.get(position_key(author, seq).as_slice())?;
    row.map(|row| decode_stored(row.value())).transpose()
}

/// The ID of the stored event at `author`'s `seq`, if there is one, without decoding it.
///
/// An event's ID is the BLAKE3 digest of its bytes — that is how [`chain::decode`]
/// and `sign` both derive it — so the ID of a stored row is the digest of the row's
/// bytes, and nothing in the header needs to be read to know it. Callers that only
/// compare IDs (the backlink check in [`decide_in`], the fork pre-check in
/// [`batch_may_fork`], [`id_at`]) use this instead of [`stored_at`]: the full
/// decode re-verifies the signature and re-checks the canonical form, which is
/// the ~7 ms per stored event measured on #15328, and it buys those callers
/// nothing.
///
/// Decision on #15328, recorded here because this is the first stored-read path
/// that skips re-verification:
///
/// - (1) Reads that use a header field keep the full verified decode. Only
///   ID-only comparisons move to this path.
/// - (2) `decide_in`'s neighbour reads are ID-only where this function is used;
///   the conflict read keeps the decode, because a fork proof is built from the
///   stored event itself.
/// - (3) No cheaper structural decode is adopted: p2panda's `AnyHeader::decode`
///   couples field parsing to signature verification, and duplicating its
///   parser here would be a second header grammar to keep in step.
///
/// Threat model (the file changing underneath the store, cited by
/// `decode_stored`): the digest is recomputed from the bytes actually read, so
/// a tampered row yields a *different* ID — comparisons against a backlink, a
/// rival, or the `hashes` index fail closed, exactly as a mismatched ID read
/// from a decoded header would. A tampered row is still caught by name when
/// any path that reads its header decodes it: `decode_stored` refuses it as
/// [`StoreError::Corrupt`]. What this path gives up is only the *timing* of
/// that named error for rows whose headers are never read again.
fn stored_id_at(
    txn: &WriteTransaction,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<Hash>, StoreError> {
    let events = txn.open_table(EVENTS)?;
    let row = events.get(position_key(author, seq).as_slice())?;
    Ok(row.map(|row| Hash::digest(row.value())))
}

fn stored_at_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<Event>, StoreError> {
    let key = position_key(author, seq);
    txn.get("events", &key)?
        .map(|bytes| decode_stored(&bytes))
        .transpose()
}

fn stored_by_id_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    id: &Hash,
) -> Result<Option<Event>, StoreError> {
    let Some(position) = txn.get("hashes", id.as_bytes())? else {
        return Ok(None);
    };
    txn.get("events", &position)?
        .map(|bytes| decode_stored(&bytes))
        .transpose()
}
/// The ID of the stored event at `author`'s `seq`, if there is one, without
/// decoding it. This is safe for ID-only comparisons: stored event IDs are the
/// digest of their bytes, and a tampered row therefore fails closed against a
/// backlink or rival ID. Any path that needs header fields still uses
/// `stored_at_rows`, which verifies and decodes the stored event.
fn stored_id_at_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    author: &AuthorKey,
    seq: SeqNum,
) -> Result<Option<Hash>, StoreError> {
    let key = position_key(author, seq);
    Ok(txn.get("events", &key)?.map(|bytes| Hash::digest(&bytes)))
}
/// The stored event with this ID, applied or voided, if there is one. Reads the `hashes`
/// index for the event's position, then the event at that position.
fn stored_by_id(txn: &WriteTransaction, id: &Hash) -> Result<Option<Event>, StoreError> {
    let hashes = txn.open_table(HASHES)?;
    let Some(position) = hashes.get(id.as_bytes().as_slice())? else {
        return Ok(None);
    };
    let events = txn.open_table(EVENTS)?;
    let row = events.get(position.value())?;
    row.map(|row| decode_stored(row.value())).transpose()
}

/// The `after` hashes that are not present yet.
fn missing_deps(txn: &WriteTransaction, after: &[Hash]) -> Result<Vec<Hash>, StoreError> {
    let mut missing = Vec::new();
    for hash in after {
        if !is_present(txn, hash)? {
            missing.push(*hash);
        }
    }
    Ok(missing)
}

fn missing_deps_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    after: &[Hash],
) -> Result<Vec<Hash>, StoreError> {
    let mut missing = Vec::new();
    for hash in after {
        if !is_present_rows(txn, hash)? {
            missing.push(*hash);
        }
    }
    Ok(missing)
}

/// Whether the event with this ID applies, in the resolved state.
pub(super) fn is_applied(txn: &WriteTransaction, hash: &Hash) -> Result<bool, StoreError> {
    let applied = txn.open_table(APPLIED)?;
    let found = applied.get(hash.as_bytes().as_slice())?.is_some();
    Ok(found)
}

/// Whether an `after` hash is present: the store holds the event it names, applied or voided, or
/// the event is one of a fork's proof headers. Presence never goes away, so an event that waited
/// for a present hash is never made to wait again.
pub(super) fn is_present(txn: &WriteTransaction, hash: &Hash) -> Result<bool, StoreError> {
    present_in(&txn.open_table(HASHES)?, &txn.open_table(PROOF_IDS)?, hash)
}

/// Row-backend form of [`is_present`].
pub(super) fn is_present_rows<T: RowRead + ?Sized>(
    txn: &mut T,
    hash: &Hash,
) -> Result<bool, StoreError> {
    if txn.get("hashes", hash.as_bytes())?.is_some() {
        return Ok(true);
    }
    Ok(txn.get("proof_ids", hash.as_bytes())?.is_some())
}

/// Row-backend form of [`is_applied`].
fn is_applied_rows<T: RowRead + ?Sized>(txn: &mut T, hash: &Hash) -> Result<bool, StoreError> {
    Ok(txn.get("applied", hash.as_bytes())?.is_some())
}

/// [`is_present`] over the `hashes` and `proof_ids` tables, whether they are read or written.
pub(super) fn present_in(
    hashes: &impl ReadableTable<&'static [u8], &'static [u8]>,
    proof_ids: &impl ReadableTable<&'static [u8], &'static [u8]>,
    hash: &Hash,
) -> Result<bool, StoreError> {
    if hashes.get(hash.as_bytes().as_slice())?.is_some() {
        return Ok(true);
    }
    Ok(proof_ids.get(hash.as_bytes().as_slice())?.is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(super) mod tests {
    use super::*;
    use crate::event_store::waiting_rows::{self, Row};
    use crate::groups::event::encode as encode_group_event;
    use crate::groups::{Body as GroupBody, DeviceOp, Event as GroupEvent, Role as GroupRole};
    use id_core::rejection::Reason;
    use id_core::waiting::WaitingLimits;
    use id_store::chain::{ChainExt, sign};
    use id_store::tag_claims::TagOp;
    use p2panda_core::SigningKey;
    use redb::ReadableDatabase;

    const WEEK_MS: u64 = 7 * 24 * 60 * 60 * 1_000;

    pub(in crate::event_store) fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    pub(in crate::event_store) fn author(key: &SigningKey) -> AuthorKey {
        *key.verifying_key().as_bytes()
    }

    /// A signed event: its sequence number, backlink, frontier, and kind.
    fn event(
        key: &SigningKey,
        seq: SeqNum,
        backlink: Option<Hash>,
        after: Vec<Hash>,
        kind: &str,
    ) -> Event {
        let ext = ChainExt {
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
        };
        sign(key, seq, backlink, None, ext).unwrap()
    }

    /// The first `count` events of `key`'s chain, each naming the one before.
    fn chain_of(key: &SigningKey, count: SeqNum) -> Vec<Event> {
        let mut events: Vec<Event> = Vec::new();
        for seq in 0..count {
            let backlink = events.last().map(|event| event.id);
            events.push(event(key, seq, backlink, Vec::new(), "message"));
        }
        events
    }

    pub(in crate::event_store) fn open() -> (tempfile::TempDir, EventStore) {
        open_with(WaitingLimits::default())
    }

    fn open_with(limits: WaitingLimits) -> (tempfile::TempDir, EventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), limits, 0).unwrap();
        (dir, store)
    }

    pub(in crate::event_store) fn ingest(store: &mut EventStore, event: &Event) -> Ingest {
        store.ingest(&event.bytes, 0).unwrap()
    }

    /// Ingests every event in order, and checks each one was accepted.
    /// A signed event whose header commits to `body`, with the production path's
    /// extension shape for a plain content event.
    fn event_with_body(
        key: &SigningKey,
        seq: SeqNum,
        backlink: Option<Hash>,
        body: &[u8],
    ) -> Event {
        let ext = ChainExt {
            kind: "message".to_owned(),
            group: None,
            after: Vec::new(),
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
        };
        sign(key, seq, backlink, Some(body), ext).unwrap()
    }

    #[test]
    fn test_a_body_is_stored_at_ingest_and_read_back_byte_identically() {
        let (_dir, mut store) = open();
        let signer = key(41);
        let body = b"generic event body bytes";
        let event = event_with_body(&signer, 0, None, body);
        let outcome = store.ingest_with_body(&event.bytes, Some(body), 0).unwrap();
        assert!(matches!(outcome, Ingest::Accepted { .. }), "{outcome:?}");
        assert_eq!(store.event_body(&event.id).unwrap(), body.as_slice());
    }

    #[test]
    fn test_refused_talk_body_does_not_store_event_or_sidecar() {
        let (_dir, mut store) = open();
        let signer = key(42);
        let record = b"commitment-only talk record";
        let event = sign(
            &signer,
            0,
            None,
            Some(record),
            ChainExt {
                kind: id_store::talk_page::TALK_POST_KIND.to_owned(),
                group: None,
                after: Vec::new(),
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
        let material = id_store::talk_page::BodyMaterial::new("private body").unwrap();
        let commitment = material.commitment().unwrap();
        let material_bytes = material.canonical_bytes().unwrap();

        let outcome = store
            .ingest_with_talk_body_material(
                &event.bytes,
                b"body does not match the event header",
                &commitment,
                &material_bytes,
                0,
            )
            .unwrap();

        assert!(matches!(outcome, Ingest::Refused(_)), "{outcome:?}");
        assert_eq!(store.talk_body_material(&commitment).unwrap(), None);
        assert!(matches!(
            store.event_body(&event.id),
            Err(StoreError::MissingBody { .. })
        ));
        assert!(!store.event_applied(&event.id).unwrap());
    }

    /// Oracle: an event's ID is the BLAKE3 digest of its bytes (the definition
    /// `chain::decode` and `sign` both use), so the ID read without decoding
    /// must equal the signed event's ID at every stored position, and no ID
    /// is read at a position that holds nothing (#15328).
    #[test]
    fn test_stored_id_at_matches_the_signed_events_ids_without_decoding() {
        let (_dir, mut store) = open();
        let signer = key(61);
        let events = chain_of(&signer, 3);
        for event in &events {
            ingest(&mut store, event);
        }
        let txn = store.db.begin_write().unwrap();
        for (seq, event) in events.iter().enumerate() {
            let seq = u32::try_from(seq).unwrap();
            assert_eq!(
                stored_id_at(&txn, &author(&signer), seq).unwrap(),
                Some(event.id),
                "seq {seq}"
            );
        }
        assert_eq!(stored_id_at(&txn, &author(&signer), 3).unwrap(), None);
        assert_eq!(stored_id_at(&txn, &author(&key(62)), 0).unwrap(), None);
    }

    /// The tamper property of the ID-only path (#15328): rewrite a stored row's
    /// bytes underneath the store, and the ID read from that position changes
    /// with the bytes — it is the digest of what is actually there, never a
    /// cached or indexed ID — while the full decode of the same row still
    /// refuses it as corrupt, which is where tampering is caught by name.
    #[test]
    fn test_stored_id_at_digests_the_rows_actual_bytes_and_decode_still_refuses_them() {
        let (_dir, mut store) = open();
        let signer = key(63);
        let events = chain_of(&signer, 1);
        ingest(&mut store, &events[0]);
        // Flip a byte inside the stored row's signature region: the row no
        // longer verifies, and its digest is no longer the event's ID.
        let mut tampered = events[0].bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        {
            let txn = store.db.begin_write().unwrap();
            {
                let mut table = txn.open_table(EVENTS).unwrap();
                table
                    .insert(
                        position_key(&author(&signer), 0).as_slice(),
                        tampered.as_slice(),
                    )
                    .unwrap();
            }
            txn.commit().unwrap();
        }
        let txn = store.db.begin_write().unwrap();
        assert_eq!(
            stored_id_at(&txn, &author(&signer), 0).unwrap(),
            Some(Hash::digest(&tampered))
        );
        assert_ne!(
            stored_id_at(&txn, &author(&signer), 0).unwrap(),
            Some(events[0].id)
        );
        assert!(matches!(
            stored_at(&txn, &author(&signer), 0),
            Err(StoreError::Corrupt(_))
        ));
    }

    #[test]
    fn test_a_missing_body_is_a_typed_not_found() {
        let (_dir, mut store) = open();
        let signer = key(42);
        // A header-only event is stored, but it has no body row.
        let plain = event(&signer, 0, None, Vec::new(), "message");
        ingest(&mut store, &plain);
        assert!(matches!(
            store.event_body(&plain.id),
            Err(StoreError::MissingBody { id }) if id == plain.id
        ));
        // An event the store has never seen is the same typed not-found.
        let unseen = event_with_body(&signer, 1, Some(plain.id), b"never arrived");
        assert!(matches!(
            store.event_body(&unseen.id),
            Err(StoreError::MissingBody { .. })
        ));
    }

    #[test]
    fn test_a_body_arriving_after_its_header_is_stored() {
        let (_dir, mut store) = open();
        let signer = key(43);
        let body = b"late body";
        let event = event_with_body(&signer, 0, None, body);
        // First stored without its body, then the body arrives with the same header.
        let outcome = store.ingest_with_body(&event.bytes, None, 0).unwrap();
        assert!(matches!(outcome, Ingest::Accepted { .. }), "{outcome:?}");
        assert!(matches!(
            store.event_body(&event.id),
            Err(StoreError::MissingBody { .. })
        ));
        let outcome = store.ingest_with_body(&event.bytes, Some(body), 0).unwrap();
        assert!(matches!(outcome, Ingest::Duplicate { .. }), "{outcome:?}");
        assert_eq!(store.event_body(&event.id).unwrap(), body.as_slice());
    }

    #[test]
    fn test_a_batch_body_that_is_not_the_committed_one_refuses_its_event() {
        let (_dir, mut store) = open();
        let signer = key(44);
        let body = b"committed body";
        let event = event_with_body(&signer, 0, None, body);
        let outcomes = store
            .ingest_events_with_bodies(vec![(event.clone(), Some(b"forged body".to_vec()))], 0)
            .unwrap();
        assert!(matches!(outcomes[0], Ingest::Refused(_)), "{outcomes:?}");
        assert!(matches!(
            store.event_body(&event.id),
            Err(StoreError::MissingBody { .. })
        ));
        // The committed body in a batch is stored.
        let outcomes = store
            .ingest_events_with_bodies(vec![(event.clone(), Some(body.to_vec()))], 0)
            .unwrap();
        assert!(
            matches!(outcomes[0], Ingest::Accepted { .. }),
            "{outcomes:?}"
        );
        assert_eq!(store.event_body(&event.id).unwrap(), body.as_slice());
    }

    fn device_grant(signer: &SigningKey) -> (Event, Vec<u8>) {
        let group = Hash::digest(b"device-op recovery group");
        let body = encode_group_event(&GroupEvent {
            id: Hash::digest(b"device grant body id"),
            author: *signer.verifying_key().as_bytes(),
            after: vec![],
            group: Some(group),
            at: None,
            body: GroupBody::Device(DeviceOp::Add {
                device: *key(91).verifying_key().as_bytes(),
                scope: GroupRole::Admin,
            }),
        })
        .unwrap();
        let ext = ChainExt {
            kind: "group.event".to_owned(),
            group: Some(group),
            after: vec![],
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
        };
        (sign(signer, 0, None, Some(&body), ext).unwrap(), body)
    }

    #[test]
    fn test_batch_ingest_persists_device_operation_and_body_for_range_sync() {
        let (_dir, mut store) = open();
        let signer = key(90);
        let (event, body) = device_grant(&signer);
        let outcomes = store
            .ingest_events_with_bodies(vec![(event.clone(), Some(body.clone()))], 0)
            .unwrap();
        assert!(
            matches!(outcomes[0], Ingest::Accepted { .. }),
            "{outcomes:?}"
        );
        assert!(store.stored_body(&event.id).unwrap().is_some());
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn test_batch_tag_event_body_does_not_become_a_device_operation() {
        let (_dir, mut store) = open();
        let signer = key(93);
        let (_grant, body) = device_grant(&signer);
        let event = sign(
            &signer,
            0,
            None,
            Some(&body),
            ChainExt {
                kind: "tag.set".to_owned(),
                group: None,
                after: vec![],
                tag: Some(TagOp::Set {
                    subject: Hash::digest(b"batch tag subject"),
                    name: "name".to_owned(),
                    value: Some("value".to_owned()),
                }),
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

        let outcomes = store
            .ingest_events_with_bodies(vec![(event.clone(), Some(body))], 0)
            .unwrap();
        assert!(
            matches!(outcomes[0], Ingest::Accepted { .. }),
            "{outcomes:?}"
        );
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_open_recovers_device_operation_from_a_retained_verified_body() {
        let (dir, mut store) = open();
        let signer = key(92);
        let (event, body) = device_grant(&signer);
        assert!(matches!(
            store
                .ingest_with_body(&event.bytes, Some(&body), 0)
                .unwrap(),
            Ingest::Accepted { .. }
        ));
        store
            .write(|txn| {
                txn.open_table(DEVICE_OPS)?
                    .remove(event.id.as_bytes().as_slice())?;
                txn.open_table(super::super::META)?
                    .remove(super::super::DEVICE_OPS_RECOVERED_KEY)?;
                Ok(())
            })
            .unwrap();
        drop(store);

        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn test_open_recovers_device_operation_for_a_held_event() {
        let (dir, mut store) = open();
        let signer = key(94);
        let group = Hash::digest(b"held recovery group");
        let body = encode_group_event(&GroupEvent {
            id: Hash::digest(b"held recovery body id"),
            author: *signer.verifying_key().as_bytes(),
            after: vec![],
            group: Some(group),
            at: None,
            body: GroupBody::Device(DeviceOp::Add {
                device: *key(95).verifying_key().as_bytes(),
                scope: GroupRole::Admin,
            }),
        })
        .unwrap();
        let missing = Hash::digest(b"held recovery missing dependency");
        let event = sign(
            &signer,
            0,
            None,
            Some(&body),
            ChainExt {
                kind: "group.event".to_owned(),
                group: Some(group),
                after: vec![missing],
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
            Ingest::Waiting { .. }
        ));
        store
            .write(|txn| {
                txn.open_table(DEVICE_OPS)?
                    .remove(event.id.as_bytes().as_slice())?;
                txn.open_table(super::super::META)?
                    .remove(super::super::DEVICE_OPS_RECOVERED_KEY)?;
                Ok(())
            })
            .unwrap();
        drop(store);

        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert!(store.is_waiting(&event.id));
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_some(),
            "held grant's retained body is recovered on upgrade"
        );
    }

    /// A device grant in its own group, so many signers can each hold one.
    fn device_grant_in_own_group(signer: &SigningKey) -> (Event, Vec<u8>) {
        let group = Hash::digest(signer.verifying_key().as_bytes());
        let body = encode_group_event(&GroupEvent {
            id: Hash::digest(group.as_bytes()),
            author: *signer.verifying_key().as_bytes(),
            after: vec![],
            group: Some(group),
            at: None,
            body: GroupBody::Device(DeviceOp::Add {
                device: *key(91).verifying_key().as_bytes(),
                scope: GroupRole::Admin,
            }),
        })
        .unwrap();
        let ext = ChainExt {
            kind: "group.event".to_owned(),
            group: Some(group),
            after: vec![],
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
        };
        (sign(signer, 0, None, Some(&body), ext).unwrap(), body)
    }

    fn device_op_count(store: &EventStore) -> u64 {
        store
            .db
            .begin_read()
            .unwrap()
            .open_table(DEVICE_OPS)
            .unwrap()
            .len()
            .unwrap()
    }

    /// #11299: recovery streams a long history instead of collecting it, recovers every
    /// eligible row, reports the missing bodies, and does not duplicate rows on a rerun.
    #[test]
    fn test_open_recovers_device_operations_across_a_long_history() {
        let (dir, mut store) = open();
        let mut grants = Vec::new();
        for n in 1..=200u8 {
            let (event, body) = device_grant_in_own_group(&key(n));
            assert!(
                matches!(
                    store
                        .ingest_with_body(&event.bytes, Some(&body), 0)
                        .unwrap(),
                    Ingest::Accepted { .. }
                ),
                "grant {n} is accepted"
            );
            grants.push(event);
        }
        assert_eq!(device_op_count(&store), 200);
        // Drop every device-op row, as an older store would lack them, and drop ten bodies
        // so those rows cannot be recovered.
        let missing: Vec<Hash> = grants.iter().take(10).map(|event| event.id).collect();
        store
            .write(|txn| {
                let mut ops = txn.open_table(DEVICE_OPS)?;
                for event in &grants {
                    ops.remove(event.id.as_bytes().as_slice())?;
                }
                let mut bodies = txn.open_table(super::super::BODIES)?;
                for id in &missing {
                    bodies.remove(id.as_bytes().as_slice())?;
                }
                txn.open_table(super::super::META)?
                    .remove(super::super::DEVICE_OPS_RECOVERED_KEY)?;
                Ok(())
            })
            .unwrap();
        drop(store);

        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert_eq!(
            device_op_count(&store),
            190,
            "every grant with a retained body is recovered"
        );
        let (recovered, incomplete) = store
            .write(|txn| {
                txn.open_table(super::super::META)?
                    .remove(super::super::DEVICE_OPS_RECOVERED_KEY)?;
                EventStore::<redb::Database>::recover_device_ops(txn)
            })
            .unwrap();
        assert_eq!(
            recovered, 0,
            "a rerun finds every recoverable row already present"
        );
        assert!(incomplete, "the ten missing bodies are still reported");
        assert_eq!(device_op_count(&store), 190);
    }

    fn ingest_all(store: &mut EventStore, events: &[Event]) {
        for event in events {
            assert_eq!(
                ingest(store, event),
                Ingest::Accepted {
                    id: event.id,
                    released: vec![],
                }
            );
        }
    }

    /// The applied rows and the chain rows, as bytes.
    fn rows(store: &EventStore) -> (Vec<Vec<u8>>, Vec<(Vec<u8>, Vec<u8>)>) {
        let txn = store.db.begin_read().unwrap();
        let applied = txn
            .open_table(APPLIED)
            .unwrap()
            .iter()
            .unwrap()
            .map(|row| row.unwrap().0.value().to_vec())
            .collect();
        let chains = txn
            .open_table(CHAINS)
            .unwrap()
            .iter()
            .unwrap()
            .map(|row| {
                let (key, value) = row.unwrap();
                (key.value().to_vec(), value.value().to_vec())
            })
            .collect();
        (applied, chains)
    }

    /// Re-resolves the whole store, as the store does on an accept that carries group state.
    fn refresh_all(store: &mut EventStore) {
        store
            .transact(0, |m| {
                refresh_rows(m.txn)?;
                Ok(((), true))
            })
            .unwrap();
    }

    /// The fast path for a plain accept writes exactly the rows a full refresh writes.
    #[test]
    fn test_a_plain_accept_writes_what_a_full_refresh_would() {
        let (alice, bob) = (key(1), key(2));
        let (_dir, mut store) = open();
        let mut events = chain_of(&alice, 5);
        events.extend(chain_of(&bob, 3));
        for event in &events {
            ingest_all(&mut store, std::slice::from_ref(event));
            let fast = rows(&store);
            refresh_all(&mut store);
            assert_eq!(
                rows(&store),
                fast,
                "after sequence {}",
                event.header.seq_num
            );
        }
    }

    fn sorted(a: &Hash, b: &Hash) -> [Hash; 2] {
        let mut ids = [*a, *b];
        ids.sort_by(|x, y| x.as_bytes().cmp(y.as_bytes()));
        ids
    }

    #[test]
    fn test_a_valid_chain_is_accepted_in_order() {
        let (_dir, mut store) = open();
        let signer = key(1);
        let events = chain_of(&signer, 3);
        ingest_all(&mut store, &events);
        let chain = store.chain(&author(&signer)).unwrap().unwrap();
        assert_eq!(
            chain,
            Chain {
                next_seq: 3,
                head: Some(events[2].id),
                frozen: false,
            }
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_duplicate_is_idempotent_and_changes_nothing() {
        let (_dir, mut store) = open();
        let signer = key(2);
        let events = chain_of(&signer, 2);
        ingest_all(&mut store, &events);
        let before = store.chain(&author(&signer)).unwrap();
        assert_eq!(
            ingest(&mut store, &events[0]),
            Ingest::Duplicate { id: events[0].id }
        );
        assert_eq!(
            ingest(&mut store, &events[1]),
            Ingest::Duplicate { id: events[1].id }
        );
        assert_eq!(store.chain(&author(&signer)).unwrap(), before);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_fork_freezes_the_chain_and_stores_both_headers() {
        let (_dir, mut store) = open();
        let signer = key(3);
        let who = author(&signer);
        let events = chain_of(&signer, 2);
        ingest_all(&mut store, &events);
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );
        assert_eq!(
            store.chain(&who).unwrap(),
            Some(Chain {
                next_seq: 1,
                head: Some(events[0].id),
                frozen: true,
            })
        );
        let proof = store.fork_proof(&who).unwrap().expect("a proof is stored");
        assert_eq!(proof.seq, 1);
        assert_eq!(
            [proof.first.id, proof.second.id],
            sorted(&events[1].id, &rival.id)
        );
        // The event that was applied stays stored. It just no longer applies.
        assert_eq!(store.event(&who, 1).unwrap(), Some(events[1].clone()));
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_frozen_chain_keeps_its_later_events_as_voided_evidence() {
        let (_dir, mut store) = open();
        let signer = key(4);
        let who = author(&signer);
        let events = chain_of(&signer, 3);
        ingest_all(&mut store, &events[..2]);
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        assert!(matches!(
            ingest(&mut store, &rival),
            Ingest::Fork { seq: 1, .. }
        ));
        let before = store.chain(&who).unwrap();
        // The later event arrives after the fork. It is kept as voided evidence: stored,
        // never applied, and the chain row is unchanged.
        assert_eq!(
            ingest(&mut store, &events[2]),
            Ingest::Voided {
                id: events[2].id,
                released: vec![],
            }
        );
        assert_eq!(store.event(&who, 2).unwrap(), Some(events[2].clone()));
        assert_eq!(store.chain(&who).unwrap(), before);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_fork_at_sequence_zero_leaves_no_applied_head() {
        let (_dir, mut store) = open();
        let signer = key(5);
        let who = author(&signer);
        let first = event(&signer, 0, None, Vec::new(), "first");
        let rival = event(&signer, 0, None, Vec::new(), "rival");
        ingest_all(&mut store, std::slice::from_ref(&first));
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: who,
                seq: 0
            }
        );
        assert_eq!(
            store.chain(&who).unwrap(),
            Some(Chain {
                next_seq: 0,
                head: None,
                frozen: true,
            })
        );
        assert_eq!(store.fork_proof(&who).unwrap().unwrap().seq, 0);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_fork_proof_backlink_releases_a_successor_as_parked() {
        let (_dir, mut store) = open();
        let fork_signer = key(27);
        let successor_signer = key(28);
        let missing = Hash::from_bytes([99; 32]);

        // Hold the sequence-zero event until its rival turns it into a proof header.
        let first = event(&fork_signer, 0, None, vec![missing], "waiting");
        assert_eq!(ingest(&mut store, &first), Ingest::Waiting { id: first.id });

        // This event waits for that header as its backlink while it is still missing.
        let successor = event(
            &successor_signer,
            1,
            Some(first.id),
            Vec::new(),
            "successor",
        );
        assert_eq!(
            ingest(&mut store, &successor),
            Ingest::Waiting { id: successor.id }
        );

        // The fork makes `first` present, but it can never become applied. The released
        // successor must remain held without waiting on the now-present proof header.
        let rival = event(&fork_signer, 0, None, Vec::new(), "rival");
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: author(&fork_signer),
                seq: 0,
            }
        );
        assert!(store.is_waiting(&successor.id));
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_conflict_below_the_fork_point_moves_the_fork_point_down() {
        let (_dir, mut store) = open();
        let signer = key(6);
        let who = author(&signer);
        let events = chain_of(&signer, 4);
        ingest_all(&mut store, &events);
        let high = event(&signer, 2, Some(events[1].id), Vec::new(), "high");
        assert_eq!(
            ingest(&mut store, &high),
            Ingest::Fork {
                author: who,
                seq: 2
            }
        );
        let low = event(&signer, 1, Some(events[0].id), Vec::new(), "low");
        assert_eq!(
            ingest(&mut store, &low),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );
        assert_eq!(
            store.chain(&who).unwrap(),
            Some(Chain {
                next_seq: 1,
                head: Some(events[0].id),
                frozen: true,
            })
        );
        let proof = store.fork_proof(&who).unwrap().unwrap();
        assert_eq!(proof.seq, 1);
        assert_eq!(
            [proof.first.id, proof.second.id],
            sorted(&events[1].id, &low.id)
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_the_fork_state_does_not_depend_on_which_header_arrived_first() {
        let signer = key(7);
        let who = author(&signer);
        let events = chain_of(&signer, 2);
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        let (_first_dir, mut first) = open();
        ingest_all(&mut first, &events);
        ingest(&mut first, &rival);
        let (_second_dir, mut second) = open();
        ingest_all(&mut second, &events[..1]);
        ingest(&mut second, &rival);
        ingest(&mut second, &events[1]);
        assert_eq!(first.chain(&who).unwrap(), second.chain(&who).unwrap());
        assert_eq!(
            first.fork_proof(&who).unwrap(),
            second.fork_proof(&who).unwrap()
        );
    }

    #[test]
    fn test_an_event_ahead_of_the_chain_waits_and_its_predecessor_releases_it() {
        let (_dir, mut store) = open();
        let signer = key(8);
        let who = author(&signer);
        let events = chain_of(&signer, 3);
        assert_eq!(
            ingest(&mut store, &events[2]),
            Ingest::Waiting { id: events[2].id }
        );
        assert!(
            store.event(&who, 2).unwrap().is_none(),
            "a waiting event is not stored"
        );
        assert_eq!(store.waiting_len(), 1);
        assert_eq!(
            ingest(&mut store, &events[0]),
            Ingest::Accepted {
                id: events[0].id,
                released: vec![],
            }
        );
        assert_eq!(
            ingest(&mut store, &events[1]),
            Ingest::Accepted {
                id: events[1].id,
                released: vec![events[2].id],
            }
        );
        assert_eq!(store.chain(&who).unwrap().unwrap().next_seq, 3);
        assert_eq!(store.waiting_len(), 0);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_an_event_waiting_for_an_after_hash_is_released_by_that_event() {
        let (_dir, mut store) = open();
        let x = key(9);
        let y = key(10);
        let x0 = event(&x, 0, None, Vec::new(), "x");
        let y0 = event(&y, 0, None, vec![x0.id], "y");
        assert_eq!(ingest(&mut store, &y0), Ingest::Waiting { id: y0.id });
        assert_eq!(
            ingest(&mut store, &x0),
            Ingest::Accepted {
                id: x0.id,
                released: vec![y0.id],
            }
        );
        assert_eq!(store.chain(&author(&y)).unwrap().unwrap().next_seq, 1);
        store.check_invariants().unwrap();
    }

    /// A `session.checkpoint` event (#3794) is an ordinary verified event to
    /// the store: it waits for an `after` hash it names like any other kind,
    /// is released by that event's arrival, and reads back byte for byte.
    #[test]
    fn test_a_session_checkpoint_waits_and_round_trips() {
        use id_store::session_checkpoint::{
            MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
        };

        let (_dir, mut store) = open();
        let x = key(21);
        let y = key(22);
        let x0 = event(&x, 0, None, Vec::new(), "x");
        let ext = ChainExt {
            kind: "session.checkpoint".to_owned(),
            group: None,
            after: vec![x0.id],
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: Some(SessionCheckpoint {
                header: SessionHeader {
                    session_id: Hash::digest(b"session"),
                    purpose: "collab editing".to_owned(),
                    participants: vec![y.verifying_key()],
                    started_ms: 1_000,
                    nonce: Hash::digest(b"nonce"),
                    mac_key_commitment: Hash::digest(b"mac key"),
                    mac_scope: MacScope::Shared,
                },
                segment: SegmentCheckpoint {
                    segment_seq: 0,
                    prev_checkpoint: None,
                    root: Hash::digest(b"root"),
                    event_count: 3,
                    start_ms: 1_000,
                    end_ms: 1_500,
                    audit_blob: None,
                },
            }),
            rotation: None,

            chat: None,
            anchor: None,
            thread: None,
        };
        let y0 = sign(&y, 0, None, None, ext).unwrap();
        assert_eq!(ingest(&mut store, &y0), Ingest::Waiting { id: y0.id });
        assert_eq!(
            ingest(&mut store, &x0),
            Ingest::Accepted {
                id: x0.id,
                released: vec![y0.id],
            }
        );
        assert_eq!(store.event(&author(&y), 0).unwrap(), Some(y0));
        store.check_invariants().unwrap();
    }

    /// A signed `session.checkpoint` event for `key` at chain position `seq`:
    /// segment `segment_seq` of one fixed session, naming `prev` as its
    /// predecessor checkpoint.
    fn checkpoint_event(
        key: &SigningKey,
        seq: SeqNum,
        backlink: Option<Hash>,
        segment_seq: u64,
        prev: Option<Hash>,
    ) -> Event {
        use id_store::session_checkpoint::{
            MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
        };

        let ext = ChainExt {
            kind: "session.checkpoint".to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: Some(SessionCheckpoint {
                header: SessionHeader {
                    session_id: Hash::digest(b"session"),
                    purpose: "collab editing".to_owned(),
                    participants: vec![key.verifying_key()],
                    started_ms: 1_000,
                    nonce: Hash::digest(b"nonce"),
                    mac_key_commitment: Hash::digest(b"mac key"),
                    mac_scope: MacScope::Shared,
                },
                segment: SegmentCheckpoint {
                    segment_seq,
                    prev_checkpoint: prev,
                    root: Hash::digest(b"root"),
                    event_count: 3,
                    start_ms: 1_000,
                    end_ms: 1_500,
                    audit_blob: None,
                },
            }),
            rotation: None,

            chat: None,
            anchor: None,
            thread: None,
        };
        sign(key, seq, backlink, None, ext).unwrap()
    }

    /// The verifier walk for checkpoints (#3794): a checkpoint whose
    /// predecessor is not yet stored waits for it and is released by its
    /// arrival, exactly like an `after` dependency.
    #[test]
    fn test_a_checkpoint_waits_for_its_predecessor() {
        let (_dir, mut store) = open();
        let y = key(23);
        let seg0 = checkpoint_event(&y, 0, None, 0, None);
        let seg1 = checkpoint_event(&y, 1, Some(seg0.id), 1, Some(seg0.id));
        assert_eq!(ingest(&mut store, &seg1), Ingest::Waiting { id: seg1.id });
        assert_eq!(
            ingest(&mut store, &seg0),
            Ingest::Accepted {
                id: seg0.id,
                released: vec![seg1.id],
            }
        );
        store.check_invariants().unwrap();
    }

    /// A checkpoint that skips a segment — its predecessor is segment 0 but
    /// it claims segment 3 — is refused, not applied.
    #[test]
    fn test_a_checkpoint_that_skips_a_segment_is_refused() {
        let (_dir, mut store) = open();
        let y = key(24);
        let seg0 = checkpoint_event(&y, 0, None, 0, None);
        ingest(&mut store, &seg0);
        let seg3 = checkpoint_event(&y, 1, Some(seg0.id), 3, Some(seg0.id));
        assert!(matches!(
            ingest(&mut store, &seg3),
            Ingest::Refused(Refusal::Malformed(_))
        ));
        store.check_invariants().unwrap();
    }

    /// A checkpoint whose `prev_checkpoint` names an event that is not a
    /// checkpoint of the same session is refused.
    #[test]
    fn test_a_checkpoint_naming_a_foreign_predecessor_is_refused() {
        let (_dir, mut store) = open();
        let y = key(25);
        let plain = event(&y, 0, None, Vec::new(), "message");
        ingest(&mut store, &plain);
        let seg1 = checkpoint_event(&y, 1, Some(plain.id), 1, Some(plain.id));
        assert!(matches!(
            ingest(&mut store, &seg1),
            Ingest::Refused(Refusal::Malformed(_))
        ));
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_an_after_hash_naming_a_voided_event_is_applied() {
        let (_dir, mut store) = open();
        let x = key(11);
        let y = key(12);
        let events = chain_of(&x, 2);
        ingest_all(&mut store, &events);
        let rival = event(&x, 1, Some(events[0].id), Vec::new(), "rival");
        ingest(&mut store, &rival);
        // events[1] is stored, and the fork voided it. It is present, so y0 does not wait.
        let y0 = event(&y, 0, None, vec![events[1].id], "y");
        assert_eq!(
            ingest(&mut store, &y0),
            Ingest::Accepted {
                id: y0.id,
                released: vec![],
            }
        );
        assert_eq!(store.chain(&author(&y)).unwrap().unwrap().next_seq, 1);
    }

    #[test]
    fn test_a_dependent_on_a_post_fork_event_resolves_in_either_arrival_order() {
        // The order matrix of #12050: one signed event set — a chain through sequence 2,
        // a rival at sequence 1, and another author's event whose `after` names sequence
        // 2 — delivered fork-last and fork-first, per event and as a batch. The dependent
        // event's disposition and the presence of the event it names must not depend on
        // the order: the sequence-2 event is present in both orders and applied in
        // neither final state, and the dependent applies in both.
        let x = key(51);
        let y = key(52);
        let x_events = chain_of(&x, 3);
        let rival = event(&x, 1, Some(x_events[0].id), Vec::new(), "rival");
        let dependent = event(&y, 0, None, vec![x_events[2].id], "y");

        let assert_final_state = |store: &EventStore| {
            assert_eq!(
                store.event(&author(&x), 2).unwrap(),
                Some(x_events[2].clone()),
                "the sequence-2 event is present"
            );
            assert_eq!(
                store.chain(&author(&x)).unwrap(),
                Some(Chain {
                    next_seq: 1,
                    head: Some(x_events[0].id),
                    frozen: true,
                })
            );
            assert_eq!(store.chain(&author(&y)).unwrap().unwrap().next_seq, 1);
            store.check_invariants().unwrap();
        };

        // Fork last, per event: the sequence-2 event applies, then the fork voids it.
        {
            let (_dir, mut store) = open();
            ingest_all(&mut store, &x_events);
            assert!(matches!(
                ingest(&mut store, &rival),
                Ingest::Fork { seq: 1, .. }
            ));
            assert_eq!(
                ingest(&mut store, &dependent),
                Ingest::Accepted {
                    id: dependent.id,
                    released: vec![],
                }
            );
            assert_final_state(&store);
        }
        // Fork first, per event: the sequence-2 event arrives above the fork point and
        // is kept as voided evidence, so the dependent still applies.
        {
            let (_dir, mut store) = open();
            ingest_all(&mut store, &x_events[..2]);
            assert!(matches!(
                ingest(&mut store, &rival),
                Ingest::Fork { seq: 1, .. }
            ));
            assert_eq!(
                ingest(&mut store, &x_events[2]),
                Ingest::Voided {
                    id: x_events[2].id,
                    released: vec![],
                }
            );
            assert_eq!(
                ingest(&mut store, &dependent),
                Ingest::Accepted {
                    id: dependent.id,
                    released: vec![],
                }
            );
            assert_final_state(&store);
        }
        // Both orders again, as one batch each.
        for order in [
            vec![&x_events[0], &x_events[1], &x_events[2], &rival, &dependent],
            vec![&x_events[0], &x_events[1], &rival, &x_events[2], &dependent],
        ] {
            let (_dir, mut store) = open();
            let batch: Vec<Vec<u8>> = order.iter().map(|event| event.bytes.clone()).collect();
            let outcomes = store.ingest_batch(&batch, 0).unwrap();
            assert_eq!(
                outcomes.last(),
                Some(&Ingest::Accepted {
                    id: dependent.id,
                    released: vec![],
                }),
                "the dependent applies in the batch order {outcomes:?}"
            );
            assert_final_state(&store);
        }
    }

    #[test]
    fn test_a_backlink_that_is_not_the_applied_head_is_parked_and_not_stored() {
        let (_dir, mut store) = open();
        let signer = key(13);
        let who = author(&signer);
        let events = chain_of(&signer, 1);
        ingest_all(&mut store, &events);
        let stray = event(
            &signer,
            1,
            Some(Hash::digest(b"not the head")),
            Vec::new(),
            "stray",
        );
        assert_eq!(ingest(&mut store, &stray), Ingest::Waiting { id: stray.id });
        assert!(
            store.event(&who, 1).unwrap().is_none(),
            "a parked event is not stored"
        );
        assert_eq!(store.chain(&who).unwrap().unwrap().next_seq, 1);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_released_event_whose_backlink_is_a_fork_proof_header_is_parked() {
        // R, by another author, names H2 as its backlink and waits for it. H2 is a rival of the
        // applied H1 by the first author, so its arrival forks that chain, and H2 becomes a proof
        // header: present, but never stored. R is released by that. It cannot link to H2, so it
        // must park. Holding it to wait for H2 would wait on a dependency that is already present.
        // The forking author's own event above the fork point reaches this path too: it is
        // decided on its backlink, not refused for sitting above the point.
        let (_dir, mut store) = open();
        let forker = key(15);
        let other = key(16);
        let applied = event(&forker, 0, None, Vec::new(), "first");
        let rival = event(&forker, 0, None, Vec::new(), "rival");
        let after = event(&other, 1, Some(rival.id), Vec::new(), "after");
        assert!(matches!(
            ingest(&mut store, &applied),
            Ingest::Accepted { .. }
        ));
        assert_eq!(ingest(&mut store, &after), Ingest::Waiting { id: after.id });
        assert!(matches!(
            ingest(&mut store, &rival),
            Ingest::Fork { seq: 0, .. }
        ));
        store.check_invariants().unwrap();
        assert!(
            store.event(&author(&other), 1).unwrap().is_none(),
            "a parked event is not stored"
        );
    }

    #[test]
    fn test_bytes_that_do_not_verify_are_refused_and_change_nothing() {
        let (_dir, mut store) = open();
        let signer = key(14);
        let events = chain_of(&signer, 1);
        assert!(matches!(
            store.ingest(b"not cbor", 0).unwrap(),
            Ingest::Refused(Refusal::Malformed(_))
        ));
        // The signature is 64 bytes after the 0x58 0x40 header at offset 37. Flip one.
        let mut forged = events[0].bytes.clone();
        forged[48] ^= 0x01;
        let outcome = store.ingest(&forged, 0).unwrap();
        assert!(
            matches!(&outcome, Ingest::Refused(Refusal::Malformed(message)) if message.contains("signature")),
            "a forged signature was not refused: {outcome:?}"
        );
        assert!(store.chain(&author(&signer)).unwrap().is_none());
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_frozen_refusal_gives_the_frozen_reason() {
        // The frozen refusal is now only for an event at the fork point itself that
        // displaces neither of the proof's two headers: the position holds one event,
        // and the headers are the events present there. Three events at sequence 1,
        // taken in ID order: the first is stored, the second forks the chain and the
        // proof holds the two of them, and the third displaces neither.
        let (_dir, mut store) = open();
        let signer = key(4);
        let events = chain_of(&signer, 1);
        ingest_all(&mut store, &events);
        let mut at_point: Vec<Event> = ["one", "two", "three"]
            .into_iter()
            .map(|kind| event(&signer, 1, Some(events[0].id), Vec::new(), kind))
            .collect();
        at_point.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
        assert!(matches!(
            ingest(&mut store, &at_point[0]),
            Ingest::Accepted { .. }
        ));
        assert!(matches!(
            ingest(&mut store, &at_point[1]),
            Ingest::Fork { seq: 1, .. }
        ));
        let result = ingest(&mut store, &at_point[2]);
        assert_eq!(result, Ingest::Refused(Refusal::Frozen));
        assert_eq!(result.reason(), Some(Reason::Frozen));
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_held_event_and_a_capped_one_give_the_waiting_reason() {
        let (_dir, mut store) = open_with(WaitingLimits::new(2, WEEK_MS));
        let signer = key(15);
        let events = chain_of(&signer, 5);
        let held = ingest(&mut store, &events[2]);
        assert_eq!(held, Ingest::Waiting { id: events[2].id });
        assert_eq!(held.reason(), Some(Reason::Waiting));
        ingest(&mut store, &events[3]);
        let capped = ingest(&mut store, &events[4]);
        assert_eq!(capped, Ingest::Refused(Refusal::WaitingFull));
        assert_eq!(capped.reason(), Some(Reason::Waiting));
    }

    #[test]
    fn test_a_malformed_event_gives_no_reason() {
        let (_dir, mut store) = open();
        let result = store.ingest(&[0xff, 0x00], 0).unwrap();
        assert!(matches!(result, Ingest::Refused(Refusal::Malformed(_))));
        assert_eq!(
            result.reason(),
            None,
            "bytes that do not verify are not an event"
        );
    }

    #[test]
    fn test_waiting_events_past_the_author_cap_are_refused() {
        let (_dir, mut store) = open_with(WaitingLimits::new(2, WEEK_MS));
        let signer = key(15);
        let who = author(&signer);
        let events = chain_of(&signer, 5);
        assert_eq!(
            ingest(&mut store, &events[2]),
            Ingest::Waiting { id: events[2].id }
        );
        assert_eq!(
            ingest(&mut store, &events[3]),
            Ingest::Waiting { id: events[3].id }
        );
        assert_eq!(
            ingest(&mut store, &events[4]),
            Ingest::Refused(Refusal::WaitingFull)
        );
        assert_eq!(store.waiting_count(&who), 2);
        assert!(store.event(&who, 4).unwrap().is_none());
    }

    #[test]
    fn test_a_waiting_event_expires_and_is_not_released_by_its_dependency() {
        let (_dir, mut store) = open_with(WaitingLimits::new(256, 1_000));
        let signer = key(16);
        let events = chain_of(&signer, 2);
        store.ingest(&events[1].bytes, 0).unwrap();
        assert_eq!(store.expire_waiting(1_000).unwrap(), 1);
        assert_eq!(
            store.ingest(&events[0].bytes, 1_000).unwrap(),
            Ingest::Accepted {
                id: events[0].id,
                released: vec![],
            }
        );
        assert!(store.event(&author(&signer), 1).unwrap().is_none());
        assert_eq!(store.waiting_len(), 0);
    }

    #[test]
    fn test_expiring_a_held_event_removes_its_device_operation_row() {
        let (_dir, mut store) = open_with(WaitingLimits::new(256, 1_000));
        let signer = key(160);
        let events = chain_of(&signer, 2);
        assert_eq!(
            ingest(&mut store, &events[1]),
            Ingest::Waiting { id: events[1].id }
        );
        store
            .write(|txn| {
                txn.open_table(DEVICE_OPS)?
                    .insert(events[1].id.as_bytes().as_slice(), b"test op".as_slice())?;
                Ok(())
            })
            .unwrap();

        assert_eq!(store.expire_waiting(1_000).unwrap(), 1);
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(events[1].id.as_bytes().as_slice())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_a_held_device_operation_is_written_with_its_event_and_kept_when_released() {
        let (_dir, mut store) = open_with(WaitingLimits::new(256, WEEK_MS));
        let signer = key(96);
        let group = Hash::digest(b"released device group");
        let body = encode_group_event(&GroupEvent {
            id: Hash::digest(b"released device body id"),
            author: *signer.verifying_key().as_bytes(),
            after: vec![],
            group: Some(group),
            at: None,
            body: GroupBody::Device(DeviceOp::Add {
                device: *key(98).verifying_key().as_bytes(),
                scope: GroupRole::Admin,
            }),
        })
        .unwrap();
        // The dependency the device event waits for: a plain event it does not have.
        let dependency = event(&key(97), 0, None, Vec::new(), "message");
        let device = sign(
            &signer,
            0,
            None,
            Some(&body),
            ChainExt {
                kind: "group.event".to_owned(),
                group: Some(group),
                after: vec![dependency.id],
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
        assert_eq!(
            store
                .ingest_with_body(&device.bytes, Some(&body), 0)
                .unwrap(),
            Ingest::Waiting { id: device.id }
        );
        // The waiting path writes the operation in the ingest transaction, not on release.
        {
            let txn = store.db.begin_read().unwrap();
            assert!(
                txn.open_table(DEVICE_OPS)
                    .unwrap()
                    .get(device.id.as_bytes().as_slice())
                    .unwrap()
                    .is_some(),
                "a held device operation is written with its event"
            );
        }

        // The dependency arrives, releasing the held event, which is stored.
        assert!(matches!(
            store.ingest(&dependency.bytes, 0).unwrap(),
            Ingest::Accepted { .. }
        ));
        assert!(store.event(&author(&signer), 0).unwrap().is_some());
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(device.id.as_bytes().as_slice())
                .unwrap()
                .is_some(),
            "a released event keeps the operation it was held with"
        );
    }

    #[test]
    fn test_a_device_operation_body_on_a_duplicate_attaches_in_the_same_transaction() {
        let (_dir, mut store) = open();
        let signer = key(99);
        let (event, body) = device_grant(&signer);
        // The header arrives alone first, as an older sync path would deliver it.
        assert!(matches!(
            store.ingest_with_body(&event.bytes, None, 0).unwrap(),
            Ingest::Accepted { .. }
        ));
        {
            let txn = store.db.begin_read().unwrap();
            assert!(
                txn.open_table(DEVICE_OPS)
                    .unwrap()
                    .get(event.id.as_bytes().as_slice())
                    .unwrap()
                    .is_none()
            );
        }

        // The body follows on the duplicate path, and its operation is written there.
        assert_eq!(
            store
                .ingest_with_body(&event.bytes, Some(&body), 0)
                .unwrap(),
            Ingest::Duplicate { id: event.id }
        );
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_some(),
            "a duplicate carrying the body writes its device operation"
        );
    }

    #[test]
    fn test_group_members_follow_applied_events_only() {
        let (_dir, mut store) = open();
        let signer = key(17);
        let who = author(&signer);
        let group = Hash::digest(b"group");
        let grouped = |seq: SeqNum, backlink: Option<Hash>| {
            let ext = ChainExt {
                kind: "message".to_owned(),
                group: Some(group),
                after: Vec::new(),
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
            };
            sign(&signer, seq, backlink, None, ext).unwrap()
        };
        let first = grouped(0, None);
        let second = grouped(1, Some(first.id));
        ingest(&mut store, &second);
        assert_eq!(
            store.group_members(&group).unwrap(),
            [] as [([u8; 32], p2panda_core::SeqNum); 0]
        );
        ingest(&mut store, &first);
        assert_eq!(
            store.group_members(&group).unwrap(),
            vec![(who, 0), (who, 1)]
        );
        store.check_invariants().unwrap();
    }

    /// A signed group operation and its encoded body, for the production path.
    fn group_op(
        key: &SigningKey,
        seq: SeqNum,
        backlink: Option<Hash>,
        after: Vec<Hash>,
        group: Option<Hash>,
        action: &GroupAction<AuthId, ()>,
    ) -> (Event, Vec<u8>) {
        let body = id_core::membership::body::encode_body(action).unwrap();
        let ext = ChainExt {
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
        };
        let event = sign(key, seq, backlink, Some(&body), ext).unwrap();
        (event, body)
    }

    fn ingest_op(store: &mut EventStore, event: &Event, body: &[u8]) {
        store.ingest_with_body(&event.bytes, Some(body), 0).unwrap();
    }

    fn individual(key: &SigningKey) -> p2panda_auth::group::GroupMember<AuthId> {
        p2panda_auth::group::GroupMember::Individual(AuthId::Key(author(key)))
    }

    /// The fold gate on production ingest (#168): a role change is an Admin's to make, so a
    /// manager's promote — which the membership layer alone accepts — does not apply, while
    /// the Admin's own operations do. The roster follows the fold's verdict.
    #[test]
    fn test_a_managers_promote_is_refused_by_the_group_fold() {
        let (alice, bob, carol) = (key(31), key(32), key(33));
        let (_dir, mut store) = open();

        // Alice creates the group with Bob as a reader. The group is the create's ID.
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);
        assert!(store.event_applied(&group).unwrap());

        // Alice adds Carol as a reader, then promotes Bob to manager: both are an Admin's
        // operations (the creator is the group's Admin), and both apply.
        let add_carol = GroupAction::Add {
            member: individual(&carol),
            access: p2panda_auth::Access::read(),
        };
        let (add_event, add_body) = group_op(
            &alice,
            1,
            Some(create_event.id),
            vec![create_event.id],
            Some(group),
            &add_carol,
        );
        ingest_op(&mut store, &add_event, &add_body);
        assert!(store.event_applied(&add_event.id).unwrap());

        let promote_bob = GroupAction::Promote {
            member: individual(&bob),
            access: p2panda_auth::Access::manage(),
        };
        let (promote_event, promote_body) = group_op(
            &alice,
            2,
            Some(add_event.id),
            vec![add_event.id],
            Some(group),
            &promote_bob,
        );
        ingest_op(&mut store, &promote_event, &promote_body);
        assert!(store.event_applied(&promote_event.id).unwrap());

        // Bob, a manager but not an Admin, promotes Carol to writer. The membership layer
        // accepts a manager's promote; the group fold refuses it (only an Admin changes a
        // role), so the operation does not apply and Carol stays a reader on the roster.
        let bob_promotes = GroupAction::Promote {
            member: individual(&carol),
            access: p2panda_auth::Access::write(),
        };
        let (bob_event, bob_body) = group_op(
            &bob,
            0,
            None,
            vec![promote_event.id],
            Some(group),
            &bob_promotes,
        );
        ingest_op(&mut store, &bob_event, &bob_body);
        assert!(
            !store.event_applied(&bob_event.id).unwrap(),
            "a manager's role change must not apply: the fold reserves it to an Admin"
        );
        let mut roster = store.roster(&group).unwrap();
        roster.sort_unstable();
        let mut expected = vec![author(&alice), author(&bob), author(&carol)];
        expected.sort_unstable();
        assert_eq!(roster, expected);
        store.check_invariants().unwrap();
    }

    /// The roster memo (#13043): resolving a roster folds the whole
    /// store, so reads are served from the memo until the next
    /// committed ingest moves the store generation. The resolution
    /// count — not a clock — is the oracle: it grows once per
    /// generation, however many unrelated events were ingested, and a
    /// removal ingested after reads were memoized still takes effect
    /// on the next read.
    #[test]
    fn test_roster_reads_are_memoized_until_the_next_ingest() {
        let (alice, bob, carol) = (key(61), key(62), key(63));
        let (_dir, mut store) = open();

        // Alice creates the group with Bob as a reader.
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);
        assert!(store.event_applied(&group).unwrap());

        let mut expected = vec![author(&alice), author(&bob)];
        expected.sort_unstable();
        let mut roster = store.roster(&group).unwrap();
        roster.sort_unstable();
        assert_eq!(roster, expected);
        assert_eq!(store.roster_resolutions(), 1);

        // Repeated reads — the relay gate's per-message pattern — are
        // memo hits: no further fold of the store.
        for _ in 0..4 {
            assert_eq!(store.roster(&group).unwrap().len(), 2);
        }
        assert_eq!(store.roster_resolutions(), 1);

        // A burst of unrelated content events moves the generation, so
        // the next read re-resolves — once, however large the burst —
        // and the reads after it are memo hits again.
        let mut backlink = None;
        for seq in 0..8 {
            let event = event_with_body(&carol, seq, backlink, b"unrelated content");
            backlink = Some(event.id);
            let outcome = store
                .ingest_with_body(&event.bytes, Some(b"unrelated content"), 0)
                .unwrap();
            assert!(matches!(outcome, Ingest::Accepted { .. }), "{outcome:?}");
        }
        assert_eq!(store.roster(&group).unwrap().len(), 2);
        assert_eq!(store.roster_resolutions(), 2);
        assert_eq!(store.roster(&group).unwrap().len(), 2);
        assert_eq!(store.roster_resolutions(), 2);

        // A removal ingested after the memo was populated takes effect
        // on the next read: one more resolution, and Bob is gone.
        let remove_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let (remove_event, remove_body) = group_op(
            &alice,
            1,
            Some(create_event.id),
            vec![create_event.id],
            Some(group),
            &remove_bob,
        );
        ingest_op(&mut store, &remove_event, &remove_body);
        assert!(store.event_applied(&remove_event.id).unwrap());
        assert_eq!(store.roster(&group).unwrap(), vec![author(&alice)]);
        assert_eq!(store.roster_resolutions(), 3);
        store.check_invariants().unwrap();
    }

    /// The memo contract under concurrent readers (#26883): readers on
    /// several threads share the store's read lock and fill both memos
    /// while a membership removal commits under the write lock. Every
    /// reader's sequence of rosters is linearizable against that one
    /// write: it sees the two-member roster, then the one-member roster,
    /// and never the old roster again once it has seen the new one. After
    /// the write, every read on every thread sees it.
    #[test]
    fn test_concurrent_roster_readers_see_a_later_write() {
        use id_store::store_traits::SharedEventStore;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (alice, bob) = (key(71), key(72));
        let (_dir, mut store) = open();
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);
        let remove_bob = GroupAction::Remove {
            member: individual(&bob),
        };
        let (remove_event, remove_body) = group_op(
            &alice,
            1,
            Some(create_event.id),
            vec![create_event.id],
            Some(group),
            &remove_bob,
        );
        let mut both = vec![author(&alice), author(&bob)];
        both.sort_unstable();
        let only_alice = vec![author(&alice)];

        let shared = SharedEventStore::new(store);
        let written = AtomicBool::new(false);
        let read_roster = |shared: &SharedEventStore<EventStore>| {
            let mut roster = shared
                .read(|store| Ok(store.roster(&group)))
                .unwrap()
                .unwrap();
            roster.sort_unstable();
            roster
        };
        let read_create = |shared: &SharedEventStore<EventStore>| {
            shared
                .read(|store| Ok(store.event_by_id(&group)))
                .unwrap()
                .unwrap()
                .map(|event| event.id)
        };

        std::thread::scope(|scope| {
            let readers: Vec<_> = (0..6)
                .map(|_| {
                    let shared = shared.clone();
                    let (both, only_alice, written) = (&both, &only_alice, &written);
                    scope.spawn(move || {
                        let mut seen_new = false;
                        for _ in 0..200 {
                            // Read the flag before the roster: a reader that
                            // saw the write committed must see its effect.
                            let committed = written.load(Ordering::SeqCst);
                            let roster = read_roster(&shared);
                            assert_eq!(read_create(&shared), Some(group));
                            if roster == *only_alice {
                                seen_new = true;
                            } else {
                                assert_eq!(roster, *both, "a roster no history produces");
                                assert!(!seen_new, "the old roster came back after the new one");
                                assert!(!committed, "a read after the write saw the old roster");
                            }
                        }
                    })
                })
                .collect();
            let writer = scope.spawn(|| {
                std::thread::yield_now();
                let outcome = shared
                    .ingest(&remove_event.bytes, Some(&remove_body), 0)
                    .unwrap();
                assert!(matches!(outcome, Ingest::Accepted { .. }), "{outcome:?}");
                written.store(true, Ordering::SeqCst);
            });
            writer.join().unwrap();
            for reader in readers {
                reader.join().unwrap();
            }
        });

        std::thread::scope(|scope| {
            for _ in 0..4 {
                let shared = shared.clone();
                let only_alice = &only_alice;
                scope.spawn(move || {
                    for _ in 0..20 {
                        assert_eq!(read_roster(&shared), *only_alice);
                    }
                });
            }
        });
        shared
            .read(|store| Ok(store.check_invariants()))
            .unwrap()
            .unwrap();
    }

    /// Compaction leaves the store generation alone (#26883), which is
    /// sound only because it changes no roster: it keeps membership
    /// actions and every applied event's residue. Oracle: a roster
    /// memoized before compaction is still served after it, without a
    /// new fold, and equals the roster a fresh store resolves from the
    /// compacted file after a reopen.
    #[test]
    fn test_roster_memo_survives_compaction() {
        let (alice, bob) = (key(73), key(74));
        let (dir, mut store) = open();
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);
        let mut backlink = Some(create_event.id);
        for seq in 1..5 {
            let message = event(&alice, seq, backlink, Vec::new(), "message");
            backlink = Some(message.id);
            assert!(matches!(
                ingest(&mut store, &message),
                Ingest::Accepted { .. }
            ));
        }

        let mut before = store.roster(&group).unwrap();
        before.sort_unstable();
        let resolutions = store.roster_resolutions();

        let policy = super::super::CompactionPolicy {
            live_kinds: ["message", "group.op"]
                .iter()
                .map(ToString::to_string)
                .collect(),
            retain_recent: 0,
        };
        let compacted = store.compact(&policy).unwrap();
        assert!(
            compacted >= 1,
            "the test needs compaction to reclaim something"
        );
        assert!(store.event_applied(&group).unwrap(), "the group op is kept");

        let mut memoized = store.roster(&group).unwrap();
        memoized.sort_unstable();
        assert_eq!(memoized, before);
        assert_eq!(
            store.roster_resolutions(),
            resolutions,
            "served from the memo"
        );
        store.check_invariants().unwrap();

        drop(store);
        let reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let mut fresh = reopened.roster(&group).unwrap();
        fresh.sort_unstable();
        assert_eq!(fresh, memoized, "the memo answer matches a fresh resolve");
        assert_eq!(reopened.roster_resolutions(), 1);
    }

    /// The fold gate is a function of the stored set, so it survives a reopen (replay) and a
    /// manager's removal of a plain member — an operation the fold allows — still applies.
    #[test]
    fn test_the_fold_gate_survives_a_reopen_and_allows_a_managers_removal() {
        let dir = tempfile::tempdir().unwrap();
        let (alice, bob, carol) = (key(34), key(35), key(36));
        let group;
        let bob_promote_id;
        let remove_id;
        {
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            let create = GroupAction::Create {
                initial_members: vec![
                    (individual(&alice), p2panda_auth::Access::manage()),
                    (individual(&bob), p2panda_auth::Access::manage()),
                    (individual(&carol), p2panda_auth::Access::read()),
                ],
            };
            let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
            group = create_event.id;
            ingest_op(&mut store, &create_event, &create_body);

            // Bob (manager, not Admin) promotes Carol: refused by the fold.
            let bob_promotes = GroupAction::Promote {
                member: individual(&carol),
                access: p2panda_auth::Access::write(),
            };
            let (bob_event, bob_body) = group_op(
                &bob,
                0,
                None,
                vec![create_event.id],
                Some(group),
                &bob_promotes,
            );
            bob_promote_id = bob_event.id;
            ingest_op(&mut store, &bob_event, &bob_body);

            // Bob removes Carol: a manager may remove a plain member, and the fold's chain
            // rule is met by a manager who holds Manage at his position, so this applies.
            let bob_removes = GroupAction::Remove {
                member: individual(&carol),
            };
            let (remove_event, remove_body) = group_op(
                &bob,
                1,
                Some(bob_event.id),
                vec![create_event.id],
                Some(group),
                &bob_removes,
            );
            remove_id = remove_event.id;
            ingest_op(&mut store, &remove_event, &remove_body);
            assert!(store.event_applied(&remove_id).unwrap());
        }
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert!(
            !store.event_applied(&bob_promote_id).unwrap(),
            "the fold's refusal is re-derived on reopen, not remembered"
        );
        assert!(store.event_applied(&remove_id).unwrap());
        let mut roster = store.roster(&group).unwrap();
        roster.sort_unstable();
        let mut expected = vec![author(&alice), author(&bob)];
        expected.sort_unstable();
        assert_eq!(roster, expected);
        store.check_invariants().unwrap();
    }

    /// Codex P1 on PR #3725: a manager's removal of the group's Admin creator is refused by
    /// the fold, and the refused operation must be a no-op for authority too — the Admin's own
    /// later operation still applies, because the membership layer no longer contains the
    /// removal it was judged against.
    #[test]
    fn test_a_fold_refused_removal_does_not_strip_the_admins_authority() {
        let (alice, bob) = (key(41), key(42));
        let (_dir, mut store) = open();

        // Alice (the creator, hence the Admin) creates the group with Bob as a manager.
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::manage()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);
        assert!(store.event_applied(&group).unwrap());

        // Bob, a manager but not an Admin, removes Alice. The membership layer alone takes a
        // manager's removal seriously; the fold refuses it (only an Admin removes an Admin),
        // so the operation does not apply.
        let bob_removes = GroupAction::Remove {
            member: individual(&alice),
        };
        let (remove_event, remove_body) = group_op(
            &bob,
            0,
            None,
            vec![create_event.id],
            Some(group),
            &bob_removes,
        );
        ingest_op(&mut store, &remove_event, &remove_body);
        assert!(
            !store.event_applied(&remove_event.id).unwrap(),
            "a manager's removal of the Admin must not apply: the fold refuses it"
        );

        // Alice removes Bob, causally after Bob's refused removal. The fold accepts it (she
        // is still the Admin) and the roster still lists her, so it must apply: the refused
        // removal is a no-op, not a loss of her authority.
        let alice_removes = GroupAction::Remove {
            member: individual(&bob),
        };
        let (answer_event, answer_body) = group_op(
            &alice,
            1,
            Some(create_event.id),
            vec![remove_event.id],
            Some(group),
            &alice_removes,
        );
        ingest_op(&mut store, &answer_event, &answer_body);
        assert!(
            store.event_applied(&answer_event.id).unwrap(),
            "the Admin's operation after a fold-refused removal of her must still apply"
        );
        assert_eq!(store.roster(&group).unwrap(), vec![author(&alice)]);
        store.check_invariants().unwrap();
    }

    /// Codex P2 on PR #3725: a create that lists its author below Manage is not bridged (the
    /// fold would silently upgrade the creator to Admin), so when the membership layer then
    /// refuses the author's removal of a manager, the roster — which follows the applied
    /// decisions — still lists that manager.
    #[test]
    fn test_a_create_listing_its_author_below_manage_keeps_the_membership_roster() {
        let (alice, bob) = (key(43), key(44));
        let (_dir, mut store) = open();

        // Alice creates the group listing herself with Read and Bob with Manage.
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::read()),
                (individual(&bob), p2panda_auth::Access::manage()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        let group = create_event.id;
        ingest_op(&mut store, &create_event, &create_body);

        // Alice (Read in the membership layer) removes Bob: the layer refuses it for
        // insufficient access, so it does not apply — and the roster must agree, listing Bob.
        let alice_removes = GroupAction::Remove {
            member: individual(&bob),
        };
        let (remove_event, remove_body) = group_op(
            &alice,
            1,
            Some(create_event.id),
            vec![create_event.id],
            Some(group),
            &alice_removes,
        );
        ingest_op(&mut store, &remove_event, &remove_body);
        assert!(
            !store.event_applied(&remove_event.id).unwrap(),
            "a reader's removal of a manager must not apply"
        );
        let mut roster = store.roster(&group).unwrap();
        roster.sort_unstable();
        let mut expected = vec![author(&alice), author(&bob)];
        expected.sort_unstable();
        assert_eq!(
            roster, expected,
            "the roster must agree with the applied decisions: Bob was not removed"
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_ingested_state_survives_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(18);
        let who = author(&signer);
        let events = chain_of(&signer, 2);
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        {
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            ingest_all(&mut store, &events);
            ingest(&mut store, &rival);
        }
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert_eq!(
            store.chain(&who).unwrap(),
            Some(Chain {
                next_seq: 1,
                head: Some(events[0].id),
                frozen: true,
            })
        );
        assert!(store.fork_proof(&who).unwrap().is_some());
        store.check_invariants().unwrap();
    }

    /// The IDs of `who`'s applied events, in sequence order.
    fn applied_ids(store: &EventStore, who: &AuthorKey) -> Vec<Hash> {
        let next = store.chain(who).unwrap().map_or(0, |chain| chain.next_seq);
        (0..next)
            .map(|seq| {
                store
                    .event(who, seq)
                    .unwrap()
                    .expect("an applied event is stored")
                    .id
            })
            .collect()
    }

    /// What a store reports for `who`: the chain row and the fork proof.
    fn state_of(store: &EventStore, who: &AuthorKey) -> (Option<Chain>, Option<ForkProof>) {
        (store.chain(who).unwrap(), store.fork_proof(who).unwrap())
    }

    #[test]
    fn test_a_fork_at_sequence_zero_keeps_an_event_that_names_the_voided_one_applied() {
        let (_dir, mut store) = open();
        let (x, y) = (key(20), key(21));
        let x0 = event(&x, 0, None, Vec::new(), "message");
        let y0 = event(&y, 0, None, vec![x0.id], "message");
        let rival = event(&x, 0, None, Vec::new(), "rival");
        ingest_all(&mut store, &[x0, y0.clone()]);
        assert_eq!(applied_ids(&store, &author(&y)), vec![y0.id]);
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: author(&x),
                seq: 0
            }
        );
        assert_eq!(
            applied_ids(&store, &author(&y)),
            vec![y0.id],
            "y0 names x0, which the fork voided. x0 is still present, so y0 stays applied"
        );
        assert_eq!(
            store.chain(&author(&y)).unwrap().unwrap().next_seq,
            1,
            "y's chain keeps its applied event"
        );
        store.check_invariants().unwrap();
    }

    /// A fork voids only the forked author's own events from its fork point on. Honest events
    /// of other authors that name a voided event still apply, and so do their later events:
    /// the voided event is present, so it does not wait. Phase 1 has no membership or authority
    /// model, so the design's authority-based voiding (decision 1) cannot run yet. It replaces
    /// this rule in Phase 2 (P2.3).
    #[test]
    fn test_a_fork_voids_only_the_forked_chain_until_p2_3_authority_voiding() {
        let (_dir, mut store) = open();
        let (x, y, z) = (key(22), key(23), key(24));
        let x0 = event(&x, 0, None, Vec::new(), "message");
        let x1 = event(&x, 1, Some(x0.id), Vec::new(), "message");
        ingest_all(&mut store, &[x0.clone(), x1.clone()]);
        let rival = event(&x, 1, Some(x0.id), Vec::new(), "rival");
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: author(&x),
                seq: 1
            }
        );
        // Y names X's voided event, and Y's next event names Y's first. Z names Y's second.
        let y0 = event(&y, 0, None, vec![x1.id], "message");
        let y1 = event(&y, 1, Some(y0.id), Vec::new(), "message");
        let z0 = event(&z, 0, None, vec![y1.id], "message");
        ingest_all(&mut store, &[y0.clone(), y1.clone(), z0.clone()]);
        assert_eq!(applied_ids(&store, &author(&x)), vec![x0.id]);
        assert_eq!(applied_ids(&store, &author(&y)), vec![y0.id, y1.id]);
        assert_eq!(applied_ids(&store, &author(&z)), vec![z0.id]);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_conflict_with_an_unmatched_backlink_is_detected_in_either_order() {
        let signer = key(25);
        let who = author(&signer);
        let x0 = event(&signer, 0, None, Vec::new(), "message");
        let x1 = event(&signer, 1, Some(x0.id), Vec::new(), "message");
        let stray = event(
            &signer,
            1,
            Some(Hash::digest(b"not the head")),
            Vec::new(),
            "stray",
        );

        let (_first_dir, mut first) = open();
        ingest_all(&mut first, &[x0.clone(), x1.clone()]);
        assert_eq!(
            ingest(&mut first, &stray),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );

        let (_second_dir, mut second) = open();
        ingest_all(&mut second, std::slice::from_ref(&x0));
        ingest(&mut second, &stray);
        assert_eq!(
            ingest(&mut second, &x1),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );

        assert_eq!(state_of(&second, &who), state_of(&first, &who));
        first.check_invariants().unwrap();
        second.check_invariants().unwrap();
    }

    #[test]
    fn test_a_conflict_held_on_a_missing_dependency_is_detected_in_either_order() {
        let signer = key(26);
        let who = author(&signer);
        let x0 = event(&signer, 0, None, Vec::new(), "message");
        let missing = Hash::digest(b"an event that is never delivered");
        let held = event(&signer, 1, Some(x0.id), vec![missing], "message");
        let rival = event(&signer, 1, Some(x0.id), Vec::new(), "rival");

        let (_first_dir, mut first) = open();
        ingest_all(&mut first, std::slice::from_ref(&x0));
        assert_eq!(ingest(&mut first, &held), Ingest::Waiting { id: held.id });
        assert_eq!(
            ingest(&mut first, &rival),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );

        let (_second_dir, mut second) = open();
        ingest_all(&mut second, &[x0.clone(), rival.clone()]);
        assert_eq!(
            ingest(&mut second, &held),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );

        assert_eq!(state_of(&second, &who), state_of(&first, &who));
        first.check_invariants().unwrap();
        second.check_invariants().unwrap();
    }

    #[test]
    fn test_two_events_ahead_of_the_chain_at_one_position_are_a_fork_in_either_order() {
        let signer = key(27);
        let who = author(&signer);
        let x0 = event(&signer, 0, None, Vec::new(), "message");
        let x1 = event(&signer, 1, Some(x0.id), Vec::new(), "message");
        let x2 = event(&signer, 2, Some(x1.id), Vec::new(), "message");
        let stray = event(
            &signer,
            2,
            Some(Hash::digest(b"never delivered")),
            Vec::new(),
            "stray",
        );

        let (_first_dir, mut first) = open();
        assert_eq!(ingest(&mut first, &x2), Ingest::Waiting { id: x2.id });
        assert_eq!(
            ingest(&mut first, &stray),
            Ingest::Fork {
                author: who,
                seq: 2
            }
        );
        ingest_all(&mut first, &[x0.clone(), x1.clone()]);

        let (_second_dir, mut second) = open();
        ingest_all(&mut second, &[x0.clone(), x1.clone(), x2.clone()]);
        assert_eq!(
            ingest(&mut second, &stray),
            Ingest::Fork {
                author: who,
                seq: 2
            }
        );

        assert_eq!(state_of(&second, &who), state_of(&first, &who));
        assert_eq!(applied_ids(&first, &who), vec![x0.id, x1.id]);
        first.check_invariants().unwrap();
        second.check_invariants().unwrap();
    }

    #[test]
    fn test_an_event_ahead_of_its_chain_whose_backlink_is_applied_elsewhere_is_held() {
        let (signer, other) = (key(28), key(29));
        let other0 = event(&other, 0, None, Vec::new(), "message");
        let stray = event(&signer, 2, Some(other0.id), Vec::new(), "message");
        let (other0_bytes, stray_bytes) = (other0.bytes.clone(), stray.bytes.clone());
        let who = author(&signer);
        let (sent, received) = std::sync::mpsc::channel();
        // The ingest runs on its own thread, so a store that spins fails the test
        // instead of hanging it.
        std::thread::spawn(move || {
            let (_dir, mut store) = open();
            let first = store.ingest(&other0_bytes, 0).unwrap();
            let second = store.ingest(&stray_bytes, 0).unwrap();
            let stored = store.event(&who, 2).unwrap().is_some();
            let _ = sent.send((first, second, stored));
        });
        let (first, second, stored) = received
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("ingest did not return: the event made the store spin");
        assert_eq!(
            first,
            Ingest::Accepted {
                id: other0.id,
                released: vec![],
            }
        );
        assert_eq!(second, Ingest::Waiting { id: stray.id });
        assert!(!stored, "a held event is not stored");
    }

    #[test]
    fn test_the_fork_proof_holds_the_two_lowest_ids_whatever_the_order() {
        let signer = key(30);
        let who = author(&signer);
        let x0 = event(&signer, 0, None, Vec::new(), "message");
        let x1 = event(&signer, 1, Some(x0.id), Vec::new(), "message");
        // Two rivals below the original's ID, so the proof must leave the original out.
        let below: Vec<Event> = (0..16)
            .map(|n| event(&signer, 1, Some(x0.id), Vec::new(), &format!("rival {n}")))
            .filter(|rival| rival.id.as_bytes() < x1.id.as_bytes())
            .collect();
        assert!(
            below.len() >= 2,
            "the fixture needs two rivals below the original"
        );
        let (rival_a, rival_b) = (below[0].clone(), below[1].clone());
        let lowest_two = sorted(&rival_a.id, &rival_b.id);

        let orders = [
            vec![x0.clone(), x1.clone(), rival_a.clone(), rival_b.clone()],
            vec![x0.clone(), rival_a.clone(), rival_b.clone(), x1.clone()],
            vec![x0, rival_b, x1, rival_a],
        ];
        let mut states = Vec::new();
        for order in &orders {
            let (_dir, mut store) = open();
            for event in order {
                store.ingest(&event.bytes, 0).unwrap();
            }
            let proof = store
                .fork_proof(&who)
                .unwrap()
                .expect("a fork proof is stored");
            assert_eq!(
                [proof.first.id, proof.second.id],
                lowest_two,
                "the proof holds the two lowest IDs at the fork point"
            );
            store.check_invariants().unwrap();
            states.push(state_of(&store, &who));
        }
        assert!(
            states.windows(2).all(|pair| pair[0] == pair[1]),
            "the orders reach different states: {states:?}"
        );
    }

    #[test]
    fn test_a_waiting_event_is_held_across_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(31);
        let events = chain_of(&signer, 2);
        {
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            assert_eq!(
                ingest(&mut store, &events[1]),
                Ingest::Waiting { id: events[1].id }
            );
        }
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert_eq!(
            store.waiting_len(),
            1,
            "the waiting event is still held after the restart"
        );
        assert_eq!(
            ingest(&mut store, &events[0]),
            Ingest::Accepted {
                id: events[0].id,
                released: vec![events[1].id],
            }
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_restart_keeps_the_order_in_which_waiters_are_released() {
        let dir = tempfile::tempdir().unwrap();
        let root0 = event(&key(48), 0, None, Vec::new(), "message");
        // Eight authors each hold one event that waits for `root0`. The rows are keyed by hash,
        // so only the arrival number keeps them in this order across a restart.
        let waiters: Vec<Event> = (0..8)
            .map(|n| event(&key(50 + n), 0, None, vec![root0.id], "message"))
            .collect();
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            for waiter in &waiters {
                assert_eq!(
                    ingest(&mut store, waiter),
                    Ingest::Waiting { id: waiter.id }
                );
            }
        }
        let store = reopen(&dir, WaitingLimits::default(), 0);
        let mut store = store;
        assert_eq!(
            ingest(&mut store, &root0),
            Ingest::Accepted {
                id: root0.id,
                released: waiters.iter().map(|waiter| waiter.id).collect(),
            }
        );
    }

    #[test]
    fn test_a_fork_against_a_waiting_event_is_seen_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(32);
        let who = author(&signer);
        let events = chain_of(&signer, 2);
        {
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
            assert_eq!(
                ingest(&mut store, &events[1]),
                Ingest::Waiting { id: events[1].id }
            );
        }
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_an_expired_waiting_event_is_not_a_rival() {
        let (_dir, mut store) = open_with(WaitingLimits::new(256, 1_000));
        let signer = key(33);
        let events = chain_of(&signer, 2);
        assert_eq!(
            store.ingest(&events[1].bytes, 0).unwrap(),
            Ingest::Waiting { id: events[1].id }
        );
        // The waiting event is due at 1_000, so it has expired before the rival arrives.
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        assert_eq!(
            store.ingest(&rival.bytes, 1_000).unwrap(),
            Ingest::Waiting { id: rival.id }
        );
        assert_eq!(store.waiting_len(), 1, "only the rival is held");
    }

    #[test]
    fn test_a_released_event_that_waits_again_keeps_its_first_arrival_time() {
        let (_dir, mut store) = open();
        let signer = key(49);
        let events = chain_of(&signer, 3);
        // Ahead of its chain, and its backlink is the second event. It waits for that event.
        let stray = event(&signer, 5, Some(events[1].id), Vec::new(), "stray");
        assert_eq!(
            store.ingest(&stray.bytes, 0).unwrap(),
            Ingest::Waiting { id: stray.id }
        );
        assert_eq!(
            store.ingest(&events[0].bytes, 1).unwrap(),
            Ingest::Accepted {
                id: events[0].id,
                released: vec![],
            }
        );
        // The second event releases the stray. Its backlink is applied at an earlier position, so
        // it can never apply, and it is parked again: held for good, and waiting again.
        assert_eq!(
            store.ingest(&events[1].bytes, 2).unwrap(),
            Ingest::Accepted {
                id: events[1].id,
                released: vec![],
            }
        );
        assert!(
            store.is_waiting(&stray.id),
            "the released event waits again"
        );
        // It arrived at 0, so it is due at WEEK_MS. Counting from its second wait it would be due
        // at 2 + WEEK_MS.
        assert_eq!(store.expire_waiting(WEEK_MS).unwrap(), 1);
        assert_eq!(store.waiting_len(), 0);
        store.check_invariants().unwrap();
    }

    /// Opens the store in `dir` again, with `limits`, at clock `now`.
    fn reopen(dir: &tempfile::TempDir, limits: WaitingLimits, now: u64) -> EventStore {
        EventStore::open(dir.path(), limits, now).unwrap()
    }

    #[test]
    fn test_a_release_survives_a_restart_as_one_change() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(34);
        let who = author(&signer);
        let events = chain_of(&signer, 2);
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            assert_eq!(
                ingest(&mut store, &events[1]),
                Ingest::Waiting { id: events[1].id }
            );
            assert_eq!(
                ingest(&mut store, &events[0]),
                Ingest::Accepted {
                    id: events[0].id,
                    released: vec![events[1].id],
                }
            );
        }
        let store = reopen(&dir, WaitingLimits::default(), 0);
        assert!(
            !store.is_waiting(&events[1].id),
            "the released event applies"
        );
        assert_eq!(store.chain(&who).unwrap().unwrap().next_seq, 2);
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_waiting_event_past_its_age_is_dropped_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let limits = WaitingLimits::new(256, 1_000);
        let signer = key(35);
        let events = chain_of(&signer, 2);
        {
            let mut store = reopen(&dir, limits, 0);
            assert_eq!(
                store.ingest(&events[1].bytes, 0).unwrap(),
                Ingest::Waiting { id: events[1].id }
            );
            store
                .write(|txn| {
                    txn.open_table(DEVICE_OPS)?.insert(
                        events[1].id.as_bytes().as_slice(),
                        b"legacy device op".as_slice(),
                    )?;
                    Ok(())
                })
                .unwrap();
        }
        // Not due yet: the event has waited 999 ms.
        let store = reopen(&dir, limits, 999);
        assert!(store.is_waiting(&events[1].id));
        drop(store);
        // Due at 1_000 ms, so the open drops it and its row.
        let store = reopen(&dir, limits, 1_000);
        assert_eq!(store.waiting_len(), 0);
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        let txn = store.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(events[1].id.as_bytes().as_slice())
                .unwrap()
                .is_none(),
            "reload expiry removes the matching device-op row"
        );
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, limits, 1_000);
        assert_eq!(store.waiting_len(), 0, "a dropped event stays dropped");
    }

    #[test]
    fn test_an_expiry_made_by_expire_waiting_persists() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(36);
        let events = chain_of(&signer, 2);
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            store.ingest(&events[1].bytes, 0).unwrap();
            assert_eq!(store.expire_waiting(WEEK_MS).unwrap(), 1);
        }
        let store = reopen(&dir, WaitingLimits::default(), 0);
        assert_eq!(store.waiting_len(), 0);
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
    }

    /// #2690, at the mirror itself: a release whose `arrived` expires another
    /// held event must delete that event's row in the releasing transaction --
    /// not leave it for a later, unrelated expire to count, or for a restart
    /// to drop silently. Driven through the mirror directly, because the
    /// ingest path's own expire-first composition would mask a mirror that
    /// forgot the flush.
    #[test]
    fn test_a_mirror_release_flushes_the_events_it_expires() {
        let signer = key(39);
        let events = chain_of(&signer, 3);
        let (_dir, mut store) = open();
        // events[2] is held at 0, waiting for events[1]. It is due at WEEK_MS.
        store
            .transact(0, |m| {
                m.hold(events[2].clone(), vec![events[1].id], false, 0)?;
                Ok(((), true))
            })
            .unwrap();
        // events[1] is held just before the cap, waiting for events[0]: fresh.
        store
            .transact(WEEK_MS - 1_000, |m| {
                m.hold(
                    events[1].clone(),
                    vec![events[0].id],
                    false,
                    WEEK_MS - 1_000,
                )?;
                Ok(((), true))
            })
            .unwrap();
        // Releasing events[0] at the cap releases events[1]; inside that
        // release, events[2] reaches the age cap and expires.
        let released = store
            .transact(WEEK_MS, |m| {
                let released = m.release(&events[0].id, WEEK_MS)?;
                Ok((released, true))
            })
            .unwrap();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].id, events[1].id);
        // The released event's row stays until its caller decides it; the
        // expired event's row is gone in the same transaction, and nothing
        // remains for a later expire to count.
        let rows = store.waiting_ids().unwrap();
        assert!(rows.contains(&events[1].id), "rows after release: {rows:?}");
        assert!(
            !rows.contains(&events[2].id),
            "the expired event's row survived the release: {rows:?}"
        );
        // Decide the released event the way its caller would, so the store
        // is back at a transaction boundary it accepts; then nothing remains
        // for a later expire to count.
        store
            .transact(WEEK_MS, |m| {
                m.drop_row(&events[1].id)?;
                Ok(((), true))
            })
            .unwrap();
        assert_eq!(store.expire_waiting(WEEK_MS).unwrap(), 0);
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        store.check_invariants().unwrap();
    }

    /// #2690: a release whose `arrived` expires another held event must delete
    /// that event's row in the releasing transaction -- not leave it for a
    /// later, unrelated expire to count, or for a restart to drop silently.
    #[test]
    fn test_a_release_flushes_the_events_it_expires() {
        let signer = key(38);
        let events = chain_of(&signer, 3);
        let (_dir, mut store) = open();
        // events[2] is held at 0, waiting for events[1]. It is due at WEEK_MS.
        assert_eq!(
            ingest(&mut store, &events[2]),
            Ingest::Waiting { id: events[2].id }
        );
        // events[1] is held just before the cap, waiting for events[0]: fresh.
        assert_eq!(
            store.ingest(&events[1].bytes, WEEK_MS - 1_000).unwrap(),
            Ingest::Waiting { id: events[1].id }
        );
        // events[0] arrives at the cap and is accepted, releasing events[1].
        // Inside that release, events[2] reaches the age cap and expires.
        assert_eq!(
            store.ingest(&events[0].bytes, WEEK_MS).unwrap(),
            Ingest::Accepted {
                id: events[0].id,
                released: vec![events[1].id],
            }
        );
        // The expiry belonged to the releasing call: nothing remains for a
        // later expire to count, the pool holds nothing, and no row for
        // events[2] (or any waiting row) survives.
        assert_eq!(store.expire_waiting(WEEK_MS).unwrap(), 0);
        assert_eq!(store.waiting_len(), 0);
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_refused_waiting_event_leaves_no_row() {
        let dir = tempfile::tempdir().unwrap();
        let limits = WaitingLimits::new(1, WEEK_MS);
        let signer = key(37);
        let events = chain_of(&signer, 3);
        {
            let mut store = reopen(&dir, limits, 0);
            assert_eq!(
                ingest(&mut store, &events[1]),
                Ingest::Waiting { id: events[1].id }
            );
            assert_eq!(
                ingest(&mut store, &events[2]),
                Ingest::Refused(Refusal::WaitingFull)
            );
        }
        let store = reopen(&dir, limits, 0);
        assert_eq!(store.waiting_ids().unwrap(), vec![events[1].id]);
        assert!(!store.is_waiting(&events[2].id));
    }

    /// The action keys in the actions table, read straight from the db.
    fn action_keys(store: &EventStore) -> Vec<Vec<u8>> {
        let txn = store.db.begin_read().unwrap();
        txn.open_table(ACTIONS)
            .unwrap()
            .iter()
            .unwrap()
            .map(|row| row.unwrap().0.value().to_vec())
            .collect()
    }

    #[test]
    fn test_a_waiting_full_refusal_persists_no_action_even_when_the_call_expires() {
        // #2916 probe, as a regression: per-author cap 1, max age 1s.
        // B's seq-1 event is held at t=0 (due at t=1000); A's seq-2 event is
        // held at t=500, putting A at cap. A's seq-3 group event must wait
        // behind the held seq-2, so the pool refuses it WaitingFull. Run the
        // refusal twice: once with nothing due (control), and once at t=1000
        // where the same call expires B's event and so commits.
        let create = GroupAction::Create {
            initial_members: vec![(individual(&key(52)), p2panda_auth::Access::manage())],
        };
        for now in [500, 1_000] {
            let dir = tempfile::tempdir().unwrap();
            let limits = WaitingLimits::new(1, 1_000);
            let b_events = chain_of(&key(51), 2);
            let a_events = chain_of(&key(52), 4);
            let refused_id = a_events[3].id;
            {
                let mut store = reopen(&dir, limits, 0);
                assert_eq!(
                    store.ingest(&b_events[1].bytes, 0).unwrap(),
                    Ingest::Waiting { id: b_events[1].id }
                );
                assert_eq!(
                    store.ingest(&a_events[2].bytes, 500).unwrap(),
                    Ingest::Waiting { id: a_events[2].id }
                );
                assert_eq!(
                    store
                        .ingest_with_action(&a_events[3].bytes, Some(&create), now)
                        .unwrap(),
                    Ingest::Refused(Refusal::WaitingFull)
                );
                assert!(!store.is_waiting(&refused_id));
            }
            // After reopening, the refused event left no action row behind,
            // whichever way its call ended.
            let store = reopen(&dir, limits, 0);
            assert!(
                !store.is_waiting(&refused_id),
                "the refused event is not waiting at t={now}"
            );
            assert_eq!(
                action_keys(&store),
                Vec::<Vec<u8>>::new(),
                "no actions row persists for the refused event at t={now}"
            );
        }
    }

    #[test]
    fn test_a_held_group_event_keeps_its_action() {
        // The other half of the #2916 contract: an event the pool does hold
        // keeps its action, so a later release reads it back.
        let dir = tempfile::tempdir().unwrap();
        let limits = WaitingLimits::new(2, WEEK_MS);
        let a_events = chain_of(&key(52), 4);
        let create = GroupAction::Create {
            initial_members: vec![(individual(&key(52)), p2panda_auth::Access::manage())],
        };
        {
            let mut store = reopen(&dir, limits, 0);
            assert_eq!(
                store.ingest(&a_events[2].bytes, 0).unwrap(),
                Ingest::Waiting { id: a_events[2].id }
            );
            assert_eq!(
                store
                    .ingest_with_action(&a_events[3].bytes, Some(&create), 0)
                    .unwrap(),
                Ingest::Waiting { id: a_events[3].id }
            );
        }
        let store = reopen(&dir, limits, 0);
        assert_eq!(
            action_keys(&store),
            vec![a_events[3].id.as_bytes().to_vec()],
            "the held event's action survives a reopen"
        );
    }

    #[test]
    fn test_a_smaller_cap_on_reopen_drops_the_later_arrivals() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(38);
        let who = author(&signer);
        let events = chain_of(&signer, 4);
        {
            let mut store = reopen(&dir, WaitingLimits::new(3, WEEK_MS), 0);
            for event in &events[1..] {
                assert_eq!(ingest(&mut store, event), Ingest::Waiting { id: event.id });
            }
            assert_eq!(store.waiting_count(&who), 3);
        }
        // With a cap of two, the first two arrivals are kept, and the third row goes.
        let store = reopen(&dir, WaitingLimits::new(2, WEEK_MS), 0);
        assert_eq!(store.waiting_count(&who), 2);
        assert!(store.is_waiting(&events[1].id));
        assert!(store.is_waiting(&events[2].id));
        assert!(!store.is_waiting(&events[3].id));
        assert_eq!(store.waiting_ids().unwrap().len(), 2);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_smaller_total_on_reopen_drops_the_excess_and_still_opens() {
        // Three authors each hold one waiting event under the default total.
        // Reopening under a total of two must not brick the store: the excess
        // row is dropped, the store opens, and the drop is durable.
        let dir = tempfile::tempdir().unwrap();
        let mut ids = Vec::new();
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            for n in 41..=43 {
                let signer = key(n);
                let events = chain_of(&signer, 2);
                assert_eq!(
                    ingest(&mut store, &events[1]),
                    Ingest::Waiting { id: events[1].id }
                );
                ids.push(events[1].id);
            }
            assert_eq!(store.waiting_ids().unwrap().len(), 3);
        }
        let limits = WaitingLimits::default().with_total(2);
        {
            let store = reopen(&dir, limits, 0);
            assert_eq!(store.waiting_ids().unwrap().len(), 2);
            assert_eq!(ids.iter().filter(|id| store.is_waiting(id)).count(), 2);
            store.check_invariants().unwrap();
        }
        let store = reopen(&dir, limits, 0);
        assert_eq!(store.waiting_ids().unwrap().len(), 2);
    }

    #[test]
    fn test_a_parked_event_is_held_across_a_restart_and_still_sees_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let signer = key(39);
        let who = author(&signer);
        let events = chain_of(&signer, 1);
        let stray = event(
            &signer,
            1,
            Some(Hash::digest(b"not the head")),
            Vec::new(),
            "stray",
        );
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            ingest_all(&mut store, &events);
            assert_eq!(ingest(&mut store, &stray), Ingest::Waiting { id: stray.id });
        }
        let mut store = reopen(&dir, WaitingLimits::default(), 0);
        assert!(
            store.is_waiting(&stray.id),
            "the parked event is still held"
        );
        let rival = event(&signer, 1, Some(events[0].id), Vec::new(), "rival");
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_an_event_released_into_a_frozen_chain_leaves_no_row() {
        let dir = tempfile::tempdir().unwrap();
        let (x, y) = (key(40), key(41));
        let x_events = chain_of(&x, 2);
        let y0 = event(&y, 0, None, Vec::new(), "message");
        let waits = event(&x, 2, Some(x_events[1].id), vec![y0.id], "message");
        let rival = event(&x, 1, Some(x_events[0].id), Vec::new(), "rival");
        {
            let mut store = reopen(&dir, WaitingLimits::default(), 0);
            ingest_all(&mut store, &x_events);
            assert_eq!(ingest(&mut store, &waits), Ingest::Waiting { id: waits.id });
            assert!(matches!(
                ingest(&mut store, &rival),
                Ingest::Fork { seq: 1, .. }
            ));
        }
        let mut store = reopen(&dir, WaitingLimits::default(), 0);
        assert!(
            store.is_waiting(&waits.id),
            "the event waits across the restart"
        );
        // Its dependency arrives, so it is released. Its chain is frozen at 1, so it is
        // kept as voided evidence rather than refused: its waiting row goes, and the
        // event itself is stored, unapplied.
        assert_eq!(
            ingest(&mut store, &y0),
            Ingest::Accepted {
                id: y0.id,
                released: vec![],
            }
        );
        assert!(!store.is_waiting(&waits.id));
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        assert_eq!(store.event(&author(&x), 2).unwrap(), Some(waits.clone()));
        assert_eq!(
            store.chain(&author(&x)).unwrap(),
            Some(Chain {
                next_seq: 1,
                head: Some(x_events[0].id),
                frozen: true,
            })
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_rival_refused_by_the_cap_is_seen_only_when_sent_again() {
        // The known limit in the module docs. The author's one slot holds `filler`, so the rival
        // is refused and not held. When the original arrives, nothing conflicts with it.
        let (_dir, mut store) = open_with(WaitingLimits::new(1, WEEK_MS));
        let signer = key(45);
        let who = author(&signer);
        let missing = Hash::digest(b"an event that is never delivered");
        let original = event(&signer, 1, Some(missing), Vec::new(), "message");
        let rival = event(&signer, 1, Some(missing), Vec::new(), "rival");
        let filler = event(&signer, 2, Some(missing), Vec::new(), "filler");
        assert_eq!(
            ingest(&mut store, &filler),
            Ingest::Waiting { id: filler.id }
        );
        assert_eq!(
            ingest(&mut store, &rival),
            Ingest::Refused(Refusal::WaitingFull)
        );
        // At WEEK_MS the filler is due, so the slot is free for the original.
        assert_eq!(
            store.ingest(&original.bytes, WEEK_MS).unwrap(),
            Ingest::Waiting { id: original.id }
        );
        assert!(
            store.fork_proof(&who).unwrap().is_none(),
            "the refused rival is not held, so no conflict is seen"
        );
        // Sent again, the rival finds the original, which is held.
        assert_eq!(
            store.ingest(&rival.bytes, WEEK_MS).unwrap(),
            Ingest::Fork {
                author: who,
                seq: 1
            }
        );
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_held_event_that_a_fork_makes_a_proof_header_stays_held() {
        let (_dir, mut store) = open();
        let signer = key(50);
        let who = author(&signer);
        let missing = Hash::digest(b"an event that is never delivered");
        // Seq 1 waits for a backlink that never arrives, and its rival at seq 1 forks it.
        let held = event(&signer, 1, Some(missing), Vec::new(), "message");
        let rival = event(&signer, 1, Some(missing), Vec::new(), "rival");
        assert_eq!(ingest(&mut store, &held), Ingest::Waiting { id: held.id });
        assert!(matches!(
            ingest(&mut store, &rival),
            Ingest::Fork { seq: 1, .. }
        ));
        let proof = store.fork_proof(&who).unwrap().expect("a proof is stored");
        assert_eq!(
            [proof.first.id, proof.second.id],
            sorted(&held.id, &rival.id)
        );
        // A proof header never applies, so it stays held for good. It is neither stored nor held
        // if the fork drops it.
        assert!(store.is_waiting(&held.id), "a held proof header stays held");
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_hold_of_a_released_key_is_held_again_release_only_contract() {
        // #3911 originally pinned this path the other way: a hold of a key
        // the pool had arrived was skipped, because the store's release
        // recorded every key in the pool's arrived set. #1730 removed that
        // recording (release-only store path, PR #3752): the set grew by
        // one entry per event ever applied. Duplicate and replay
        // recognition for an already-applied event lives in the store's
        // applied table, above this Mirror — so at the Mirror level a
        // hold after a release is a fresh hold, and its row is the hold's
        // own. (#3911's restore guards still refuse keys the pool's
        // standalone insert/park protocol recorded as arrived; the store
        // path no longer records any.)
        let (_dir, mut store) = open();
        let signer = key(60);
        let events = chain_of(&signer, 2);
        store
            .transact(0, |m| {
                let held = m.hold(events[1].clone(), vec![events[0].id], false, 0)?;
                assert_eq!(held, waiting_rows::Hold::Held);
                let released = m.release(&events[1].id, 0)?;
                assert_eq!(released, [] as [id_store::chain::Event; 0]);
                Ok(((), true))
            })
            .unwrap();

        // A durable row for the key exists again (written directly, the
        // way a stale row would appear). The fresh hold takes ownership
        // of it: exactly one row survives, and it is the hold's.
        let stale = Row {
            id: events[1].id,
            author: author(&signer),
            seq: 1,
            arrived_at: 0,
            arrival: 0,
            deps: vec![events[0].id],
            bytes: events[1].bytes.clone(),
        };
        store
            .write(|txn| {
                let mut txn = txn;
                waiting_rows::put(&mut txn, &stale)
            })
            .unwrap();
        let again = store
            .transact(0, |m| {
                let again = m.hold(events[1].clone(), vec![events[0].id], false, 0)?;
                Ok((again, true))
            })
            .unwrap();
        assert_eq!(again, waiting_rows::Hold::Held);
        assert!(store.is_waiting(&events[1].id));
        assert_eq!(store.waiting_ids().unwrap().len(), 1);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_proof_header_parked_for_good_survives_a_reopen() {
        // #3911, design #4000 phase 3a: a held event that a fork turns into a
        // proof header stays parked through the explicit held-for-good route,
        // even though the header is marked arrived -- and the park survives a
        // reopen with its first arrival time, its proof, and its conflicts.
        let (dir, mut store) = open();
        let signer = key(61);
        let who = author(&signer);
        let missing = Hash::digest(b"an event that is never delivered");
        let held = event(&signer, 1, Some(missing), Vec::new(), "message");
        let rival = event(&signer, 1, Some(missing), Vec::new(), "rival");
        assert_eq!(ingest(&mut store, &held), Ingest::Waiting { id: held.id });
        assert!(matches!(
            ingest(&mut store, &rival),
            Ingest::Fork { seq: 1, .. }
        ));
        assert!(store.is_waiting(&held.id));
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        store.check_invariants().unwrap();
        assert!(
            store.is_waiting(&held.id),
            "the proof park survives a reopen"
        );
        let proof = store.fork_proof(&who).unwrap().expect("a proof is stored");
        assert_eq!(
            [proof.first.id, proof.second.id],
            sorted(&held.id, &rival.id)
        );
        drop(store);
        // The park keeps its first arrival time: due at WEEK_MS, not a reopen
        // later, and gone once it is due.
        let store = reopen(&dir, WaitingLimits::default(), WEEK_MS - 1);
        assert!(store.is_waiting(&held.id));
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), WEEK_MS);
        assert!(!store.is_waiting(&held.id));
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_row_for_an_already_stored_event_is_dropped_on_open() {
        // #3911: a waiting row whose event is already stored is stale --
        // restoring it would hold an already-decided event again. The reopen
        // drops the row in the same transaction and opens cleanly.
        let (dir, mut store) = open();
        let signer = key(62);
        let events = chain_of(&signer, 2);
        ingest_all(&mut store, &events);
        let stale = Row {
            id: events[0].id,
            author: author(&signer),
            seq: 0,
            arrived_at: 0,
            arrival: 0,
            deps: vec![Hash::digest(b"a dependency that never arrives")],
            bytes: events[0].bytes.clone(),
        };
        store
            .write(|txn| {
                let mut txn = txn;
                waiting_rows::put(&mut txn, &stale)
            })
            .unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        assert!(!store.is_waiting(&events[0].id));
        assert_eq!(store.waiting_ids().unwrap(), [] as [p2panda_core::Hash; 0]);
        store.check_invariants().unwrap();
    }

    #[test]
    fn test_a_write_whose_rebuild_fails_makes_the_store_refuse_calls() {
        let (_dir, mut store) = open_with(WaitingLimits::new(256, 1_000));
        let signer = key(47);
        let events = chain_of(&signer, 2);
        store.ingest(&events[1].bytes, 0).unwrap();
        // The row no longer decodes. The expiry that drops it fails, and so does the rebuild.
        store
            .write(|txn| {
                let mut rows = txn.open_table(crate::event_store::WAITING)?;
                rows.insert(events[1].id.as_bytes().as_slice(), b"garbage".as_slice())?;
                Ok(())
            })
            .unwrap();
        assert!(matches!(
            store.expire_waiting(1_000),
            Err(StoreError::Corrupt(_))
        ));
        assert!(matches!(
            store.expire_waiting(1_000),
            Err(StoreError::Unusable)
        ));
        assert!(matches!(
            store.ingest(&events[0].bytes, 1_000),
            Err(StoreError::Unusable)
        ));
    }

    #[test]
    fn test_invariants_refuse_a_waiting_event_whose_dependency_is_present() {
        let (_dir, mut store) = open();
        let (x, y) = (key(42), key(43));
        let x0 = event(&x, 0, None, Vec::new(), "message");
        ingest_all(&mut store, std::slice::from_ref(&x0));
        // The pool and the row both hold an event that waits for x0, which is already applied.
        let waits = event(&y, 0, None, vec![x0.id], "message");
        let row = Row {
            id: waits.id,
            author: author(&y),
            seq: 0,
            arrived_at: 0,
            arrival: 0,
            deps: vec![x0.id],
            bytes: waits.bytes.clone(),
        };
        store
            .waiting
            .restore(author(&y), waits.id, [x0.id], waits, 0)
            .unwrap();
        store
            .write(|txn| {
                let mut txn = txn;
                waiting_rows::put(&mut txn, &row)
            })
            .unwrap();
        let err = store.check_invariants().unwrap_err();
        assert!(err.to_string().contains("present"), "{err}");
    }

    #[test]
    fn test_an_event_ahead_of_a_voided_backlink_is_parked_and_survives_a_restart() {
        let (signer, other) = (key(32), key(33));
        let b0 = event(&other, 0, None, Vec::new(), "message");
        let b1 = event(&other, 1, Some(b0.id), Vec::new(), "message");
        let b1_rival = event(
            &other,
            1,
            Some(Hash::digest(b"not the head")),
            Vec::new(),
            "stray",
        );
        // The fork voids `b1`: it stays stored and present, and it is never applied again.
        let a1 = event(&signer, 1, Some(b1.id), Vec::new(), "message");
        let (dir, mut store) = open();
        ingest_all(&mut store, &[b0, b1]);
        assert_eq!(
            ingest(&mut store, &b1_rival),
            Ingest::Fork {
                author: author(&other),
                seq: 1
            }
        );
        // `a1` can never apply, so it is parked. It must not wait for `b1`, which is present.
        assert_eq!(ingest(&mut store, &a1), Ingest::Waiting { id: a1.id });
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        store.check_invariants().unwrap();
        assert!(store.is_waiting(&a1.id));
    }

    #[test]
    fn test_an_event_ahead_of_a_fork_proof_header_is_parked_and_survives_a_restart() {
        let (signer, other) = (key(34), key(35));
        let b0 = event(&other, 0, None, Vec::new(), "message");
        let b0_rival = event(&other, 0, None, Vec::new(), "rival");
        // `b0` is a fork proof header once `b0_rival` arrives. It is present and never applied.
        let a1 = event(&signer, 1, Some(b0.id), Vec::new(), "message");
        let (dir, mut store) = open();
        ingest_all(&mut store, std::slice::from_ref(&b0));
        assert_eq!(
            ingest(&mut store, &b0_rival),
            Ingest::Fork {
                author: author(&other),
                seq: 0
            }
        );
        assert_eq!(ingest(&mut store, &a1), Ingest::Waiting { id: a1.id });
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        store.check_invariants().unwrap();
        assert!(store.is_waiting(&a1.id));
    }

    /// A fork at a lower sequence number adds its own proof and keeps the one above. The header
    /// that a stored event names stays present, so the event stays valid, and the lower proof
    /// freezes the chain.
    #[test]
    fn test_a_lower_fork_keeps_the_proof_header_an_event_names() {
        let (dir, mut store) = open();
        let (a, c) = (key(20), key(22));
        let a0 = event(&a, 0, None, Vec::new(), "message");
        let a1 = event(&a, 1, Some(a0.id), Vec::new(), "message");
        let a1_rival = event(&a, 1, Some(a0.id), Vec::new(), "rival");
        let a0_rival = event(&a, 0, None, Vec::new(), "rival");
        let names_a1 = event(&c, 0, None, vec![a1.id], "message");
        for e in [&names_a1, &a1, &a1_rival, &a0] {
            ingest(&mut store, e);
        }
        assert_eq!(
            ingest(&mut store, &a0_rival),
            Ingest::Fork {
                author: author(&a),
                seq: 0
            }
        );
        let proof = store.fork_proof(&author(&a)).unwrap().unwrap();
        assert_eq!(proof.seq, 0);
        assert!(applied_ids(&store, &author(&c)).contains(&names_a1.id));
        assert_eq!(ingest(&mut store, &a1), Ingest::Duplicate { id: a1.id });
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        store.check_invariants().unwrap();
        assert_eq!(store.fork_proof(&author(&a)).unwrap().unwrap().seq, 0);
        assert!(applied_ids(&store, &author(&c)).contains(&names_a1.id));
    }

    /// A fork at a point replaces that point's proof, and the header the new proof drops stays
    /// present and in the resolution. An event that names the dropped header stays valid.
    #[test]
    fn test_a_header_dropped_from_its_point_stays_present_and_named() {
        let (dir, mut store) = open();
        let (a, c) = (key(20), key(22));
        let a0 = event(&a, 0, None, Vec::new(), "message");
        let a1 = event(&a, 1, Some(a0.id), Vec::new(), "message");
        let a1_rival = event(&a, 1, Some(a0.id), Vec::new(), "rival");
        // The proof keeps the two lowest IDs at sequence 1. The higher of the first two is the
        // header a lower-ID third event drops, so that is the one an event names.
        let dropped = if a1.id < a1_rival.id {
            a1_rival.clone()
        } else {
            a1.clone()
        };
        let third = (0..4096)
            .map(|i| event(&a, 1, Some(a0.id), Vec::new(), &format!("third {i}")))
            .find(|e| e.id < dropped.id)
            .expect("a third event with a lower ID");
        let names = event(&c, 0, None, vec![dropped.id], "message");
        // The fork proof is held while `a0` is absent, so no header is stored.
        for e in [&a1, &a1_rival, &names] {
            ingest(&mut store, e);
        }
        assert_eq!(
            ingest(&mut store, &third),
            Ingest::Fork {
                author: author(&a),
                seq: 1
            }
        );
        let proof = store.fork_proof(&author(&a)).unwrap().unwrap();
        assert!(![proof.first.id, proof.second.id].contains(&dropped.id));
        assert_eq!(
            ingest(&mut store, &dropped),
            Ingest::Duplicate { id: dropped.id }
        );
        ingest(&mut store, &a0);
        assert!(applied_ids(&store, &author(&c)).contains(&names.id));
        store.check_invariants().unwrap();
        drop(store);
        let store = reopen(&dir, WaitingLimits::default(), 0);
        store.check_invariants().unwrap();
        assert!(applied_ids(&store, &author(&c)).contains(&names.id));
    }

    /// `SplitMix64`, as the property tests under `tests/` use it. A scenario is a function of its
    /// seed.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            (z ^ (z >> 31)) % n
        }
    }

    /// Three authors' chains with forks at random positions, duplicates, and an arrival order
    /// shuffled from `seed`. Their `after` hashes name the anchor chain, of `key(23)`, which has no
    /// fork. A fourth author's events name any event generated before them, rivals included, so an
    /// `after` hash can name a fork proof header, and a later fork at a lower point can supersede it.
    pub(in crate::event_store) fn scenario(seed: u64) -> Vec<Event> {
        let mut rng = Rng(seed);
        let mut all: Vec<Event> = Vec::new();
        let anchor_key = key(23);
        let mut anchor: Vec<Event> = Vec::new();
        for seq in 0..=(rng.below(3) as SeqNum) {
            let backlink = anchor.last().map(|event| event.id);
            anchor.push(event(&anchor_key, seq, backlink, Vec::new(), "message"));
        }
        all.extend(anchor.iter().cloned());
        let mut chains: Vec<Vec<Event>> = Vec::new();
        for n in 0..3u8 {
            let who = key(20 + n);
            let mut chain: Vec<Event> = Vec::new();
            for seq in 0..=(rng.below(3) as SeqNum) {
                let backlink = chain.last().map(|event| event.id);
                let after = if rng.below(3) == 0 {
                    let named = rng.below(anchor.len() as u64) as usize;
                    vec![anchor[named].id]
                } else {
                    Vec::new()
                };
                let signed = event(&who, seq, backlink, after, "message");
                all.push(signed.clone());
                chain.push(signed);
            }
            chains.push(chain);
        }
        for _ in 0..rng.below(3) {
            let who = rng.below(3) as usize;
            let chain = &chains[who];
            let seq = rng.below(chain.len() as u64) as SeqNum;
            let backlink = seq.checked_sub(1).map(|prev| chain[prev as usize].id);
            let rival = event(&key(20 + who as u8), seq, backlink, Vec::new(), "rival");
            all.push(rival);
        }
        let fourth = key(24);
        let mut fourth_events: Vec<Event> = Vec::new();
        for seq in 0..=(rng.below(3) as SeqNum) {
            let backlink = fourth_events.last().map(|event| event.id);
            let target = rng.below(all.len() as u64) as usize;
            let signed = event(&fourth, seq, backlink, vec![all[target].id], "message");
            all.push(signed.clone());
            fourth_events.push(signed);
        }
        for _ in 0..rng.below(3) {
            let copy = all[rng.below(all.len() as u64) as usize].clone();
            all.push(copy);
        }
        for i in (1..all.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            all.swap(i, j);
        }
        all
    }

    /// Everything a caller can read from a store: the rows, the waiting events, the sync set, and
    /// each author's chain and fork proof.
    fn observed(store: &EventStore, authors: &[AuthorKey]) -> impl PartialEq + std::fmt::Debug {
        let per_author: Vec<(Option<Chain>, Option<ForkProof>)> = authors
            .iter()
            .map(|who| (store.chain(who).unwrap(), store.fork_proof(who).unwrap()))
            .collect();
        (
            rows(store),
            store.waiting_ids().unwrap(),
            store.sync_entries().unwrap(),
            per_author,
        )
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]

        /// The batch path decides each page as per-event ingest decides its events, and it leaves
        /// the same state, for random arrival orders, forks, duplicates, `after` hashes, and page
        /// sizes.
        #[test]
        fn test_a_batch_decides_and_stores_what_per_event_ingest_does(
            seed in proptest::prelude::any::<u64>(),
            pages in proptest::prelude::any::<u64>(),
        ) {
            let arrivals = scenario(seed);
            let authors = [key(20), key(21), key(22), key(23), key(24)].map(|k| author(&k));
            let (_da, mut one) = open();
            let per_event: Vec<Ingest> = arrivals.iter().map(|e| ingest(&mut one, e)).collect();

            let (_db, mut paged) = open();
            let mut rng = Rng(pages);
            let mut rest = arrivals;
            let mut batched = Vec::new();
            while !rest.is_empty() {
                let take = (1 + rng.below(6) as usize).min(rest.len());
                let page: Vec<Event> = rest.drain(..take).collect();
                batched.extend(paged.ingest_events(page, 0).unwrap());
            }

            proptest::prop_assert_eq!(&batched, &per_event);
            proptest::prop_assert_eq!(observed(&paged, &authors), observed(&one, &authors));
            proptest::prop_assert!(paged.check_invariants().is_ok());
        }
    }
}
