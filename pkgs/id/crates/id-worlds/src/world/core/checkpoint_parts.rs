//! Checkpoint part splitting and reassembly for world snapshots.
//!
//! A checkpoint whose encoded fields exceed the journal part limit is
//! written as a sequence of parts; this module splits a snapshot into
//! parts on write and accumulates parts back into the whole on restore.
//! Extracted from `core.rs` for the production-line guard (#5358).

use super::super::*;

use anyhow::{Context, Result, ensure};

/// Which variable-size checkpoint field a sequence of parts carries.
#[derive(Clone, Copy)]
pub(super) enum CheckpointEventPartKind {
    Retained,
    Admin,
}

pub(super) fn checkpoint_part_json_len(entry: &JournalEntry) -> Result<usize> {
    Ok(serde_json::to_vec(entry)
        .context("serialize checkpoint part")?
        .len())
}

fn checkpoint_event_part(
    kind: CheckpointEventPartKind,
    sequence: u64,
    part_index: u32,
    part_count: u32,
    events: Vec<WorldEvent>,
) -> JournalEntry {
    match kind {
        CheckpointEventPartKind::Retained => JournalEntry::CheckpointEventsPart {
            sequence,
            part_index,
            part_count,
            events,
        },
        CheckpointEventPartKind::Admin => JournalEntry::CheckpointAdminPart {
            sequence,
            part_index,
            part_count,
            events,
        },
    }
}

fn checkpoint_part_count(count: usize) -> Result<u32> {
    u32::try_from(count).context("checkpoint has too many parts")
}

pub(super) fn split_checkpoint_snapshot(
    sequence: u64,
    snapshot: &str,
) -> Result<Vec<JournalEntry>> {
    let mut chunks = Vec::new();
    if snapshot.is_empty() {
        chunks.push(String::new());
    } else {
        let mut start = 0;
        while start < snapshot.len() {
            let max_end = floor_char_boundary(
                snapshot,
                start
                    .saturating_add(MAX_CHECKPOINT_PART_BYTES)
                    .min(snapshot.len()),
            );
            let mut low = start.saturating_add(1);
            let mut high = max_end;
            let mut best_end = start;
            while low <= high {
                let middle = low + (high - low) / 2;
                let end = floor_char_boundary(snapshot, middle);
                if end <= start {
                    // The midpoint fell inside the first character, so the
                    // floored prefix is empty: this says nothing about the
                    // size limit, and the search must advance to a larger
                    // endpoint instead of excluding the character's end.
                    low = middle.saturating_add(1);
                    continue;
                }
                let fits = checkpoint_part_json_len(&JournalEntry::CheckpointSnapshotPart {
                    sequence,
                    // Maximal-width placeholders ensure the final indices
                    // and count can only make the serialized entry smaller.
                    part_index: u32::MAX,
                    part_count: u32::MAX,
                    bytes: snapshot[start..end].to_owned(),
                })? <= MAX_CHECKPOINT_PART_BYTES;
                if fits {
                    best_end = end;
                    low = middle.saturating_add(1);
                } else {
                    high = middle.saturating_sub(1);
                }
            }
            ensure!(
                best_end > start,
                "one UTF-8 character cannot fit in a checkpoint snapshot part"
            );
            chunks.push(snapshot[start..best_end].to_owned());
            start = best_end;
        }
    }

    let part_count = checkpoint_part_count(chunks.len())?;
    chunks
        .into_iter()
        .enumerate()
        .map(|(part_index, bytes)| {
            let entry = JournalEntry::CheckpointSnapshotPart {
                sequence,
                part_index: u32::try_from(part_index).context("checkpoint part index overflow")?,
                part_count,
                bytes,
            };
            ensure!(
                checkpoint_part_json_len(&entry)? <= MAX_CHECKPOINT_PART_BYTES,
                "checkpoint snapshot part exceeds the encoded size limit"
            );
            Ok(entry)
        })
        .collect()
}

pub(super) fn split_checkpoint_events(
    sequence: u64,
    events: &[WorldEvent],
    kind: CheckpointEventPartKind,
) -> Result<Vec<JournalEntry>> {
    // Size each event once and accumulate: re-serializing the growing
    // candidate chunk per event would make splitting quadratic in the
    // window size. The accumulated length is conservative -- maximal-width
    // index placeholders for the entry overhead and one comma byte per
    // event -- and every finished part is re-checked exactly below.
    let overhead = checkpoint_part_json_len(&checkpoint_event_part(
        kind,
        sequence,
        u32::MAX,
        u32::MAX,
        Vec::new(),
    ))?;
    let mut chunks: Vec<Vec<WorldEvent>> = Vec::new();
    let mut current: Vec<WorldEvent> = Vec::new();
    let mut current_len = overhead;
    for event in events {
        let event_len = serde_json::to_vec(event)
            .context("serialize checkpoint event")?
            .len()
            .saturating_add(1);
        ensure!(
            overhead.saturating_add(event_len) <= MAX_CHECKPOINT_PART_BYTES,
            "one event cannot fit in a checkpoint part"
        );
        if current_len.saturating_add(event_len) > MAX_CHECKPOINT_PART_BYTES {
            chunks.push(std::mem::take(&mut current));
            current_len = overhead;
        }
        current.push(event.clone());
        current_len = current_len.saturating_add(event_len);
    }
    if !current.is_empty() || chunks.is_empty() {
        chunks.push(current);
    }

    let part_count = checkpoint_part_count(chunks.len())?;
    chunks
        .into_iter()
        .enumerate()
        .map(|(part_index, events)| {
            let entry = checkpoint_event_part(
                kind,
                sequence,
                u32::try_from(part_index).context("checkpoint part index overflow")?,
                part_count,
                events,
            );
            ensure!(
                checkpoint_part_json_len(&entry)? <= MAX_CHECKPOINT_PART_BYTES,
                "checkpoint event part exceeds the encoded size limit"
            );
            Ok(entry)
        })
        .collect()
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    while !text.is_char_boundary(index) {
        index = index.saturating_sub(1);
    }
    index
}

#[derive(Default)]
struct CheckpointPartAccumulator<T> {
    part_count: Option<u32>,
    next_index: u32,
    parts: Vec<T>,
}

impl<T> CheckpointPartAccumulator<T> {
    fn push(&mut self, part_index: u32, part_count: u32, part: T, field: &str) -> Result<()> {
        ensure!(
            part_count > 0,
            "checkpoint {field} part_count must be positive"
        );
        ensure!(
            part_index < part_count,
            "checkpoint {field} part index is outside part_count"
        );
        if let Some(expected) = self.part_count {
            ensure!(
                part_count == expected,
                "checkpoint {field} part_count does not match"
            );
        } else {
            self.part_count = Some(part_count);
        }
        ensure!(
            part_index == self.next_index,
            "checkpoint {field} parts are duplicate or out of order"
        );
        self.next_index = self
            .next_index
            .checked_add(1)
            .context("checkpoint part index overflow")?;
        self.parts.push(part);
        Ok(())
    }

    fn is_complete(&self) -> bool {
        self.part_count == Some(self.next_index)
    }
}

#[derive(Default)]
pub(super) struct PendingCheckpointParts {
    sequence: Option<u64>,
    phase: u8,
    snapshot: CheckpointPartAccumulator<String>,
    events: CheckpointPartAccumulator<Vec<WorldEvent>>,
    admin: CheckpointPartAccumulator<Vec<WorldEvent>>,
}

impl PendingCheckpointParts {
    pub(super) fn has_parts(&self) -> bool {
        self.sequence.is_some()
    }

    pub(super) fn record_sequence(&mut self, sequence: u64) -> Result<()> {
        if let Some(expected) = self.sequence {
            ensure!(
                sequence == expected,
                "checkpoint part sequence does not match"
            );
        } else {
            self.sequence = Some(sequence);
        }
        Ok(())
    }

    pub(super) fn push_snapshot(
        &mut self,
        sequence: u64,
        part_index: u32,
        part_count: u32,
        bytes: String,
    ) -> Result<()> {
        ensure!(self.phase <= 1, "checkpoint parts are out of order");
        self.phase = 1;
        self.record_sequence(sequence)?;
        self.snapshot
            .push(part_index, part_count, bytes, "snapshot")
    }

    pub(super) fn push_events(
        &mut self,
        sequence: u64,
        part_index: u32,
        part_count: u32,
        events: Vec<WorldEvent>,
    ) -> Result<()> {
        if self.phase == 1 {
            ensure!(
                self.snapshot.is_complete(),
                "checkpoint snapshot parts are missing"
            );
            self.phase = 2;
        }
        ensure!(self.phase == 2, "checkpoint parts are out of order");
        self.record_sequence(sequence)?;
        self.events.push(part_index, part_count, events, "events")
    }

    pub(super) fn push_admin(
        &mut self,
        sequence: u64,
        part_index: u32,
        part_count: u32,
        events: Vec<WorldEvent>,
    ) -> Result<()> {
        if self.phase == 2 {
            ensure!(
                self.events.is_complete(),
                "checkpoint retained-event parts are missing"
            );
            self.phase = 3;
        }
        ensure!(self.phase == 3, "checkpoint parts are out of order");
        self.record_sequence(sequence)?;
        self.admin.push(part_index, part_count, events, "admin")
    }

    pub(super) fn assemble(
        self,
        sequence: u64,
    ) -> Result<(String, Vec<WorldEvent>, Vec<WorldEvent>)> {
        ensure!(
            self.sequence == Some(sequence),
            "checkpoint part sequence does not match checkpoint"
        );
        ensure!(
            self.phase == 3,
            "checkpoint is missing one or more part groups"
        );
        ensure!(
            self.snapshot.is_complete(),
            "checkpoint snapshot parts are missing"
        );
        ensure!(
            self.events.is_complete(),
            "checkpoint retained-event parts are missing"
        );
        ensure!(
            self.admin.is_complete(),
            "checkpoint admin-history parts are missing"
        );
        let snapshot = self.snapshot.parts.join("");
        let events = self.events.parts.into_iter().flatten().collect();
        let admin = self.admin.parts.into_iter().flatten().collect();
        Ok((snapshot, events, admin))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod checkpoint_parts_proptests {
    use super::*;
    use proptest::prelude::*;

    fn arb_world_event() -> impl Strategy<Value = WorldEvent> {
        (
            1u64..=10_000,
            1u64..=1_000,
            prop_oneof![
                r"\PC{0,64}".prop_map(WorldEventKind::Chat),
                proptest::collection::vec(any::<u8>(), 0..48).prop_map(WorldEventKind::Input),
            ],
        )
            .prop_map(|(sequence, participant_id, kind)| WorldEvent {
                sequence,
                participant_id,
                kind,
            })
    }

    proptest! {
        #[test]
        fn floor_char_boundary_always_lands_on_maximal_valid_boundary(
            text in r"\PC{0,128}",
            raw_index in 0usize..=160,
        ) {
            let clamped = raw_index.min(text.len());
            let floored = floor_char_boundary(&text, clamped);
            prop_assert!(floored <= clamped);
            prop_assert!(text.is_char_boundary(floored));
            for candidate in (floored + 1)..=clamped {
                prop_assert!(!text.is_char_boundary(candidate));
            }
        }

        #[test]
        fn split_and_reassemble_checkpoint_snapshot_roundtrips_utf8(
            sequence in any::<u64>(),
            snapshot in r"\PC{0,512}",
        ) {
            let parts = split_checkpoint_snapshot(sequence, &snapshot).unwrap();
            prop_assert!(!parts.is_empty());

            let expected_count = u32::try_from(parts.len()).unwrap();
            let mut pending = PendingCheckpointParts::default();
            for (idx, entry) in parts.into_iter().enumerate() {
                prop_assert!(checkpoint_part_json_len(&entry).unwrap() <= MAX_CHECKPOINT_PART_BYTES);
                match entry {
                    JournalEntry::CheckpointSnapshotPart {
                        sequence: part_seq,
                        part_index,
                        part_count,
                        bytes,
                    } => {
                        prop_assert_eq!(part_seq, sequence);
                        prop_assert_eq!(part_index, u32::try_from(idx).unwrap());
                        prop_assert_eq!(part_count, expected_count);
                        pending
                            .push_snapshot(part_seq, part_index, part_count, bytes)
                            .unwrap();
                    }
                    _ => prop_assert!(false, "expected CheckpointSnapshotPart"),
                }
            }
            pending.push_events(sequence, 0, 1, Vec::new()).unwrap();
            pending.push_admin(sequence, 0, 1, Vec::new()).unwrap();
            let (reassembled, events, admin) = pending.assemble(sequence).unwrap();
            prop_assert_eq!(reassembled, snapshot);
            prop_assert!(events.is_empty());
            prop_assert!(admin.is_empty());
        }

        #[test]
        fn split_and_reassemble_checkpoint_events_roundtrips_both_kinds(
            sequence in any::<u64>(),
            retained in proptest::collection::vec(arb_world_event(), 0..24),
            admin in proptest::collection::vec(arb_world_event(), 0..16),
        ) {
            let retained_parts =
                split_checkpoint_events(sequence, &retained, CheckpointEventPartKind::Retained)
                    .unwrap();
            let admin_parts =
                split_checkpoint_events(sequence, &admin, CheckpointEventPartKind::Admin).unwrap();

            let mut pending = PendingCheckpointParts::default();
            pending
                .push_snapshot(sequence, 0, 1, String::new())
                .unwrap();

            for entry in retained_parts {
                prop_assert!(checkpoint_part_json_len(&entry).unwrap() <= MAX_CHECKPOINT_PART_BYTES);
                match entry {
                    JournalEntry::CheckpointEventsPart {
                        sequence: s,
                        part_index,
                        part_count,
                        events,
                    } => pending.push_events(s, part_index, part_count, events).unwrap(),
                    _ => prop_assert!(false, "expected CheckpointEventsPart"),
                }
            }
            for entry in admin_parts {
                prop_assert!(checkpoint_part_json_len(&entry).unwrap() <= MAX_CHECKPOINT_PART_BYTES);
                match entry {
                    JournalEntry::CheckpointAdminPart {
                        sequence: s,
                        part_index,
                        part_count,
                        events,
                    } => pending.push_admin(s, part_index, part_count, events).unwrap(),
                    _ => prop_assert!(false, "expected CheckpointAdminPart"),
                }
            }

            let (_snap, got_retained, got_admin) = pending.assemble(sequence).unwrap();
            prop_assert_eq!(got_retained, retained);
            prop_assert_eq!(got_admin, admin);
        }

        #[test]
        fn pending_checkpoint_parts_rejects_invalid_transitions_and_mismatches(
            seq_a in 0u64..1000,
            seq_delta in 1u64..1000,
            bad_index in 1u32..8,
        ) {
            let seq_b = seq_a.saturating_add(seq_delta);

            // Reject part_count == 0
            let mut p0 = PendingCheckpointParts::default();
            prop_assert!(p0.push_snapshot(seq_a, 0, 0, String::new()).is_err());

            // Reject out-of-order first part index
            let mut p1 = PendingCheckpointParts::default();
            prop_assert!(p1.push_snapshot(seq_a, bad_index, bad_index.saturating_add(1), String::new()).is_err());

            // Reject events pushed before snapshot
            let mut p2 = PendingCheckpointParts::default();
            prop_assert!(p2.push_events(seq_a, 0, 1, Vec::new()).is_err());

            // Reject sequence mismatch between snapshot and events
            let mut p3 = PendingCheckpointParts::default();
            p3.push_snapshot(seq_a, 0, 1, String::new()).unwrap();
            prop_assert!(p3.push_events(seq_b, 0, 1, Vec::new()).is_err());

            // Reject premature assemble before admin group arrives
            let mut p4 = PendingCheckpointParts::default();
            p4.push_snapshot(seq_a, 0, 1, String::new()).unwrap();
            p4.push_events(seq_a, 0, 1, Vec::new()).unwrap();
            prop_assert!(p4.assemble(seq_a).is_err());
        }
    }
}
