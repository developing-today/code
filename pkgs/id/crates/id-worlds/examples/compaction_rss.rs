//! Linux-only FileJournal rewrite RSS measurement for #22003.
//!
//! Contract: exactly two positional integers, OLD_ENTRIES REPLACEMENT_ENTRIES,
//! each in 1..=1_000_000. Parse the complete command before touching files.
//! Run each sample in a fresh process. Setup/recovery and replacement inputs
//! are retained in the baseline; only compact's additional RSS is measured.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use id_worlds::world::{JOURNAL_VERSION, JournalEntry, WorldEvent, WorldEventKind, WorldJournal};
use id_worlds::world_store::FileJournal;

const WORLD: &str = "compaction-rss";

fn arguments() -> Result<(usize, usize)> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(
        args.len() == 2,
        "usage: compaction_rss OLD_ENTRIES REPLACEMENT_ENTRIES"
    );
    let parse = |value: &str| -> Result<usize> {
        let count = value
            .parse::<usize>()
            .context("entry count must be an integer")?;
        ensure!(
            (1..=1_000_000).contains(&count),
            "entry count must be in 1..=1000000"
        );
        Ok(count)
    };
    Ok((parse(&args[0])?, parse(&args[1])?))
}

fn entry(sequence: usize) -> JournalEntry {
    JournalEntry::Committed {
        event: WorldEvent {
            sequence: sequence as u64,
            participant_id: 1,
            kind: WorldEventKind::Chat("x".repeat(256)),
        },
    }
}

fn rss() -> Result<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let field = |name: &str| -> Result<u64> {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .with_context(|| format!("missing {name}"))?;
        let kib = line
            .split_whitespace()
            .next()
            .context("missing RSS value")?
            .parse::<u64>()?;
        Ok(kib * 1024)
    };
    Ok((field("VmRSS:")?, field("VmHWM:")?))
}

fn main() -> Result<()> {
    let (old_count, replacement_count) = arguments()?;
    ensure!(
        cfg!(target_os = "linux"),
        "requires Linux /proc RSS accounting"
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("journal.jsonl");
    // Stream fixture generation: it is not the operation under measurement.
    let header = JournalEntry::Created {
        world_id: WORLD.to_owned(),
        version: JOURNAL_VERSION,
    };
    let mut fixture = BufWriter::new(File::create(&path)?);
    serde_json::to_writer(&mut fixture, &header)?;
    fixture.write_all(b"\n")?;
    for sequence in 1..=old_count {
        serde_json::to_writer(&mut fixture, &entry(sequence))?;
        fixture.write_all(b"\n")?;
    }
    fixture.flush()?;
    drop(fixture);
    let old_bytes = std::fs::metadata(&path)?.len();
    let (mut journal, recovered) = FileJournal::open(&path, WORLD)?;
    ensure!(
        recovered.len() == old_count + 1,
        "fixture recovery count mismatch"
    );
    let mut replacement = Vec::with_capacity(replacement_count + 1);
    replacement.push(header);
    replacement.extend((1..=replacement_count).map(entry));

    // The oracle is the canonical JSONL byte stream, built without a whole-log
    // buffer. Compute before measurement; re-read disk only after the peak.
    let mut expected = blake3::Hasher::new();
    for entry in &replacement {
        serde_json::to_writer(&mut expected, entry)?;
        expected.update(b"\n");
    }
    let expected_hash = expected.finalize();
    // Linux clear_refs=5 resets VmHWM to current RSS. Without this, fixture
    // creation/recovery can be misreported as a compaction allocation.
    std::fs::write("/proc/self/clear_refs", b"5")
        .context("reset peak RSS; refusing contaminated lifetime-peak measurement")?;
    let (baseline, reset_peak) = rss()?;
    let started = Instant::now();
    journal.compact(&replacement)?;
    let elapsed = started.elapsed();
    let (after, peak) = rss()?;
    let replacement_bytes = std::fs::metadata(&path)?.len();
    drop(journal);
    let mut actual = blake3::Hasher::new();
    std::io::copy(&mut File::open(&path)?, &mut actual)?;
    ensure!(
        actual.finalize() == expected_hash,
        "compaction JSONL digest mismatch"
    );
    let (_, reopened) = FileJournal::open(&path, WORLD)?;
    ensure!(
        reopened == replacement,
        "compaction reopen differs from replacement"
    );
    // Keep recovered history live so its allocations cannot be reused by the
    // rewrite buffer. Previously freed allocator capacity can still be reused.
    std::hint::black_box(&recovered);
    println!(
        "{}",
        serde_json::json!({
            "metric": "file_journal_rewrite_rss_v1",
            "pid": std::process::id(),
            "old_entries": old_count,
            "replacement_entries": replacement_count,
            "old_bytes": old_bytes,
            "replacement_bytes": replacement_bytes,
            "baseline_rss_bytes": baseline,
            "reset_peak_bytes": reset_peak,
            "after_rss_bytes": after,
            "peak_rss_bytes": peak,
            "additional_peak_bytes": peak.saturating_sub(baseline),
            "elapsed_us": elapsed.as_micros(),
            "replacement_blake3": expected_hash.to_hex().as_str(),
            "oracle": "canonical JSONL digest and reopened JournalEntry equality"
        })
    );
    Ok(())
}
