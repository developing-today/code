//! Proof-of-concept fetch-loop driver for the #2261 multi-provider retrieval scheduler.
//!
//! [`swarm`](crate::swarm) is the scheduling *policy* (which holder serves
//! which chunk-group range, in what order). This module is the fetch-loop
//! half: it turns [`Scheduler`](crate::swarm::Scheduler) assignments into
//! transport fetches, translates transport outcomes back into
//! [`SchedEvent`](crate::swarm::SchedEvent)s, and records per-range
//! provenance. The default `get` path is untouched — this driver is the
//! opt-in experimental proof-of-concept wiring, review-gated per the
//! #2261 Adapt decision (experimental proof of concept only; not the
//! permanent retrieval feature without the review round).
//!
//! Outcome mapping (documented heuristic, pinned by tests):
//! - transport success (bytes verified against the blob root hash) → `Verified`;
//! - verification/hash-mismatch failure → `BadGroup` (discard, requeue, deprioritise);
//! - anything else (refusal, reset, timeout, dead holder) → `Missing`
//!   (requeue elsewhere; the scheduler's `uncovered()` still reports the
//!   distinct nobody-home case when no holder can serve a range).

use std::future::Future;

use futures_util::{
    StreamExt,
    stream::{self, SelectAll},
};

use crate::swarm::{ByteRange, SchedEvent, Scheduler};

/// Size of one bao chunk in bytes: [`CHUNK_GROUP_BYTES`](crate::swarm::CHUNK_GROUP_BYTES)
/// is 16 chunks per group.
pub const CHUNK_BYTES: u64 = 1024;

/// Outcome of fetching one assigned byte range from one holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchOutcome {
    /// Bytes arrived and verified against the blob root hash.
    Verified,
    /// Bytes arrived but failed verification: discard, requeue, deprioritise.
    BadGroup,
    /// Holder could not serve the range (refused, reset, gone): requeue elsewhere.
    Unavailable,
}

/// Aggregate stats for one driven fetch.
#[derive(Debug, Default)]
pub struct DriveStats {
    /// Assignment waves issued.
    pub waves: u64,
    /// Ranges verified, by group count.
    pub verified_groups: u64,
    /// Bytes fetched more than once (endgame duplicates + refetches).
    pub duplicated_bytes: u64,
    /// True when every group verified.
    pub complete: bool,
}

/// Drive `sched` to completion (or stall) using `fetch` for transport.
///
/// `fetch(holder, range)` performs one range fetch and reports its
/// outcome. Ranges already verified by an endgame duplicate win are
/// skipped (the loser's in-flight fetch still counts as a duplicate
/// when the transport reports bytes for it — transports that report
/// delivered bytes let the driver account them; see
/// [`drive_with_accounting`]).
pub async fn drive_to_completion<F, Fut>(
    sched: &mut Scheduler,
    blob_size: u64,
    mut fetch: F,
) -> DriveStats
where
    F: FnMut(usize, ByteRange) -> Fut,
    Fut: Future<Output = FetchOutcome>,
{
    let (stats, _) = drive_with_accounting(sched, blob_size, |h, r| {
        let fut = fetch(h, r);
        async move { (fut.await, 0u64) }
    })
    .await;
    stats
}

/// Like [`drive_to_completion`], but the fetch closure additionally
/// reports delivered payload bytes so endgame duplicates and refetches
/// are accounted in [`DriveStats::duplicated_bytes`].
pub async fn drive_with_accounting<F, Fut>(
    sched: &mut Scheduler,
    blob_size: u64,
    mut fetch: F,
) -> (DriveStats, Vec<String>)
where
    F: FnMut(usize, ByteRange) -> Fut,
    Fut: Future<Output = (FetchOutcome, u64)>,
{
    let mut stats = DriveStats::default();
    let mut seen_bytes: u64 = 0;
    // Guard against a transport that never makes progress.
    for _ in 0..(sched_group_count(blob_size) + 2) * 4 + 8 {
        if sched.is_complete() {
            break;
        }
        if sched.uncovered().is_some() {
            break;
        }
        let assignments = sched.assignments();
        if assignments.is_empty() {
            break;
        }
        stats.waves += 1;
        // The scheduler caps assignments at MAX_SOURCES. Drive one future
        // per holder concurrently, while keeping that holder's own ranges
        // ordered. This gives independent sources a chance to make progress
        // in the same wave without spawning an unbounded task per range.
        let mut in_flight = SelectAll::new();
        for assignment in assignments {
            let holder = assignment.holder;
            let requests = assignment
                .ranges
                .into_iter()
                .map(|range| (range, fetch(holder, range)))
                .collect::<Vec<_>>();
            // Yield each range before polling this holder's next request.
            // Buffering a whole holder's results would hide verified progress
            // indefinitely when a later request from that holder stalls.
            in_flight.push(Box::pin(stream::iter(requests).then(
                move |(range, future)| async move { (holder, range, future.await) },
            )));
        }
        while let Some((holder, range, (outcome, delivered))) = in_flight.next().await {
            seen_bytes += delivered;
            let event = match outcome {
                FetchOutcome::Verified => SchedEvent::Verified { holder, range },
                FetchOutcome::BadGroup => SchedEvent::BadGroup { holder, range },
                FetchOutcome::Unavailable => SchedEvent::Missing { holder, range },
            };
            sched.apply(&event);
        }
    }
    stats.complete = sched.is_complete();
    stats.verified_groups = sched.provenance.len() as u64;
    // Duplicated bytes = delivered payload beyond one full blob copy.
    stats.duplicated_bytes = seen_bytes.saturating_sub(blob_size);
    (stats, sched.provenance.clone())
}

const fn sched_group_count(blob_size: u64) -> u64 {
    blob_size.div_ceil(crate::swarm::CHUNK_GROUP_BYTES)
}

/// Convert a scheduler [`ByteRange`] to bao chunk numbers
/// `(first_chunk, one_past_last_chunk)` for a range request.
/// Empty ranges map to an empty chunk interval at the start offset.
pub const fn byte_range_to_chunks(range: ByteRange) -> (u64, u64) {
    let first = range.start / CHUNK_BYTES;
    if range.end == range.start {
        return (first, first);
    }
    (first, range.end.div_ceil(CHUNK_BYTES))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::holders::HeldRanges;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        time::Duration,
    };

    fn two_complete(blob_size: u64) -> Scheduler {
        Scheduler::new(
            blob_size,
            vec![
                ("a".to_owned(), HeldRanges::Complete),
                ("b".to_owned(), HeldRanges::Complete),
            ],
        )
    }

    #[tokio::test]
    async fn assigned_holders_are_fetched_concurrently_within_source_cap() {
        // Oracle: an independent per-holder counter must observe overlap
        // between at least two sources, and never more than MAX_SOURCES.
        // The barrier makes a sequential driver time out instead of passing
        // from a lucky fast fetch.
        let blob_size = 16 * crate::swarm::CHUNK_GROUP_BYTES;
        let holders = (0..8)
            .map(|i| (format!("holder-{i}"), HeldRanges::Complete))
            .collect();
        let mut sched = Scheduler::new(blob_size, holders);
        let seen = Arc::new((0..8).map(|_| AtomicBool::new(false)).collect::<Vec<_>>());
        let active_sources = Arc::new(AtomicUsize::new(0));
        let peak_sources = Arc::new(AtomicUsize::new(0));
        let start_gate = Arc::new(tokio::sync::Barrier::new(2));

        let driven = tokio::time::timeout(
            Duration::from_secs(2),
            drive_with_accounting(&mut sched, blob_size, |holder, range| {
                let first = !seen[holder].swap(true, Ordering::SeqCst);
                let active_sources = active_sources.clone();
                let peak_sources = peak_sources.clone();
                let start_gate = start_gate.clone();
                async move {
                    if first {
                        let active = active_sources.fetch_add(1, Ordering::SeqCst) + 1;
                        peak_sources.fetch_max(active, Ordering::SeqCst);
                        start_gate.wait().await;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    if first {
                        active_sources.fetch_sub(1, Ordering::SeqCst);
                    }
                    (FetchOutcome::Verified, range.end - range.start)
                }
            }),
        )
        .await
        .expect("the scheduler must start multiple source fetches in one wave");

        assert!(driven.0.complete);
        let peak = peak_sources.load(Ordering::SeqCst);
        assert!(peak >= 2, "only {peak} source was active at a time");
        assert!(
            peak <= crate::swarm::MAX_SOURCES,
            "source cap exceeded: {peak}"
        );
    }

    #[tokio::test]
    async fn verified_range_is_applied_before_same_holder_stalls() {
        // Oracle: a completed verified range is recorded even if the next
        // request from that holder never resolves. Cancellation must not
        // discard that range's already verified scheduler progress.
        let group = crate::swarm::CHUNK_GROUP_BYTES;
        let blob_size = 3 * group;
        let mut sched = Scheduler::new(
            blob_size,
            vec![
                (
                    "a".into(),
                    HeldRanges::Ranges(vec![(0, group), (2 * group, 3 * group)]),
                ),
                ("b".into(), HeldRanges::Ranges(vec![(group, 2 * group)])),
            ],
        );
        let stalled = Arc::new(tokio::sync::Notify::new());
        {
            let drive = drive_with_accounting(&mut sched, blob_size, |holder, range| {
                let stalled = stalled.clone();
                async move {
                    if holder == 0 && range.start == 2 * group {
                        stalled.notify_one();
                        std::future::pending::<()>().await;
                    }
                    (FetchOutcome::Verified, range.end - range.start)
                }
            });
            tokio::pin!(drive);
            tokio::time::timeout(Duration::from_secs(2), async {
                tokio::select! {
                    _ = &mut drive => panic!("the stalled request must remain pending"),
                    _ = stalled.notified() => {},
                }
            })
            .await
            .expect("the holder's second range must be polled");
        }
        assert!(
            sched
                .provenance
                .iter()
                .any(|line| line == &format!("range 0-{group} <- holder a")),
            "verified progress must not be buffered behind the stalled request: {:?}",
            sched.provenance,
        );
        assert!(!sched.is_complete());
    }

    #[tokio::test]
    async fn verified_completes_and_names_both_holders() {
        let blob_size = 4 * crate::swarm::CHUNK_GROUP_BYTES;
        let mut s = two_complete(blob_size);
        let (stats, provenance) = drive_with_accounting(&mut s, blob_size, |_, _| async {
            (FetchOutcome::Verified, crate::swarm::CHUNK_GROUP_BYTES)
        })
        .await;
        assert!(stats.complete);
        assert_eq!(stats.duplicated_bytes, 0);
        let holders: std::collections::BTreeSet<_> = provenance
            .iter()
            .filter_map(|l| l.rsplit(" <- holder ").next())
            .collect();
        assert!(holders.len() >= 2, "{provenance:?}");
    }

    #[tokio::test]
    async fn bad_group_requeues_to_other_holder() {
        let blob_size = 2 * crate::swarm::CHUNK_GROUP_BYTES;
        let mut s = two_complete(blob_size);
        let mut failed = false;
        let (stats, _) = drive_with_accounting(&mut s, blob_size, |h, r| {
            let out = if h == 0 && !failed {
                failed = true;
                (FetchOutcome::BadGroup, 0)
            } else {
                (FetchOutcome::Verified, r.end - r.start)
            };
            async move { out }
        })
        .await;
        assert!(stats.complete);
    }

    #[tokio::test]
    async fn unavailable_fails_over_and_counts_duplicates() {
        let blob_size = 2 * crate::swarm::CHUNK_GROUP_BYTES;
        let mut s = two_complete(blob_size);
        // Holder 1 always unavailable; every byte must come from holder 0,
        // and each failed attempt's delivered bytes (none here) plus the
        // re-fetch keeps accounting consistent.
        let (stats, _) = drive_with_accounting(&mut s, blob_size, |h, r| async move {
            if h == 1 {
                (FetchOutcome::Unavailable, 0)
            } else {
                (FetchOutcome::Verified, r.end - r.start)
            }
        })
        .await;
        assert!(stats.complete);
        // Endgame duplicate: report full-blob bytes twice, accounting
        // records exactly one extra copy.
        let mut s2 = two_complete(blob_size);
        let (stats2, _) = drive_with_accounting(&mut s2, blob_size, |_, r| async move {
            (FetchOutcome::Verified, (r.end - r.start) * 2)
        })
        .await;
        assert!(stats2.complete);
        assert_eq!(stats2.duplicated_bytes, blob_size);
    }

    #[test]
    fn chunk_mapping_is_group_aligned() {
        let (first, last) =
            byte_range_to_chunks(ByteRange::new(0, crate::swarm::CHUNK_GROUP_BYTES));
        assert_eq!((first, last), (0, 16));
    }
}
