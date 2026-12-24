//! The statistics source for choosing a sync method (IDEA-0208, IDEA-0216,
//! #23010).
//!
//! [`crate::sync_method::choose`] needs three numbers per peer: the chain
//! count `C`, an estimated difference `D` and when the last sync completed.
//! Nothing supplied them, so an initiator could only default to `LogSync`.
//! [`SyncHistory`] is that source, persisted per topic and peer.
//!
//! ## The stated difference estimator
//!
//! Local data alone cannot give the exact difference before a session. The
//! estimator is the peer's observed divergence rate times the time since the
//! last completed sync:
//!
//! - after each completed session the history records the events exchanged
//!   (both directions) and the interval since the previous completion, and
//!   updates an exponentially weighted rate, in events per hour scaled by
//!   [`RATE_SCALE`], with weight [`RATE_WEIGHT_PER_THOUSAND`] on the newest
//!   sample;
//! - the estimate is `ceil(rate * elapsed)`, plus every local event written
//!   since the last sync, which the peer cannot yet have;
//! - with no rate yet (one completed sync), the estimate is the last
//!   session's exchanged count, which errs toward `LogSync` for a busy peer.
//!
//! The estimate is not exact and not a lower bound. It only needs to fall on
//! the right side of the 3.5 percent crossover often enough; a wrong pick
//! costs round trips, never correctness.
//!
//! ## Bounds and persistence
//!
//! The history keeps at most [`MAX_PEERS_PER_HISTORY`] `(topic, peer)` rows
//! and evicts the least recently synced row when full. [`SyncHistory::to_bytes`]
//! and [`SyncHistory::from_bytes`] give a postcard encoding for a store to
//! keep; [`SyncHistory::from_bytes`] drops rows over the bound.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::sync_method::{Estimate, SyncMethod, choose};

/// Fixed-point scale of the stored rate (events per hour times this).
pub const RATE_SCALE: u64 = 1_000;

/// Weight of the newest sample in the rate, in thousandths.
pub const RATE_WEIGHT_PER_THOUSAND: u64 = 300;

/// The most `(topic, peer)` rows a history keeps.
pub const MAX_PEERS_PER_HISTORY: usize = 4_096;

const HOUR_MS: u64 = 3_600_000;
const FORMAT_VERSION: u8 = 1;

/// A topic or peer id, as 32 bytes.
pub type Id32 = [u8; 32];

/// What the history keeps about one peer on one topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerSyncRecord {
    /// When the last session completed, in Unix milliseconds.
    pub last_completed_ms: u64,
    /// Events exchanged in that session, sent plus received.
    pub last_exchanged: u64,
    /// The divergence rate, events per hour times [`RATE_SCALE`]; `None`
    /// until two sessions have completed.
    pub rate_per_hour_scaled: Option<u64>,
    /// Local events written on the topic since the last completed sync.
    pub local_since: u64,
    /// The method the last session ran.
    pub last_method: SyncMethod,
}

/// One completed session, as the history needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletedSession {
    /// When it completed, in Unix milliseconds.
    pub completed_ms: u64,
    /// Events this side sent.
    pub sent: u64,
    /// Events this side received (accepted, duplicate, held or refused).
    pub received: u64,
    /// The method it ran.
    pub method: SyncMethod,
}

/// Per-topic, per-peer sync history and the estimator over it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncHistory {
    rows: BTreeMap<(Id32, Id32), PeerSyncRecord>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Persisted {
    version: u8,
    rows: Vec<(Id32, Id32, PeerSyncRecord)>,
}

/// Why a persisted history did not load.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SyncHistoryError {
    /// The bytes did not decode, or had trailing bytes.
    #[error("malformed sync history")]
    Malformed,
    /// The format version is not one this build reads.
    #[error("unsupported sync history version {0}")]
    UnsupportedVersion(u8),
}

impl SyncHistory {
    /// An empty history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The row for `peer` on `topic`, if it ever completed a sync.
    #[must_use]
    pub fn record(&self, topic: &Id32, peer: &Id32) -> Option<&PeerSyncRecord> {
        self.rows.get(&(*topic, *peer))
    }

    /// How many rows the history keeps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the history is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Count `events` local writes on `topic`; every known peer of the topic
    /// lacks them until its next sync.
    pub fn note_local_writes(&mut self, topic: &Id32, events: u64) {
        for ((row_topic, _), record) in &mut self.rows {
            if row_topic == topic {
                record.local_since = record.local_since.saturating_add(events);
            }
        }
    }

    /// Record a completed session with `peer` on `topic`.
    pub fn complete(&mut self, topic: &Id32, peer: &Id32, session: CompletedSession) {
        let exchanged = session.sent.saturating_add(session.received);
        let key = (*topic, *peer);
        let rate = self.rows.get(&key).and_then(|previous| {
            let interval = session
                .completed_ms
                .checked_sub(previous.last_completed_ms)?;
            if interval == 0 {
                return previous.rate_per_hour_scaled;
            }
            let sample = u64::try_from(
                u128::from(exchanged) * u128::from(HOUR_MS) * u128::from(RATE_SCALE)
                    / u128::from(interval),
            )
            .unwrap_or(u64::MAX);
            Some(previous.rate_per_hour_scaled.map_or(sample, |old| {
                let blended = (u128::from(sample) * u128::from(RATE_WEIGHT_PER_THOUSAND)
                    + u128::from(old) * u128::from(1_000 - RATE_WEIGHT_PER_THOUSAND))
                    / 1_000;
                u64::try_from(blended).unwrap_or(u64::MAX)
            }))
        });
        if !self.rows.contains_key(&key)
            && self.rows.len() >= MAX_PEERS_PER_HISTORY
            && let Some(oldest) = self
                .rows
                .iter()
                .min_by_key(|(row_key, record)| (record.last_completed_ms, **row_key))
                .map(|(row_key, _)| *row_key)
        {
            self.rows.remove(&oldest);
        }
        self.rows.insert(
            key,
            PeerSyncRecord {
                last_completed_ms: session.completed_ms,
                last_exchanged: exchanged,
                rate_per_hour_scaled: rate,
                local_since: 0,
                last_method: session.method,
            },
        );
    }

    /// The estimated difference with `peer` on `topic` at `now_ms`, or
    /// `None` for a peer never synced.
    #[must_use]
    pub fn estimated_difference(&self, topic: &Id32, peer: &Id32, now_ms: u64) -> Option<u64> {
        let record = self.record(topic, peer)?;
        let remote = match record.rate_per_hour_scaled {
            None => record.last_exchanged,
            Some(rate) => {
                let elapsed = now_ms.saturating_sub(record.last_completed_ms);
                let scaled = u128::from(rate) * u128::from(elapsed);
                let divisor = u128::from(HOUR_MS) * u128::from(RATE_SCALE);
                u64::try_from(scaled.div_ceil(divisor)).unwrap_or(u64::MAX)
            }
        };
        Some(remote.saturating_add(record.local_since))
    }

    /// The [`Estimate`] for a session with `peer` on `topic` when the
    /// initiator holds `chains` chains.
    #[must_use]
    pub fn estimate(&self, topic: &Id32, peer: &Id32, chains: u64, now_ms: u64) -> Estimate {
        Estimate {
            chains,
            difference: self
                .estimated_difference(topic, peer, now_ms)
                .unwrap_or(u64::MAX),
            last_completed_sync_ms: self.record(topic, peer).map(|r| r.last_completed_ms),
        }
    }

    /// The method a session with `peer` on `topic` would use now.
    #[must_use]
    pub fn choose(&self, topic: &Id32, peer: &Id32, chains: u64, now_ms: u64) -> SyncMethod {
        choose(&self.estimate(topic, peer, chains, now_ms))
    }

    /// The postcard encoding for a store to keep.
    ///
    /// # Errors
    ///
    /// [`SyncHistoryError::Malformed`] if encoding fails.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SyncHistoryError> {
        let persisted = Persisted {
            version: FORMAT_VERSION,
            rows: self
                .rows
                .iter()
                .map(|((topic, peer), record)| (*topic, *peer, *record))
                .collect(),
        };
        postcard::to_allocvec(&persisted).map_err(|_error| SyncHistoryError::Malformed)
    }

    /// Load a history [`Self::to_bytes`] wrote. Rows over
    /// [`MAX_PEERS_PER_HISTORY`] are dropped, least recently synced first.
    ///
    /// # Errors
    ///
    /// [`SyncHistoryError::Malformed`] or
    /// [`SyncHistoryError::UnsupportedVersion`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SyncHistoryError> {
        let (persisted, rest) = postcard::take_from_bytes::<Persisted>(bytes)
            .map_err(|_error| SyncHistoryError::Malformed)?;
        if !rest.is_empty() {
            return Err(SyncHistoryError::Malformed);
        }
        if persisted.version != FORMAT_VERSION {
            return Err(SyncHistoryError::UnsupportedVersion(persisted.version));
        }
        let mut rows: Vec<_> = persisted.rows;
        rows.sort_by_key(|(topic, peer, record)| {
            (std::cmp::Reverse(record.last_completed_ms), *topic, *peer)
        });
        rows.truncate(MAX_PEERS_PER_HISTORY);
        Ok(Self {
            rows: rows
                .into_iter()
                .map(|(topic, peer, record)| ((topic, peer), record))
                .collect(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const TOPIC: Id32 = [1; 32];
    const PEER: Id32 = [2; 32];

    fn session(completed_ms: u64, exchanged: u64) -> CompletedSession {
        CompletedSession {
            completed_ms,
            sent: exchanged / 2,
            received: exchanged - exchanged / 2,
            method: SyncMethod::Log,
        }
    }

    #[test]
    fn unknown_peers_are_not_bootstrapped_and_get_logsync() {
        let history = SyncHistory::new();
        let estimate = history.estimate(&TOPIC, &PEER, 1_000, 0);
        assert_eq!(estimate.last_completed_sync_ms, None);
        assert_eq!(history.choose(&TOPIC, &PEER, 1_000, 0), SyncMethod::Log);
    }

    #[test]
    fn the_estimate_scales_the_observed_rate_by_elapsed_time() {
        let mut history = SyncHistory::new();
        history.complete(&TOPIC, &PEER, session(0, 40));
        // One completed sync: no rate yet, the last exchange stands in.
        assert_eq!(history.estimated_difference(&TOPIC, &PEER, 5), Some(40));

        // 10 events exchanged over one hour: 10 per hour.
        history.complete(&TOPIC, &PEER, session(HOUR_MS, 10));
        let record = history.record(&TOPIC, &PEER).unwrap();
        assert_eq!(record.rate_per_hour_scaled, Some(10 * RATE_SCALE));
        assert_eq!(
            history.estimated_difference(&TOPIC, &PEER, HOUR_MS),
            Some(0)
        );
        assert_eq!(
            history.estimated_difference(&TOPIC, &PEER, HOUR_MS * 3),
            Some(20)
        );
        // Partial events round up.
        assert_eq!(
            history.estimated_difference(&TOPIC, &PEER, HOUR_MS + 1),
            Some(1)
        );

        // A quiet second hour pulls the rate down by the sample weight.
        history.complete(&TOPIC, &PEER, session(HOUR_MS * 2, 0));
        let rate = history.record(&TOPIC, &PEER).unwrap().rate_per_hour_scaled;
        assert_eq!(
            rate,
            Some(10 * RATE_SCALE * (1_000 - RATE_WEIGHT_PER_THOUSAND) / 1_000)
        );
    }

    #[test]
    fn local_writes_count_until_the_next_sync() {
        let mut history = SyncHistory::new();
        history.complete(&TOPIC, &PEER, session(0, 0));
        history.complete(&TOPIC, &PEER, session(HOUR_MS, 0));
        history.note_local_writes(&TOPIC, 7);
        history.note_local_writes(&[9; 32], 100);
        assert_eq!(
            history.estimated_difference(&TOPIC, &PEER, HOUR_MS * 5),
            Some(7)
        );
        history.complete(&TOPIC, &PEER, session(HOUR_MS * 6, 7));
        assert_eq!(history.record(&TOPIC, &PEER).unwrap().local_since, 0);
    }

    #[test]
    fn the_choice_crosses_from_range_to_log_with_divergence() {
        let mut history = SyncHistory::new();
        history.complete(&TOPIC, &PEER, session(0, 0));
        history.complete(&TOPIC, &PEER, session(HOUR_MS, 10));
        // 1,000 chains: crossover at 35 events.
        assert_eq!(
            history.choose(&TOPIC, &PEER, 1_000, HOUR_MS * 2),
            SyncMethod::Range
        );
        assert_eq!(
            history.choose(&TOPIC, &PEER, 1_000, HOUR_MS * 5),
            SyncMethod::Log
        );
    }

    #[test]
    fn rows_are_bounded_and_survive_persistence() {
        let mut history = SyncHistory::new();
        for index in 0..=MAX_PEERS_PER_HISTORY {
            let mut peer = [0_u8; 32];
            peer[..8].copy_from_slice(&u64::try_from(index).unwrap().to_le_bytes());
            history.complete(&TOPIC, &peer, session(u64::try_from(index).unwrap(), 1));
        }
        assert_eq!(history.len(), MAX_PEERS_PER_HISTORY);
        assert!(
            history.record(&TOPIC, &[0; 32]).is_none(),
            "the oldest row goes first"
        );

        let bytes = history.to_bytes().unwrap();
        assert_eq!(SyncHistory::from_bytes(&bytes).unwrap(), history);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            SyncHistory::from_bytes(&trailing),
            Err(SyncHistoryError::Malformed)
        );
        let mut future = bytes;
        future[0] = 9;
        assert_eq!(
            SyncHistory::from_bytes(&future),
            Err(SyncHistoryError::UnsupportedVersion(9))
        );
    }

    #[test]
    fn serde_json_rejects_unknown_fields_on_sync_history_types() {
        let record_extra = r#"{
            "last_completed_ms": 1000,
            "last_exchanged": 4,
            "rate_per_hour_scaled": null,
            "local_since": 0,
            "last_method": "Bloom",
            "extra_field": true
        }"#;
        assert!(serde_json::from_str::<PeerSyncRecord>(record_extra).is_err());

        let persisted_extra = r#"{
            "version": 1,
            "rows": [],
            "injected_peer": "bad"
        }"#;
        assert!(serde_json::from_str::<Persisted>(persisted_extra).is_err());
    }
}
