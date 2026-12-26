//! Anti-entropy gossip of journal maintenance records (slice of
//! `IDEA-0686`, #27653).
//!
//! A journal's history is shaped by four signed maintenance records:
//! witness handover checkpoints, prefix prune tombstones, writer key
//! fences and fork resolutions. A peer that misses one can mis-verify
//! the journal, so every peer that follows a journal must end up with
//! all of them. This module is the transport-free core of that
//! exchange, to be carried over `/id-sync/1`:
//!
//! - [`GossipRecord`] gives every record one tagged wire form and a
//!   content [`RecordId`].
//! - [`GossipLog`] keeps what a peer holds per journal. A record it
//!   already holds is recognised from its id alone, before any decode or
//!   signature check, so a repeated offer costs one hash.
//! - [`GossipLog::summary`] lets two peers find out in one small message
//!   whether they agree on a journal, and [`GossipLog::reconcile`] turns
//!   the other side's id list into what to send and what to ask for.
//!
//! Whether a record verifies against the journal's policy needs the
//! journal itself, so [`GossipLog::admit`] takes that check from the
//! caller and only enforces shape, size and per-journal caps.

use std::collections::BTreeMap;

use thiserror::Error;

use super::journal::JournalId;
use super::journal_handover::{HandoverError, PrefixPruneTombstone, WitnessHandoverCheckpoint};
use super::journal_reconcile::{JournalForkResolution, ReconcileError, WriterKeyFence};

const RECORD_ID_CONTEXT: &str = "id/graph/journal-gossip/record/v1";
const SUMMARY_CONTEXT: &str = "id/graph/journal-gossip/summary/v1";

/// The kind of a gossiped record, which is also its wire tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GossipKind {
    /// A [`WitnessHandoverCheckpoint`].
    Handover = 1,
    /// A [`PrefixPruneTombstone`].
    Prune = 2,
    /// A [`WriterKeyFence`].
    Fence = 3,
    /// A [`JournalForkResolution`].
    Resolution = 4,
}

impl GossipKind {
    const fn tag(self) -> u8 {
        self as u8
    }

    const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            1 => Some(Self::Handover),
            2 => Some(Self::Prune),
            3 => Some(Self::Fence),
            4 => Some(Self::Resolution),
            _ => None,
        }
    }
}

/// One journal maintenance record as it travels between peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GossipRecord {
    /// A witness set rotation.
    Handover(Box<WitnessHandoverCheckpoint>),
    /// A verified prune of the journal's prefix.
    Prune(Box<PrefixPruneTombstone>),
    /// A revoked equivocating writer key.
    Fence(WriterKeyFence),
    /// A resolved fork.
    Resolution(Box<JournalForkResolution>),
}

/// Why a record could not be encoded, decoded or admitted.
#[derive(Debug, Error)]
pub enum GossipError {
    /// The bytes were empty.
    #[error("empty gossip record")]
    Empty,
    /// The wire tag names no known record kind.
    #[error("unknown gossip record kind {0}")]
    UnknownKind(u8),
    /// The record is larger than the log accepts.
    #[error("gossip record of {size} bytes exceeds the {limit} byte limit")]
    TooLarge {
        /// The record's size.
        size: usize,
        /// The log's limit.
        limit: usize,
    },
    /// A handover or prune record failed to encode or decode.
    #[error(transparent)]
    Handover(#[from] HandoverError),
    /// A fence or resolution record failed to encode or decode.
    #[error(transparent)]
    Reconcile(#[from] ReconcileError),
}

/// The content id of a record's wire form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordId(pub [u8; 32]);

impl RecordId {
    /// The id of the wire bytes `wire`.
    #[must_use]
    pub fn of(wire: &[u8]) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(RECORD_ID_CONTEXT);
        hasher.update(wire);
        Self(*hasher.finalize().as_bytes())
    }
}

impl GossipRecord {
    /// The record's kind.
    #[must_use]
    pub const fn kind(&self) -> GossipKind {
        match self {
            Self::Handover(_) => GossipKind::Handover,
            Self::Prune(_) => GossipKind::Prune,
            Self::Fence(_) => GossipKind::Fence,
            Self::Resolution(_) => GossipKind::Resolution,
        }
    }

    /// The journal the record belongs to.
    #[must_use]
    pub const fn journal_id(&self) -> JournalId {
        match self {
            Self::Handover(record) => record.payload.journal_id,
            Self::Prune(record) => record.payload.journal_id,
            Self::Fence(record) => record.journal_id,
            Self::Resolution(record) => record.payload.journal_id,
        }
    }

    /// The wire form: the kind's tag, then the record's canonical CBOR.
    ///
    /// # Errors
    ///
    /// Returns the record's own error when it does not validate.
    pub fn encode(&self) -> Result<Vec<u8>, GossipError> {
        let body = match self {
            Self::Handover(record) => record.to_canonical_cbor()?,
            Self::Prune(record) => record.to_canonical_cbor()?,
            Self::Fence(record) => record.to_canonical_cbor()?,
            Self::Resolution(record) => record.to_canonical_cbor()?,
        };
        let mut wire = Vec::with_capacity(body.len() + 1);
        wire.push(self.kind().tag());
        wire.extend_from_slice(&body);
        Ok(wire)
    }

    /// Strictly decodes a wire form made by [`Self::encode`].
    ///
    /// # Errors
    ///
    /// Returns [`GossipError::Empty`] or [`GossipError::UnknownKind`] for
    /// a bad tag, and the record's own error for a bad body.
    pub fn decode(wire: &[u8]) -> Result<Self, GossipError> {
        let (&tag, body) = wire.split_first().ok_or(GossipError::Empty)?;
        Ok(
            match GossipKind::from_tag(tag).ok_or(GossipError::UnknownKind(tag))? {
                GossipKind::Handover => {
                    Self::Handover(Box::new(WitnessHandoverCheckpoint::decode_canonical(body)?))
                }
                GossipKind::Prune => {
                    Self::Prune(Box::new(PrefixPruneTombstone::decode_canonical(body)?))
                }
                GossipKind::Fence => Self::Fence(WriterKeyFence::decode_canonical(body)?),
                GossipKind::Resolution => {
                    Self::Resolution(Box::new(JournalForkResolution::decode_canonical(body)?))
                }
            },
        )
    }
}

/// Caps on what a [`GossipLog`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GossipLimits {
    /// The most records kept for one journal.
    pub max_per_journal: usize,
    /// The largest wire form accepted.
    pub max_record_bytes: usize,
}

impl Default for GossipLimits {
    fn default() -> Self {
        Self {
            max_per_journal: 4_096,
            max_record_bytes: 256 * 1024,
        }
    }
}

/// What [`GossipLog::admit`] did with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admitted {
    /// The record is new and now held.
    New(RecordId),
    /// The record was already held; nothing was decoded.
    Duplicate(RecordId),
    /// The caller's check refused the record.
    Refused(RecordId),
    /// The record's journal is at its cap.
    Full(RecordId),
}

/// How two peers agree on one journal: equal summaries mean equal sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GossipSummary {
    /// How many records are held.
    pub count: u64,
    /// A digest of every held id, in order.
    pub digest: [u8; 32],
}

/// What one side of an exchange should do after seeing the other's ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exchange {
    /// Wire forms the other side lacks.
    pub send: Vec<Vec<u8>>,
    /// Ids the other side holds and this side lacks.
    pub want: Vec<RecordId>,
}

#[derive(Debug, Clone)]
struct Held {
    kind: GossipKind,
    wire: Vec<u8>,
}

/// The maintenance records a peer holds, by journal.
#[derive(Debug, Clone, Default)]
pub struct GossipLog {
    limits: GossipLimits,
    journals: BTreeMap<[u8; 32], BTreeMap<RecordId, Held>>,
    index: BTreeMap<RecordId, [u8; 32]>,
}

const fn journal_key(journal: &JournalId) -> [u8; 32] {
    *journal.content_id().digest()
}

impl GossipLog {
    /// An empty log under `limits`.
    #[must_use]
    pub const fn new(limits: GossipLimits) -> Self {
        Self {
            limits,
            journals: BTreeMap::new(),
            index: BTreeMap::new(),
        }
    }

    /// How many records the log holds in all.
    #[must_use]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Whether the log holds no record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Whether the log holds `id`.
    #[must_use]
    pub fn contains(&self, id: RecordId) -> bool {
        self.index.contains_key(&id)
    }

    /// The wire form held under `id`.
    #[must_use]
    pub fn get(&self, id: RecordId) -> Option<&[u8]> {
        let journal = self.index.get(&id)?;
        self.journals
            .get(journal)?
            .get(&id)
            .map(|held| held.wire.as_slice())
    }

    /// Offers the wire form `wire` to the log. A held id is answered as a
    /// duplicate without decoding. Otherwise the record is decoded, put
    /// to `accept` (the journal policy check), and kept if its journal
    /// has room.
    ///
    /// # Errors
    ///
    /// Returns [`GossipError::TooLarge`] past the size limit, and the
    /// decode error for malformed bytes.
    pub fn admit(
        &mut self,
        wire: &[u8],
        accept: impl FnOnce(&GossipRecord) -> bool,
    ) -> Result<Admitted, GossipError> {
        if wire.len() > self.limits.max_record_bytes {
            return Err(GossipError::TooLarge {
                size: wire.len(),
                limit: self.limits.max_record_bytes,
            });
        }
        let id = RecordId::of(wire);
        if self.index.contains_key(&id) {
            return Ok(Admitted::Duplicate(id));
        }
        let record = GossipRecord::decode(wire)?;
        if !accept(&record) {
            return Ok(Admitted::Refused(id));
        }
        let journal = journal_key(&record.journal_id());
        let held = self.journals.entry(journal).or_default();
        if held.len() >= self.limits.max_per_journal {
            return Ok(Admitted::Full(id));
        }
        held.insert(
            id,
            Held {
                kind: record.kind(),
                wire: wire.to_vec(),
            },
        );
        self.index.insert(id, journal);
        Ok(Admitted::New(id))
    }

    /// Adds a record this peer made or already verified.
    ///
    /// # Errors
    ///
    /// As [`Self::admit`], plus the record's own encode error.
    pub fn publish(&mut self, record: &GossipRecord) -> Result<Admitted, GossipError> {
        self.admit(&record.encode()?, |_| true)
    }

    /// The ids held for `journal`, in order.
    #[must_use]
    pub fn ids(&self, journal: &JournalId) -> Vec<RecordId> {
        self.journals
            .get(&journal_key(journal))
            .map(|held| held.keys().copied().collect())
            .unwrap_or_default()
    }

    /// The ids held for `journal` with their kinds, in id order.
    #[must_use]
    pub fn kinds(&self, journal: &JournalId) -> Vec<(RecordId, GossipKind)> {
        self.journals
            .get(&journal_key(journal))
            .map(|held| held.iter().map(|(id, held)| (*id, held.kind)).collect())
            .unwrap_or_default()
    }

    /// A summary of what is held for `journal`.
    #[must_use]
    pub fn summary(&self, journal: &JournalId) -> GossipSummary {
        let mut hasher = blake3::Hasher::new_derive_key(SUMMARY_CONTEXT);
        let mut count = 0_u64;
        if let Some(held) = self.journals.get(&journal_key(journal)) {
            for id in held.keys() {
                hasher.update(&id.0);
                count += 1;
            }
        }
        hasher.update(&count.to_le_bytes());
        GossipSummary {
            count,
            digest: *hasher.finalize().as_bytes(),
        }
    }

    /// Given the other side's ids for `journal`, the wire forms to send
    /// it and the ids to ask it for, each in id order.
    #[must_use]
    pub fn reconcile(&self, journal: &JournalId, remote: &[RecordId]) -> Exchange {
        let empty = BTreeMap::new();
        let held = self.journals.get(&journal_key(journal)).unwrap_or(&empty);
        let mut remote: Vec<RecordId> = remote.to_vec();
        remote.sort_unstable();
        remote.dedup();
        let send = held
            .iter()
            .filter(|(id, _)| remote.binary_search(id).is_err())
            .map(|(_, held)| held.wire.clone())
            .collect();
        let want = remote
            .into_iter()
            .filter(|id| !held.contains_key(id))
            .collect();
        Exchange { send, want }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use super::*;
    use crate::id_shape::{ContentId, HashProfile};
    use crate::signed_envelope::EnvelopeId;

    fn journal(n: u8) -> JournalId {
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
    }

    fn fence(journal_n: u8, writer: u8, seq: u64) -> GossipRecord {
        GossipRecord::Fence(WriterKeyFence {
            journal_id: journal(journal_n),
            scope_digest: [9; 32],
            fenced_writer_key: SigningKey::from_bytes(&[writer; 32])
                .verifying_key()
                .to_bytes(),
            fenced_after_seq: seq,
        })
    }

    #[test]
    fn a_record_round_trips_and_bad_wire_is_refused() {
        let record = fence(1, 1, 7);
        let wire = record.encode().unwrap();
        assert_eq!(wire[0], GossipKind::Fence.tag());
        assert_eq!(GossipRecord::decode(&wire).unwrap(), record);
        assert_eq!(record.journal_id(), journal(1));
        assert_eq!(RecordId::of(&wire), RecordId::of(&record.encode().unwrap()));
        assert!(matches!(GossipRecord::decode(&[]), Err(GossipError::Empty)));
        let mut bad = wire.clone();
        bad[0] = 9;
        assert!(matches!(
            GossipRecord::decode(&bad),
            Err(GossipError::UnknownKind(9))
        ));
        let mut truncated = wire;
        truncated.pop();
        assert!(matches!(
            GossipRecord::decode(&truncated),
            Err(GossipError::Reconcile(_))
        ));
    }

    #[test]
    fn two_peers_converge_and_a_repeat_is_not_decoded_again() {
        let mut a = GossipLog::new(GossipLimits::default());
        let mut b = GossipLog::new(GossipLimits::default());
        for seq in 1..=5 {
            a.publish(&fence(1, 1, seq)).unwrap();
        }
        for seq in 4..=8 {
            b.publish(&fence(1, 1, seq)).unwrap();
        }
        let j = journal(1);
        assert_ne!(a.summary(&j), b.summary(&j));
        let to_b = a.reconcile(&j, &b.ids(&j));
        assert_eq!(to_b.send.len(), 3);
        assert_eq!(to_b.want.len(), 3);
        for wire in &to_b.send {
            assert!(matches!(b.admit(wire, |_| true).unwrap(), Admitted::New(_)));
        }
        for id in to_b.want {
            let wire = b.get(id).unwrap().to_vec();
            assert!(matches!(
                a.admit(&wire, |_| true).unwrap(),
                Admitted::New(_)
            ));
        }
        assert_eq!(a.summary(&j), b.summary(&j));
        assert_eq!(a.summary(&j).count, 8);
        assert_eq!(a.reconcile(&j, &b.ids(&j)), Exchange::default());
        let wire = fence(1, 1, 1).encode().unwrap();
        let outcome = a.admit(&wire, |_| panic!("a held record is not checked again"));
        assert!(matches!(outcome.unwrap(), Admitted::Duplicate(_)));
        assert_eq!(a.kinds(&j).len(), 8);
        assert!(
            a.kinds(&j)
                .iter()
                .all(|(_, kind)| *kind == GossipKind::Fence)
        );
    }

    #[test]
    fn the_policy_check_size_limit_and_journal_cap_hold() {
        let mut log = GossipLog::new(GossipLimits {
            max_per_journal: 2,
            max_record_bytes: 1_024,
        });
        let refused = fence(1, 2, 1).encode().unwrap();
        assert!(matches!(
            log.admit(&refused, |_| false).unwrap(),
            Admitted::Refused(_)
        ));
        assert!(log.is_empty());
        assert!(matches!(
            log.publish(&fence(1, 1, 1)).unwrap(),
            Admitted::New(_)
        ));
        assert!(matches!(
            log.publish(&fence(1, 1, 2)).unwrap(),
            Admitted::New(_)
        ));
        assert!(matches!(
            log.publish(&fence(1, 1, 3)).unwrap(),
            Admitted::Full(_)
        ));
        assert!(matches!(
            log.publish(&fence(2, 1, 3)).unwrap(),
            Admitted::New(_)
        ));
        assert_eq!(log.len(), 3);
        let huge = vec![3_u8; 2_000];
        assert!(matches!(
            log.admit(&huge, |_| true),
            Err(GossipError::TooLarge {
                size: 2_000,
                limit: 1_024
            })
        ));
        assert_eq!(log.summary(&journal(3)).count, 0);
    }

    proptest! {
        #[test]
        fn any_two_subsets_converge_in_one_exchange(
            left in proptest::collection::btree_set(1_u64..40, 0..20),
            right in proptest::collection::btree_set(1_u64..40, 0..20),
        ) {
            let mut a = GossipLog::new(GossipLimits::default());
            let mut b = GossipLog::new(GossipLimits::default());
            for seq in &left {
                a.publish(&fence(1, 1, *seq)).unwrap();
            }
            for seq in &right {
                b.publish(&fence(1, 1, *seq)).unwrap();
            }
            let j = journal(1);
            let exchange = a.reconcile(&j, &b.ids(&j));
            for wire in &exchange.send {
                b.admit(wire, |_| true).unwrap();
            }
            for id in exchange.want {
                let wire = b.get(id).unwrap().to_vec();
                a.admit(&wire, |_| true).unwrap();
            }
            prop_assert_eq!(a.summary(&j), b.summary(&j));
            prop_assert_eq!(
                a.summary(&j).count,
                u64::try_from(left.union(&right).count()).unwrap()
            );
        }
    }
}
