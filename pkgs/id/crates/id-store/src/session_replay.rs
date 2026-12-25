//! Independent replay of a session's checkpoint chain (IDEA-0242, #22304).
//!
//! Ingest checks each `session.checkpoint` event against the one stored
//! before it ([`crate::session_checkpoint`] and the event store's segment
//! link check). This module answers the question a replayer, an auditor or
//! a transcript export asks afterwards, with no event store at all: given
//! the checkpoint events one holds for a session, in any order, do they
//! form one unbroken chain, and what does that chain say about the session?
//!
//! [`replay_session`] accepts the chain only when:
//!
//! - every checkpoint passes [`check_session_checkpoint`];
//! - every checkpoint carries the same signed-once [`SessionHeader`];
//! - every checkpoint is signed by the same key, the session's owner;
//! - the segment numbers run 0, 1, 2, … with no gap, and no segment has
//!   two different checkpoints (a fork: the owner signed two versions of
//!   one segment);
//! - each later checkpoint's `prev_checkpoint` is the event ID of the
//!   checkpoint of the segment before it;
//! - each segment starts no earlier than the segment before it ended, so
//!   the segments are ordered in time as they are in number.
//!
//! The answer is a [`SessionReplay`]: the session, its owner, how many
//! segments and frames the chain covers, its time span and its head. A
//! chain that holds is the signer's committed account of the segments it
//! covers; it does not show that the stream ended there (an uncheckpointed
//! tail is not visible) or what any participant saw (#2036 §5).
//!
//! The frames themselves are not replayed here: the protocol does not yet
//! fix how a segment's `root` is built from its frames, so recomputing a
//! root is left to the slice that defines it.

use std::collections::BTreeMap;

use p2panda_core::{Hash, VerifyingKey};

use crate::session_checkpoint::{
    CHECKPOINT_KIND, CheckpointError, SessionCheckpoint, SessionHeader, check_session_checkpoint,
};

/// One `session.checkpoint` event as the replayer holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointEvent {
    /// The event's ID, which the next segment's `prev_checkpoint` names.
    pub event_id: Hash,
    /// The key that signed the event.
    pub author: VerifyingKey,
    /// The checkpoint the event carries.
    pub checkpoint: SessionCheckpoint,
}

/// What an unbroken checkpoint chain says about its session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReplay {
    /// The session's signed-once header.
    pub header: SessionHeader,
    /// The key that signed every checkpoint.
    pub owner: VerifyingKey,
    /// How many segments the chain covers: segments `0..segments`.
    pub segments: u64,
    /// How many frames those segments hold together.
    pub frames: u64,
    /// When segment 0's first frame was sent (milliseconds since the Unix
    /// epoch).
    pub first_frame_ms: u64,
    /// When the last segment's last frame was sent.
    pub last_frame_ms: u64,
    /// The event ID of the last segment's checkpoint: where the next
    /// segment's checkpoint must link.
    pub head: Hash,
    /// The retained audit blobs the segments name, in segment order.
    pub audit_blobs: Vec<Hash>,
}

/// Why a set of checkpoint events is not one unbroken chain. Each names the
/// first problem found, by segment order.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    /// No checkpoints were given.
    #[error("no session checkpoints to replay")]
    Empty,
    /// A checkpoint fails the single-event checks.
    #[error("checkpoint {} is invalid: {error}", event_id.to_hex())]
    Invalid {
        /// The failing event.
        event_id: Hash,
        /// Why it failed.
        error: CheckpointError,
    },
    /// A checkpoint carries another session's header, or a changed one.
    #[error("checkpoint {} carries a different session header", event_id.to_hex())]
    HeaderChanged {
        /// The event whose header differs from segment 0's.
        event_id: Hash,
    },
    /// A checkpoint is signed by a different key than segment 0's.
    #[error("checkpoint {} is signed by a different key than the session owner", event_id.to_hex())]
    SignerChanged {
        /// The event signed by another key.
        event_id: Hash,
    },
    /// Two different checkpoints close the same segment.
    #[error("segment {segment_seq} has two checkpoints")]
    Fork {
        /// The segment with two checkpoints.
        segment_seq: u64,
        /// One of them.
        first: Hash,
        /// The other.
        second: Hash,
    },
    /// A segment is missing: the chain jumps from `expected` to `found`.
    #[error("segment {expected} is missing; the next checkpoint held is segment {found}")]
    Gap {
        /// The segment number that should come next.
        expected: u64,
        /// The segment number held instead.
        found: u64,
    },
    /// A checkpoint's `prev_checkpoint` is not the previous segment's
    /// checkpoint.
    #[error("checkpoint {} does not link to the previous segment's checkpoint", event_id.to_hex())]
    BrokenLink {
        /// The event with the wrong link.
        event_id: Hash,
    },
    /// A segment starts before the previous segment ended.
    #[error("checkpoint {} starts before the previous segment ended", event_id.to_hex())]
    OutOfOrder {
        /// The event whose segment overlaps the one before it.
        event_id: Hash,
    },
    /// The segments' frame counts add up past `u64::MAX`.
    #[error("the segments' frame counts overflow")]
    FrameCountOverflow,
}

/// Replays a session's checkpoint events, given in any order, as one
/// chain (see the module docs). The same event given twice counts once.
///
/// # Errors
///
/// The first [`ReplayError`] found, walking the segments in order.
pub fn replay_session(
    events: impl IntoIterator<Item = CheckpointEvent>,
) -> Result<SessionReplay, ReplayError> {
    let mut by_segment: BTreeMap<u64, CheckpointEvent> = BTreeMap::new();
    for event in events {
        check_session_checkpoint(CHECKPOINT_KIND, &event.checkpoint).map_err(|error| {
            ReplayError::Invalid {
                event_id: event.event_id,
                error,
            }
        })?;
        let seq = event.checkpoint.segment.segment_seq;
        match by_segment.get(&seq) {
            Some(held) if held == &event => {}
            Some(held) => {
                return Err(ReplayError::Fork {
                    segment_seq: seq,
                    first: held.event_id,
                    second: event.event_id,
                });
            }
            None => {
                by_segment.insert(seq, event);
            }
        }
    }

    let mut chain = by_segment.into_values();
    let first = chain.next().ok_or(ReplayError::Empty)?;
    if first.checkpoint.segment.segment_seq != 0 {
        return Err(ReplayError::Gap {
            expected: 0,
            found: first.checkpoint.segment.segment_seq,
        });
    }
    let mut replay = SessionReplay {
        header: first.checkpoint.header,
        owner: first.author,
        segments: 1,
        frames: first.checkpoint.segment.event_count,
        first_frame_ms: first.checkpoint.segment.start_ms,
        last_frame_ms: first.checkpoint.segment.end_ms,
        head: first.event_id,
        audit_blobs: first.checkpoint.segment.audit_blob.into_iter().collect(),
    };
    for event in chain {
        let segment = &event.checkpoint.segment;
        if event.checkpoint.header != replay.header {
            return Err(ReplayError::HeaderChanged {
                event_id: event.event_id,
            });
        }
        if event.author != replay.owner {
            return Err(ReplayError::SignerChanged {
                event_id: event.event_id,
            });
        }
        if segment.segment_seq != replay.segments {
            return Err(ReplayError::Gap {
                expected: replay.segments,
                found: segment.segment_seq,
            });
        }
        if segment.prev_checkpoint != Some(replay.head) {
            return Err(ReplayError::BrokenLink {
                event_id: event.event_id,
            });
        }
        if segment.start_ms < replay.last_frame_ms {
            return Err(ReplayError::OutOfOrder {
                event_id: event.event_id,
            });
        }
        replay.frames = replay
            .frames
            .checked_add(segment.event_count)
            .ok_or(ReplayError::FrameCountOverflow)?;
        replay.segments += 1;
        replay.last_frame_ms = segment.end_ms;
        replay.head = event.event_id;
        replay.audit_blobs.extend(segment.audit_blob);
    }
    Ok(replay)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use p2panda_core::SigningKey;

    use super::*;
    use crate::session_checkpoint::{MacScope, SegmentCheckpoint};

    fn key(n: u8) -> VerifyingKey {
        SigningKey::from_bytes(&[n; 32]).verifying_key()
    }

    fn header() -> SessionHeader {
        SessionHeader {
            session_id: Hash::digest(b"session"),
            purpose: "collab editing".to_owned(),
            participants: vec![key(1), key(2)],
            started_ms: 1_000,
            nonce: Hash::digest(b"nonce"),
            mac_key_commitment: Hash::digest(b"mac key"),
            mac_scope: MacScope::PerParticipant,
        }
    }

    fn id(seq: u64) -> Hash {
        Hash::digest(format!("checkpoint {seq}").as_bytes())
    }

    /// Segment `seq` of the session, 100 frames over 1 second each,
    /// linked to the checkpoint `id(seq - 1)`.
    fn segment(seq: u64) -> CheckpointEvent {
        CheckpointEvent {
            event_id: id(seq),
            author: key(1),
            checkpoint: SessionCheckpoint {
                header: header(),
                segment: SegmentCheckpoint {
                    segment_seq: seq,
                    prev_checkpoint: seq.checked_sub(1).map(id),
                    root: Hash::digest(format!("root {seq}").as_bytes()),
                    event_count: 100,
                    start_ms: 1_000 + seq * 1_000,
                    end_ms: 1_000 + seq * 1_000 + 900,
                    audit_blob: (seq == 1).then(|| Hash::digest(b"audit")),
                },
            },
        }
    }

    #[test]
    fn test_a_shuffled_chain_with_a_repeat_replays_in_order() {
        let events = vec![segment(2), segment(0), segment(1), segment(2)];
        let replay = replay_session(events).unwrap();
        assert_eq!(replay.header, header());
        assert_eq!(replay.owner, key(1));
        assert_eq!(replay.segments, 3);
        assert_eq!(replay.frames, 300);
        assert_eq!(replay.first_frame_ms, 1_000);
        assert_eq!(replay.last_frame_ms, 3_900);
        assert_eq!(replay.head, id(2));
        assert_eq!(replay.audit_blobs, vec![Hash::digest(b"audit")]);
    }

    #[test]
    fn test_nothing_to_replay_and_a_missing_first_segment_are_refused() {
        assert_eq!(replay_session(Vec::new()), Err(ReplayError::Empty));
        assert_eq!(
            replay_session(vec![segment(1), segment(2)]),
            Err(ReplayError::Gap {
                expected: 0,
                found: 1
            })
        );
    }

    #[test]
    fn test_a_gap_in_the_middle_is_named() {
        assert_eq!(
            replay_session(vec![segment(0), segment(1), segment(3)]),
            Err(ReplayError::Gap {
                expected: 2,
                found: 3
            })
        );
    }

    #[test]
    fn test_two_checkpoints_for_one_segment_are_a_fork() {
        let mut other = segment(1);
        other.event_id = Hash::digest(b"equivocation");
        other.checkpoint.segment.root = Hash::digest(b"another root");
        let err = replay_session(vec![segment(0), segment(1), other]).unwrap_err();
        assert!(matches!(err, ReplayError::Fork { segment_seq: 1, .. }));
    }

    #[test]
    fn test_a_link_to_anything_but_the_previous_checkpoint_is_broken() {
        let mut stray = segment(2);
        stray.checkpoint.segment.prev_checkpoint = Some(id(0));
        assert_eq!(
            replay_session(vec![segment(0), segment(1), stray]),
            Err(ReplayError::BrokenLink { event_id: id(2) })
        );
    }

    #[test]
    fn test_a_changed_header_or_signer_is_refused() {
        let mut moved = segment(1);
        moved.checkpoint.header.participants.push(key(3));
        assert_eq!(
            replay_session(vec![segment(0), moved]),
            Err(ReplayError::HeaderChanged { event_id: id(1) })
        );
        let mut foreign = segment(1);
        foreign.author = key(2);
        assert_eq!(
            replay_session(vec![segment(0), foreign]),
            Err(ReplayError::SignerChanged { event_id: id(1) })
        );
    }

    #[test]
    fn test_overlapping_segments_and_invalid_checkpoints_are_refused() {
        let mut early = segment(1);
        early.checkpoint.segment.start_ms = 1_500;
        assert_eq!(
            replay_session(vec![segment(0), early]),
            Err(ReplayError::OutOfOrder { event_id: id(1) })
        );
        let mut bad = segment(1);
        bad.checkpoint.segment.prev_checkpoint = None;
        assert!(matches!(
            replay_session(vec![segment(0), bad]),
            Err(ReplayError::Invalid { .. })
        ));
    }

    #[test]
    fn test_frame_counts_that_overflow_are_refused() {
        let mut big = segment(0);
        big.checkpoint.segment.event_count = u64::MAX;
        assert_eq!(
            replay_session(vec![big, segment(1)]),
            Err(ReplayError::FrameCountOverflow)
        );
    }
}
