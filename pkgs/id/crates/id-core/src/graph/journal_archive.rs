//! A self-contained journal maintenance archive and its offline verifier
//! (slice of `IDEA-0687`, #27653).
//!
//! A journal kept for years outlives the nodes, witness sets and keys
//! that wrote it. Its maintenance history can still be proven years later
//! from one file. A [`JournalArchive`] holds the journal's signed genesis
//! envelope and every maintenance record: witness handovers, prune
//! tombstones, writer fences and fork resolutions, in any order.
//! [`verify_archive`] needs nothing else. No store and no network are
//! involved.
//!
//! - It opens and verifies the genesis.
//! - It replays the rotations in epoch order through
//!   [`JournalGossipVerifier`], whatever order the archive lists them in.
//! - It checks each tombstone against its epoch's quorum, and each fence
//!   against the journal's scope.
//! - It reports what verified, what was rejected (with the record's
//!   position in the archive), and what could not be placed because an
//!   earlier rotation is missing.
//!
//! The file form is a fixed magic, then the genesis and each record as
//! length-prefixed canonical bytes. Every length is bounded before
//! anything is read, and trailing bytes are refused.

use thiserror::Error;

use super::journal::{JournalError, JournalId, open_genesis};
use super::journal_gossip::{GossipError, GossipKind, GossipRecord};
use super::journal_gossip_verify::{JournalGossipVerifier, Verdict};
use super::journal_handover::HandoverError;
use super::journal_reconcile::ForkResolutionPolicy;
use crate::hash_profile::ProfileDispatch;
use crate::signed_envelope::{Envelope, EnvelopeError};

/// The first bytes of every archive.
pub const JOURNAL_ARCHIVE_MAGIC: &[u8; 8] = b"IDJARC01";

/// The most records one archive may hold.
pub const MAX_ARCHIVE_RECORDS: usize = 65_536;

/// The largest single genesis or record in an archive.
pub const MAX_ARCHIVE_ITEM_BYTES: usize = 256 * 1024;

/// Why an archive could not be read or verified.
#[derive(Debug, Error)]
pub enum ArchiveError {
    /// The bytes do not start with [`JOURNAL_ARCHIVE_MAGIC`].
    #[error("not a journal archive")]
    BadMagic,
    /// The bytes end inside a length or an item.
    #[error("journal archive is truncated")]
    Truncated,
    /// Bytes follow the last record.
    #[error("journal archive has trailing bytes")]
    Trailing,
    /// An item or the record count is over its limit.
    #[error("journal archive item of {0} exceeds its limit")]
    TooLarge(usize),
    /// The genesis envelope is malformed.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The genesis does not verify.
    #[error(transparent)]
    Genesis(#[from] JournalError),
    /// The genesis cannot start a witness chain.
    #[error(transparent)]
    Handover(#[from] HandoverError),
    /// A record is malformed.
    #[error("record {index}: {error}")]
    Record {
        /// The record's position in the archive.
        index: usize,
        /// What was wrong with it.
        error: GossipError,
    },
}

/// A journal's genesis and maintenance records, ready to verify offline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalArchive {
    /// The journal's signed genesis envelope.
    pub genesis: Envelope,
    /// Every maintenance record, in any order.
    pub records: Vec<GossipRecord>,
}

fn put_item(out: &mut Vec<u8>, item: &[u8]) -> Result<(), ArchiveError> {
    if item.len() > MAX_ARCHIVE_ITEM_BYTES {
        return Err(ArchiveError::TooLarge(item.len()));
    }
    let len = u32::try_from(item.len()).map_err(|_error| ArchiveError::TooLarge(item.len()))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(item);
    Ok(())
}

fn take_u32(bytes: &mut &[u8]) -> Result<usize, ArchiveError> {
    let (head, rest) = bytes
        .split_first_chunk::<4>()
        .ok_or(ArchiveError::Truncated)?;
    *bytes = rest;
    usize::try_from(u32::from_be_bytes(*head)).map_err(|_error| ArchiveError::Truncated)
}

fn take_item<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], ArchiveError> {
    let len = take_u32(bytes)?;
    if len > MAX_ARCHIVE_ITEM_BYTES {
        return Err(ArchiveError::TooLarge(len));
    }
    if bytes.len() < len {
        return Err(ArchiveError::Truncated);
    }
    let (item, rest) = bytes.split_at(len);
    *bytes = rest;
    Ok(item)
}

impl JournalArchive {
    /// The archive's file form.
    ///
    /// # Errors
    ///
    /// Returns [`ArchiveError::TooLarge`] past a limit, and the record's
    /// own error when one does not encode.
    pub fn encode(&self) -> Result<Vec<u8>, ArchiveError> {
        if self.records.len() > MAX_ARCHIVE_RECORDS {
            return Err(ArchiveError::TooLarge(self.records.len()));
        }
        let mut out = JOURNAL_ARCHIVE_MAGIC.to_vec();
        put_item(&mut out, &self.genesis.canonical_bytes()?)?;
        let count = u32::try_from(self.records.len())
            .map_err(|_error| ArchiveError::TooLarge(self.records.len()))?;
        out.extend_from_slice(&count.to_be_bytes());
        for (index, record) in self.records.iter().enumerate() {
            let wire = record
                .encode()
                .map_err(|error| ArchiveError::Record { index, error })?;
            put_item(&mut out, &wire)?;
        }
        Ok(out)
    }

    /// Strictly decodes an archive's file form. Decoding checks
    /// structure only; [`verify_archive`] checks the signatures.
    ///
    /// # Errors
    ///
    /// Returns the [`ArchiveError`] that names the first problem.
    pub fn decode(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let mut rest = bytes
            .strip_prefix(JOURNAL_ARCHIVE_MAGIC.as_slice())
            .ok_or(ArchiveError::BadMagic)?;
        let genesis = Envelope::decode(take_item(&mut rest)?)?;
        let count = take_u32(&mut rest)?;
        if count > MAX_ARCHIVE_RECORDS {
            return Err(ArchiveError::TooLarge(count));
        }
        let mut records = Vec::with_capacity(count.min(1_024));
        for index in 0..count {
            let wire = take_item(&mut rest)?;
            records.push(
                GossipRecord::decode(wire)
                    .map_err(|error| ArchiveError::Record { index, error })?,
            );
        }
        if !rest.is_empty() {
            return Err(ArchiveError::Trailing);
        }
        Ok(Self { genesis, records })
    }
}

/// What an offline verification found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveReport {
    /// The journal the archive is for.
    pub journal_id: JournalId,
    /// The witness epoch the verified rotations reach.
    pub active_epoch: u64,
    /// Witness handovers that verified.
    pub rotations: usize,
    /// Prune tombstones that verified.
    pub prunes: usize,
    /// The furthest pruned sequence a verified tombstone certifies.
    pub pruned_through_seq: Option<u64>,
    /// Writer fences that verified.
    pub fences: usize,
    /// Fork resolutions that verified.
    pub resolutions: usize,
    /// Records that failed, by their position in the archive, with why.
    pub rejected: Vec<(usize, String)>,
    /// Records that could not be placed because an earlier rotation is
    /// missing from the archive.
    pub unplaced: usize,
}

impl ArchiveReport {
    /// Whether every record in the archive verified.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.rejected.is_empty() && self.unplaced == 0
    }

    fn count(&mut self, record: &GossipRecord) {
        match record {
            GossipRecord::Handover(_) => self.rotations += 1,
            GossipRecord::Prune(tombstone) => {
                self.prunes += 1;
                let seq = tombstone.payload.pruned_through_seq;
                self.pruned_through_seq =
                    Some(self.pruned_through_seq.map_or(seq, |at| at.max(seq)));
            }
            GossipRecord::Fence(_) => self.fences += 1,
            GossipRecord::Resolution(_) => self.resolutions += 1,
        }
    }
}

/// The order records are replayed in: rotations by epoch, then
/// tombstones by epoch, then fences, then resolutions.
fn replay_key(record: &GossipRecord) -> (GossipKind, u64) {
    let epoch = match record {
        GossipRecord::Handover(handover) => handover.payload.from_epoch,
        GossipRecord::Prune(tombstone) => tombstone.payload.witness_epoch,
        GossipRecord::Fence(fence) => fence.fenced_after_seq,
        GossipRecord::Resolution(resolution) => resolution.payload.common_ancestor_seq,
    };
    (record.kind(), epoch)
}

/// Verifies `archive` with nothing but its own contents. Resolutions
/// verify only when `resolution_policy` is given.
///
/// # Errors
///
/// Returns [`ArchiveError`] when the genesis does not verify. A bad
/// record is reported in [`ArchiveReport::rejected`] instead.
pub fn verify_archive(
    archive: &JournalArchive,
    resolution_policy: Option<ForkResolutionPolicy>,
) -> Result<ArchiveReport, ArchiveError> {
    let genesis = open_genesis(archive.genesis.clone(), &ProfileDispatch::default())?;
    let journal_id = genesis.id;
    let mut verifier = JournalGossipVerifier::new(genesis)?;
    if let Some(policy) = resolution_policy {
        verifier = verifier.with_resolution_policy(policy);
    }
    let mut order: Vec<usize> = (0..archive.records.len()).collect();
    order.sort_by_key(|index| replay_key(&archive.records[*index]));
    let mut report = ArchiveReport {
        journal_id,
        active_epoch: 0,
        rotations: 0,
        prunes: 0,
        pruned_through_seq: None,
        fences: 0,
        resolutions: 0,
        rejected: Vec::new(),
        unplaced: 0,
    };
    for index in order {
        let record = &archive.records[index];
        match verifier.check(record) {
            Verdict::Accept => report.count(record),
            Verdict::Wait => {}
            Verdict::Reject(why) => report.rejected.push((index, why)),
        }
        for promoted in verifier.take_promoted() {
            report.count(&promoted);
        }
    }
    report.unplaced = verifier.waiting();
    report.active_epoch = verifier.chain().active_epoch;
    report.rejected.sort();
    Ok(report)
}
