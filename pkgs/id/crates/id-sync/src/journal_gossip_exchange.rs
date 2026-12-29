//! The peer exchange that carries journal maintenance records between
//! two peers (slice of `IDEA-0686`, #27653).
//!
//! [`id_core::graph::journal_gossip`] holds the records and decides what
//! each side lacks. This module is the conversation on top of it, with
//! no transport of its own, so `/id-sync/1` or any other stream can
//! carry its messages:
//!
//! 1. The opener sends [`GossipMessage::Summaries`] for every journal it
//!    follows.
//! 2. For each followed journal whose summary differs, the other side
//!    answers with its full id list ([`GossipMessage::Ids`]).
//! 3. The opener answers that with the records the other side lacks
//!    ([`GossipMessage::Records`]) and the ids it lacks itself
//!    ([`GossipMessage::Want`]).
//! 4. A `Want` is answered with `Records`.
//!
//! Two peers that follow the same journals agree after these four
//! steps, and peers that already agree exchange only the summaries.
//! Messages for a journal a peer does not follow are ignored, a record
//! filed under the wrong journal is rejected, and a bad record never
//! ends the exchange. Every message is postcard, capped at
//! [`MAX_MESSAGE_BYTES`] before parsing, and must re-encode to the same
//! bytes.

use std::collections::BTreeSet;

use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{Admitted, GossipLog, GossipRecord, RecordId};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The largest encoded message, checked before any parsing.
pub const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// The most ids one `Ids` or `Want` message may carry.
pub const MAX_IDS_PER_MESSAGE: usize = 4_096;

/// The most journals one `Summaries` message may carry.
pub const MAX_JOURNALS_PER_MESSAGE: usize = 1_024;

/// One journal's summary as it travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalSummary {
    /// The journal's genesis digest.
    pub journal: [u8; 32],
    /// How many records the sender holds for it.
    pub count: u64,
    /// The digest over the sender's held ids.
    pub digest: [u8; 32],
}

/// One message of the exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GossipMessage {
    /// The sender's summaries of the journals it follows.
    Summaries(Vec<JournalSummary>),
    /// Every id the sender holds for one journal.
    Ids {
        /// The journal's genesis digest.
        journal: [u8; 32],
        /// The held ids, in order.
        ids: Vec<[u8; 32]>,
    },
    /// Ids the sender lacks for one journal.
    Want {
        /// The journal's genesis digest.
        journal: [u8; 32],
        /// The wanted ids.
        ids: Vec<[u8; 32]>,
    },
    /// Wire forms of records for one journal.
    Records {
        /// The journal's genesis digest.
        journal: [u8; 32],
        /// The records' wire forms.
        records: Vec<Vec<u8>>,
    },
}

/// Why a message could not be encoded, decoded or handled.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExchangeError {
    /// The message is larger than [`MAX_MESSAGE_BYTES`].
    #[error("gossip message of {0} bytes exceeds the cap")]
    TooLarge(usize),
    /// The bytes are not one canonical message.
    #[error("malformed gossip message")]
    Malformed,
    /// The message lists more items than the exchange allows.
    #[error("gossip message lists {count} items, over the limit of {limit}")]
    TooMany {
        /// How many the message listed.
        count: usize,
        /// The limit.
        limit: usize,
    },
}

impl GossipMessage {
    /// The canonical postcard encoding.
    ///
    /// # Errors
    ///
    /// Returns [`ExchangeError::TooLarge`] past the cap.
    pub fn encode(&self) -> Result<Vec<u8>, ExchangeError> {
        let bytes = postcard::to_allocvec(self).map_err(|_error| ExchangeError::Malformed)?;
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(ExchangeError::TooLarge(bytes.len()));
        }
        Ok(bytes)
    }

    /// Decodes one message, refusing oversize, trailing or non-canonical
    /// bytes.
    ///
    /// # Errors
    ///
    /// Returns [`ExchangeError::TooLarge`] or [`ExchangeError::Malformed`].
    pub fn decode(bytes: &[u8]) -> Result<Self, ExchangeError> {
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(ExchangeError::TooLarge(bytes.len()));
        }
        let (message, rest) =
            postcard::take_from_bytes::<Self>(bytes).map_err(|_error| ExchangeError::Malformed)?;
        if !rest.is_empty() || message.encode()? != bytes {
            return Err(ExchangeError::Malformed);
        }
        Ok(message)
    }
}

/// What handling one message did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HandleReport {
    /// Messages to send back, in order.
    pub replies: Vec<GossipMessage>,
    /// Records newly held.
    pub admitted: usize,
    /// Records already held.
    pub duplicate: usize,
    /// Records refused by the policy check or a full journal.
    pub refused: usize,
    /// Records that failed to decode or named another journal.
    pub rejected: usize,
    /// Whether the message was about a journal this peer does not follow.
    pub ignored: bool,
}

/// One side of the exchange: the journals a peer follows.
#[derive(Debug, Clone, Default)]
pub struct GossipPeer {
    follows: BTreeSet<[u8; 32]>,
}

const fn key(journal: &JournalId) -> [u8; 32] {
    *journal.content_id().digest()
}

const fn journal_from(digest: [u8; 32]) -> JournalId {
    use id_core::id_shape::{ContentId, HashProfile};
    id_core::signed_envelope::EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    ))
}

const fn check_count(count: usize, limit: usize) -> Result<(), ExchangeError> {
    if count > limit {
        return Err(ExchangeError::TooMany { count, limit });
    }
    Ok(())
}

/// Splits `records` into `Records` messages that each fit the cap.
fn records_messages(journal: [u8; 32], records: Vec<Vec<u8>>) -> Vec<GossipMessage> {
    // Room for the tag, journal and length prefixes.
    let budget = MAX_MESSAGE_BYTES - 64;
    let mut messages = Vec::new();
    let mut batch = Vec::new();
    let mut size = 0;
    for record in records {
        let cost = record.len() + 10;
        if cost > budget {
            continue;
        }
        if size + cost > budget && !batch.is_empty() {
            messages.push(GossipMessage::Records {
                journal,
                records: std::mem::take(&mut batch),
            });
            size = 0;
        }
        size += cost;
        batch.push(record);
    }
    if !batch.is_empty() {
        messages.push(GossipMessage::Records {
            journal,
            records: batch,
        });
    }
    messages
}

impl GossipPeer {
    /// A peer that follows `journals`.
    pub fn new<'a>(journals: impl IntoIterator<Item = &'a JournalId>) -> Self {
        Self {
            follows: journals.into_iter().map(key).collect(),
        }
    }

    /// The journals this peer follows, in genesis-digest order.
    #[must_use]
    pub fn journals(&self) -> Vec<JournalId> {
        self.follows
            .iter()
            .map(|digest| journal_from(*digest))
            .collect()
    }

    /// Whether this peer follows `journal`.
    #[must_use]
    pub fn follows(&self, journal: &JournalId) -> bool {
        self.follows.contains(&key(journal))
    }

    /// The opening message: a summary of every followed journal.
    #[must_use]
    pub fn open(&self, log: &GossipLog) -> GossipMessage {
        GossipMessage::Summaries(
            self.follows
                .iter()
                .map(|digest| {
                    let summary = log.summary(&journal_from(*digest));
                    JournalSummary {
                        journal: *digest,
                        count: summary.count,
                        digest: summary.digest,
                    }
                })
                .collect(),
        )
    }

    /// Handles one message from the other side. `accept` is the journal
    /// policy check for each new record.
    ///
    /// # Errors
    ///
    /// Returns [`ExchangeError::TooMany`] for a message over its limits.
    /// A bad record is counted, never an error.
    pub fn handle(
        &self,
        log: &mut GossipLog,
        message: GossipMessage,
        accept: &mut dyn FnMut(&GossipRecord) -> bool,
    ) -> Result<HandleReport, ExchangeError> {
        let mut report = HandleReport::default();
        match message {
            GossipMessage::Summaries(summaries) => {
                check_count(summaries.len(), MAX_JOURNALS_PER_MESSAGE)?;
                for theirs in summaries {
                    if !self.follows.contains(&theirs.journal) {
                        continue;
                    }
                    let journal = journal_from(theirs.journal);
                    let ours = log.summary(&journal);
                    if ours.count != theirs.count || ours.digest != theirs.digest {
                        let ids: Vec<[u8; 32]> = log.ids(&journal).iter().map(|id| id.0).collect();
                        check_count(ids.len(), MAX_IDS_PER_MESSAGE)?;
                        report.replies.push(GossipMessage::Ids {
                            journal: theirs.journal,
                            ids,
                        });
                    }
                }
            }
            GossipMessage::Ids { journal, ids } => {
                check_count(ids.len(), MAX_IDS_PER_MESSAGE)?;
                if !self.follows.contains(&journal) {
                    report.ignored = true;
                    return Ok(report);
                }
                let remote: Vec<RecordId> = ids.into_iter().map(RecordId).collect();
                let exchange = log.reconcile(&journal_from(journal), &remote);
                report
                    .replies
                    .extend(records_messages(journal, exchange.send));
                if !exchange.want.is_empty() {
                    report.replies.push(GossipMessage::Want {
                        journal,
                        ids: exchange.want.into_iter().map(|id| id.0).collect(),
                    });
                }
            }
            GossipMessage::Want { journal, ids } => {
                check_count(ids.len(), MAX_IDS_PER_MESSAGE)?;
                if !self.follows.contains(&journal) {
                    report.ignored = true;
                    return Ok(report);
                }
                let held = log.ids(&journal_from(journal));
                let records = ids
                    .into_iter()
                    .map(RecordId)
                    .filter(|id| held.binary_search(id).is_ok())
                    .filter_map(|id| log.get(id).map(<[u8]>::to_vec))
                    .collect();
                report.replies.extend(records_messages(journal, records));
            }
            GossipMessage::Records { journal, records } => {
                if !self.follows.contains(&journal) {
                    report.ignored = true;
                    return Ok(report);
                }
                for wire in records {
                    let mut misfiled = false;
                    let outcome = log.admit(&wire, |record| {
                        if key(&record.journal_id()) != journal {
                            misfiled = true;
                            return false;
                        }
                        accept(record)
                    });
                    match outcome {
                        Ok(Admitted::Refused(_)) if misfiled => report.rejected += 1,
                        Ok(Admitted::New(_)) => report.admitted += 1,
                        Ok(Admitted::Duplicate(_)) => report.duplicate += 1,
                        Ok(Admitted::Refused(_) | Admitted::Full(_)) => report.refused += 1,
                        Err(_error) => report.rejected += 1,
                    }
                }
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;
    use id_core::graph::journal_gossip::GossipLimits;
    use id_core::graph::journal_reconcile::WriterKeyFence;

    use super::*;

    fn fence(journal: u8, seq: u64) -> GossipRecord {
        GossipRecord::Fence(WriterKeyFence {
            journal_id: journal_from([journal; 32]),
            scope_digest: [9; 32],
            fenced_writer_key: SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes(),
            fenced_after_seq: seq,
        })
    }

    fn log_with(records: &[(u8, u64)]) -> GossipLog {
        let mut log = GossipLog::new(GossipLimits::default());
        for (journal, seq) in records {
            log.publish(&fence(*journal, *seq)).unwrap();
        }
        log
    }

    /// Runs the exchange to quiet through encoded bytes and returns how
    /// many messages crossed the wire, with the summed reports.
    fn run(
        a: &mut GossipLog,
        pa: &GossipPeer,
        b: &mut GossipLog,
        pb: &GossipPeer,
    ) -> (usize, HandleReport) {
        let mut to_b = vec![pa.open(a).encode().unwrap()];
        let mut to_a: Vec<Vec<u8>> = Vec::new();
        let mut sent = 1;
        let mut total = HandleReport::default();
        for _ in 0..8 {
            if to_a.is_empty() && to_b.is_empty() {
                break;
            }
            for bytes in std::mem::take(&mut to_b) {
                let report = pb
                    .handle(b, GossipMessage::decode(&bytes).unwrap(), &mut |_| true)
                    .unwrap();
                for reply in &report.replies {
                    to_a.push(reply.encode().unwrap());
                    sent += 1;
                }
                total.admitted += report.admitted;
                total.rejected += report.rejected;
            }
            for bytes in std::mem::take(&mut to_a) {
                let report = pa
                    .handle(a, GossipMessage::decode(&bytes).unwrap(), &mut |_| true)
                    .unwrap();
                for reply in &report.replies {
                    to_b.push(reply.encode().unwrap());
                    sent += 1;
                }
                total.admitted += report.admitted;
                total.rejected += report.rejected;
            }
        }
        assert!(
            to_a.is_empty() && to_b.is_empty(),
            "the exchange went quiet"
        );
        (sent, total)
    }

    #[test]
    fn two_peers_converge_on_every_journal_they_both_follow() {
        let mut a = log_with(&[(1, 1), (1, 2), (1, 3), (2, 1)]);
        let mut b = log_with(&[(1, 3), (1, 4), (2, 2), (2, 3)]);
        let (one, two) = (journal_from([1; 32]), journal_from([2; 32]));
        let peer = GossipPeer::new([&one, &two]);
        let (sent, report) = run(&mut a, &peer, &mut b, &peer);
        assert_eq!(a.summary(&one), b.summary(&one));
        assert_eq!(a.summary(&two), b.summary(&two));
        assert_eq!(a.summary(&one).count, 4);
        assert_eq!(a.summary(&two).count, 3);
        assert_eq!(report.admitted, 6);
        assert_eq!(report.rejected, 0);
        // The summaries, two id lists, records and a want for each
        // journal, then the records each want asked for.
        assert_eq!(sent, 9);
        let (again, report) = run(&mut a, &peer, &mut b, &peer);
        assert_eq!(again, 1);
        assert_eq!(report.admitted, 0);
    }

    #[test]
    fn an_unfollowed_journal_stays_out_and_a_misfiled_record_is_rejected() {
        let mut a = log_with(&[(1, 1), (2, 1)]);
        let mut b = log_with(&[(1, 2)]);
        let (one, two) = (journal_from([1; 32]), journal_from([2; 32]));
        let pa = GossipPeer::new([&one, &two]);
        let pb = GossipPeer::new([&one]);
        assert!(pb.follows(&one) && !pb.follows(&two));
        run(&mut a, &pa, &mut b, &pb);
        assert_eq!(b.summary(&two).count, 0);
        assert_eq!(b.summary(&one).count, 2);
        let misfiled = GossipMessage::Records {
            journal: [1; 32],
            records: vec![fence(2, 9).encode().unwrap(), vec![3, 0, 1]],
        };
        let report = pb.handle(&mut b, misfiled, &mut |_| true).unwrap();
        assert_eq!(report.rejected, 2);
        assert_eq!(b.summary(&two).count, 0);
        let ignored = GossipMessage::Want {
            journal: [2; 32],
            ids: vec![[0; 32]],
        };
        let report = pb.handle(&mut b, ignored, &mut |_| true).unwrap();
        assert!(report.ignored && report.replies.is_empty());
        let refused = GossipMessage::Records {
            journal: [1; 32],
            records: vec![fence(1, 7).encode().unwrap()],
        };
        let report = pb.handle(&mut b, refused, &mut |_| false).unwrap();
        assert_eq!(report.refused, 1);
    }

    #[test]
    fn the_codec_is_canonical_and_bounded() {
        let message = GossipMessage::Ids {
            journal: [4; 32],
            ids: vec![[5; 32], [6; 32]],
        };
        let bytes = message.encode().unwrap();
        assert_eq!(GossipMessage::decode(&bytes).unwrap(), message);
        let mut trailing = bytes;
        trailing.push(0);
        assert_eq!(
            GossipMessage::decode(&trailing),
            Err(ExchangeError::Malformed)
        );
        assert_eq!(GossipMessage::decode(&[9]), Err(ExchangeError::Malformed));
        let huge = vec![0; MAX_MESSAGE_BYTES + 1];
        assert_eq!(
            GossipMessage::decode(&huge),
            Err(ExchangeError::TooLarge(MAX_MESSAGE_BYTES + 1))
        );
        let peer = GossipPeer::new([&journal_from([4; 32])]);
        let mut log = GossipLog::new(GossipLimits::default());
        let flood = GossipMessage::Want {
            journal: [4; 32],
            ids: vec![[0; 32]; MAX_IDS_PER_MESSAGE + 1],
        };
        assert_eq!(
            peer.handle(&mut log, flood, &mut |_| true),
            Err(ExchangeError::TooMany {
                count: MAX_IDS_PER_MESSAGE + 1,
                limit: MAX_IDS_PER_MESSAGE
            })
        );
    }

    #[test]
    fn large_record_sets_split_across_messages_under_the_cap() {
        let records: Vec<Vec<u8>> = (0..40_u8).map(|n| vec![n; 60_000]).collect();
        let messages = records_messages([1; 32], records);
        assert!(messages.len() >= 3);
        let mut seen = 0;
        for message in &messages {
            assert!(message.encode().unwrap().len() <= MAX_MESSAGE_BYTES);
            if let GossipMessage::Records { records, .. } = message {
                seen += records.len();
            }
        }
        assert_eq!(seen, 40);
    }
}
