//! Closed-loop journal timing pilot (#22224), explicitly run on Fleet.
//! Compares two write APIs under Sync acknowledgement (not deferred Batched
//! mode). Latencies are per call, so a batch has one shared acknowledgement.
//! Clean close/reopen does not simulate a crash or demonstrate power-loss durability.

use std::time::{Duration, Instant};

use id_worlds::world::{JournalEntry, WorldEvent, WorldEventKind, WorldJournal};
use id_worlds::world_store::FileJournal;

const RECORDS: u64 = 1024;
const BATCH_WIDTH: usize = 32;

fn percentile(sorted: &[Duration], percent: usize) -> f64 {
    let index = (sorted.len() * percent).div_ceil(100) - 1;
    sorted[index].as_secs_f64() * 1e6
}

#[test]
#[ignore = "measured on an explicitly selected Fleet runner"]
fn test_sync_journal_append_and_batch_pilot() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let entries: Vec<_> = (1..=RECORDS)
        .map(|sequence| JournalEntry::Committed {
            event: WorldEvent {
                sequence,
                participant_id: 1,
                kind: WorldEventKind::Chat("synthetic journal acknowledgement".to_owned()),
            },
        })
        .collect();
    let expected = serde_json::to_vec(&entries)?;
    let widths = if std::env::var_os("ID_JOURNAL_ACK_PILOT_BATCH_FIRST").is_some() {
        [BATCH_WIDTH, 1]
    } else {
        [1, BATCH_WIDTH]
    };

    for width in widths {
        let path = dir.path().join(format!("journal-{width}.jsonl"));
        let (mut journal, initial) = FileJournal::open(&path, "ack-pilot")?;
        assert!(matches!(initial.as_slice(), [JournalEntry::Created { .. }]));
        let mut times = Vec::with_capacity(entries.len().div_ceil(width));
        let timer = Instant::now();
        for chunk in entries.chunks(width) {
            let start = Instant::now();
            if width == 1 {
                journal.append(&chunk[0])?;
            } else {
                journal.append_batch(chunk)?;
            }
            times.push(start.elapsed());
        }
        let elapsed = timer.elapsed();
        assert_eq!(times.len(), entries.len().div_ceil(width));
        drop(journal);

        let (_, reopened) = FileJournal::open(&path, "ack-pilot")?;
        let Some((JournalEntry::Created { .. }, body)) = reopened.split_first() else {
            anyhow::bail!("missing journal header on reopen");
        };
        assert_eq!(body.len(), entries.len());
        assert_eq!(serde_json::to_vec(body)?, expected);
        times.sort_unstable();
        println!(
            "journal_ack width={width} records={RECORDS} calls={} elapsed_ms={:.3} p50_us={:.3} p95_us={:.3} max_us={:.3} reopened={}",
            times.len(),
            elapsed.as_secs_f64() * 1e3,
            percentile(&times, 50),
            percentile(&times, 95),
            percentile(&times, 100),
            body.len(),
        );
    }
    Ok(())
}
