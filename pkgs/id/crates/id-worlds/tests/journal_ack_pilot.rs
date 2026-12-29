//! Closed-loop journal timing pilot (#22224), explicitly run on Fleet.
//! Compares two write APIs under Sync acknowledgement (not deferred Batched
//! mode). Latencies are per call, so a batch has one shared acknowledgement.
//! Clean close/reopen does not simulate a crash or demonstrate power-loss durability.

use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};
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
    let entries = synthetic_entries(RECORDS);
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

fn synthetic_entries(count: u64) -> Vec<JournalEntry> {
    (1..=count)
        .map(|sequence| JournalEntry::Committed {
            event: WorldEvent {
                sequence,
                participant_id: 1,
                kind: WorldEventKind::Chat("synthetic journal acknowledgement".to_owned()),
            },
        })
        .collect()
}

const ACK_PREFIX: u64 = 64;
const CHILD_DIR_ENV: &str = "ID_JOURNAL_ACK_INTERRUPT_TEST_DIR";
const WIDTH_ENV: &str = "ID_JOURNAL_ACK_INTERRUPT_TEST_WIDTH";

fn write_ack_prefix_and_hold(dir: &Path, width: usize) -> anyhow::Result<()> {
    let temp = std::env::temp_dir().canonicalize()?;
    anyhow::ensure!(
        dir.parent() == Some(temp.as_path())
            && dir.canonicalize()? == dir
            && dir
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("id-ack-interrupt-")),
        "the child may write only to a fresh journal under the test temp directory",
    );
    // An existing work directory never qualifies for this disposable child.
    let scratch = dir.join("fixture-journal");
    std::fs::create_dir(&scratch)?;
    let (mut journal, _) = FileJournal::open(&scratch.join("events.jsonl"), "ack-pilot")?;
    let entries = synthetic_entries(ACK_PREFIX);
    for batch in entries.chunks(width) {
        if width == 1 {
            journal.append(&batch[0])?;
        } else {
            journal.append_batch(batch)?;
        }
    }
    // The parent cannot see the marker until every acknowledged call returns.
    let marker = scratch.join("ack.pending");
    std::fs::write(&marker, ACK_PREFIX.to_string())?;
    std::fs::rename(marker, scratch.join("ack-ready"))?;
    // Keep the journal and its lock open while the parent stops the process.
    let mut byte = [0_u8; 1];
    let _ = std::io::stdin().read(&mut byte)?;
    drop(journal);
    anyhow::bail!("the parent should stop the child before normal teardown")
}

#[test]
#[ignore = "process interruption witness for a disposable Fleet test fixture"]
fn test_sync_journal_process_interrupt_reopens_acknowledged_prefix() -> anyhow::Result<()> {
    if let Some(dir) = std::env::var_os(CHILD_DIR_ENV) {
        let width = match std::env::var(WIDTH_ENV)?.as_str() {
            "1" => 1,
            "32" => BATCH_WIDTH,
            _ => anyhow::bail!("unexpected fixture batch width"),
        };
        return write_ack_prefix_and_hold(Path::new(&dir), width);
    }

    for width in [1, BATCH_WIDTH] {
        let dir = tempfile::Builder::new()
            .prefix("id-ack-interrupt-")
            .tempdir()?;
        let root = dir.path().canonicalize()?;
        let scratch = root.join("fixture-journal");
        let marker = scratch.join("ack-ready");
        let mut child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "test_sync_journal_process_interrupt_reopens_acknowledged_prefix",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_DIR_ENV, &root)
            .env(WIDTH_ENV, width.to_string())
            .stdin(Stdio::piped())
            .spawn()?;
        let started = Instant::now();
        let boundary = (|| -> anyhow::Result<String> {
            loop {
                match std::fs::read_to_string(&marker) {
                    Ok(value) => return Ok(value),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                anyhow::ensure!(
                    child.try_wait()?.is_none(),
                    "fixture exited before the boundary"
                );
                anyhow::ensure!(
                    started.elapsed() < Duration::from_secs(30),
                    "fixture ack timeout"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        })();
        let stopped = child.kill();
        let status = child.wait()?;
        assert_eq!(boundary?, ACK_PREFIX.to_string());
        stopped?;
        assert!(!status.success());

        let (_, reopened) = FileJournal::open(&scratch.join("events.jsonl"), "ack-pilot")?;
        let Some((JournalEntry::Created { .. }, body)) = reopened.split_first() else {
            anyhow::bail!("missing header after process interruption");
        };
        assert_eq!(body.len() as u64, ACK_PREFIX);
        assert_eq!(
            serde_json::to_vec(body)?,
            serde_json::to_vec(&synthetic_entries(ACK_PREFIX))?
        );
        println!(
            "journal_interrupt width={width} acked={ACK_PREFIX} reopened={}",
            body.len()
        );
    }
    Ok(())
}

#[test]
#[ignore = "fixed-offer measurements are collected only on a selected Fleet runner"]
fn test_sync_journal_acknowledgement_at_fixed_offer_rate() -> anyhow::Result<()> {
    const INTERVAL_US: u64 = 250;
    let dir = tempfile::tempdir()?;
    let expected = serde_json::to_vec(&synthetic_entries(RECORDS))?;
    // Keep the original comparison unless the caller requests the
    // small-batch versus large-batch experiment.
    let first_width = if std::env::var_os("ID_JOURNAL_ACK_FIXED_COMPARE_BATCHES").is_some() {
        8
    } else {
        1
    };
    let widths = if std::env::var_os("ID_JOURNAL_ACK_PILOT_BATCH_FIRST").is_some() {
        [BATCH_WIDTH, first_width]
    } else {
        [first_width, BATCH_WIDTH]
    };
    for width in widths {
        let path = dir.path().join(format!("fixed-offer-{width}.jsonl"));
        let (mut journal, _) = FileJournal::open(&path, "fixed-offer-pilot")?;
        let entries = synthetic_entries(RECORDS);
        let count = entries.len();
        // The producer has capacity for this entire bounded fixture, so
        // waiting for a journal acknowledgment never paces the clock.
        let (sender, receiver) = std::sync::mpsc::sync_channel(count);
        let origin = Instant::now() + Duration::from_millis(30);
        let (mut slip, mut wait, mut ack) = std::thread::scope(|scope| -> anyhow::Result<_> {
            let producer = scope.spawn(move || -> anyhow::Result<()> {
                for (i, entry) in entries.into_iter().enumerate() {
                    let due = origin + Duration::from_micros(INTERVAL_US * i as u64);
                    if let Some(wait) = due.checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                    let offered = Instant::now();
                    sender.try_send((due, offered, entry))?;
                }
                Ok(())
            });

            let mut slip = Vec::with_capacity(count);
            let mut wait = Vec::with_capacity(count);
            let mut ack = Vec::with_capacity(count);
            let mut batch = Vec::with_capacity(width);
            let mut clocks = Vec::with_capacity(width);
            for _ in 0..count.div_ceil(width) {
                batch.clear();
                clocks.clear();
                for _ in 0..width.min(count - ack.len()) {
                    let (due, offered, entry) = receiver.recv_timeout(Duration::from_secs(10))?;
                    clocks.push((due, offered));
                    batch.push(entry);
                }
                let started = Instant::now();
                if width == 1 {
                    journal.append(&batch[0])?;
                } else {
                    journal.append_batch(&batch)?;
                }
                let acknowledged = Instant::now();
                for &(due, offered) in &clocks {
                    slip.push(offered.saturating_duration_since(due));
                    wait.push(started.saturating_duration_since(offered));
                    ack.push(acknowledged.saturating_duration_since(offered));
                }
            }
            producer
                .join()
                .map_err(|_| anyhow::anyhow!("offer thread panicked"))??;
            Ok((slip, wait, ack))
        })?;

        assert_eq!(ack.len(), count);
        drop(journal);
        let (_, reopened) = FileJournal::open(&path, "fixed-offer-pilot")?;
        let Some((JournalEntry::Created { .. }, body)) = reopened.split_first() else {
            anyhow::bail!("missing journal header after fixed-offer pilot");
        };
        assert_eq!(serde_json::to_vec(body)?, expected);
        slip.sort_unstable();
        wait.sort_unstable();
        ack.sort_unstable();
        println!(
            "journal_fixed_offer interval_us={INTERVAL_US} width={width} records={} scheduler_slip_p95_us={:.3} queue_and_fill_p95_us={:.3} offer_to_ack_p95_us={:.3} reopened={}",
            ack.len(),
            percentile(&slip, 95),
            percentile(&wait, 95),
            percentile(&ack, 95),
            body.len(),
        );
    }
    Ok(())
}
