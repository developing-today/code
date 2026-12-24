//! IETF `Idempotency-Key` deduplication for mutating routes
//! (#21544, slice: idempotency).
//!
//! The `Idempotency-Key` header (the HTTPAPI working group's
//! idempotency-key draft) lets a client retry a mutating request
//! safely: the first request with a given key executes and its
//! response is recorded; a retry carrying the same key and the same
//! request body replays the recorded response instead of executing
//! twice; the same key with a *different* body is a client error,
//! not a second execution.
//!
//! This module is the reusable store behind that behaviour, in the
//! shape slice 1 of #21544 set with [`crate::problem::Problem`]: the
//! store is transport-free (statuses are `u16`, bodies are bytes),
//! bounded, and deterministic, so route handlers only translate its
//! outcomes into responses. Rollout to every mutating `/api/*` and
//! `/v1/*` route builds on it.
//!
//! Semantics, following the draft:
//!
//! - Keys are scoped: the same key on a different route is a
//!   different request. The scope string is the caller's route
//!   identity (method + path template is a sound choice).
//! - A request fingerprint is the SHA-256 of the request body. A
//!   replay must match the fingerprint of the recorded request.
//! - A key is *in progress* between [`IdempotencyStore::begin`] and
//!   [`IdempotencyStore::complete`]; a concurrent duplicate of an
//!   in-progress request is reported, never executed in parallel.
//! - The store is bounded: past its capacity the oldest entries are
//!   evicted first, so a completed key replayed after eviction
//!   executes again. The bound is the memory guarantee; handlers
//!   that need a longer replay window size the store for it.
//!
//! Oracle: the draft semantics stated above; the tests name them
//! case by case.

use std::collections::{HashMap, VecDeque};

use sha2::{Digest as _, Sha256};

/// The longest key the draft permits (255 characters).
pub const MAX_KEY_LENGTH: usize = 255;

/// A validated `Idempotency-Key` value: 1–=255 printable ASCII
/// characters (`%x21-7E`), no spaces or controls.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IdempotencyKey(String);

/// Why an `Idempotency-Key` value was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// The key is empty.
    Empty,
    /// The key is longer than [`MAX_KEY_LENGTH`] characters.
    TooLong,
    /// The key contains a character outside printable ASCII
    /// (`%x21-7E`).
    InvalidCharacter,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("idempotency key is empty"),
            Self::TooLong => write!(f, "idempotency key exceeds {MAX_KEY_LENGTH} characters"),
            Self::InvalidCharacter => {
                f.write_str("idempotency key contains a character outside %x21-7E")
            }
        }
    }
}

impl std::error::Error for KeyError {}

impl IdempotencyKey {
    /// Validate a raw header value as an idempotency key.
    pub fn parse(raw: &str) -> Result<Self, KeyError> {
        if raw.is_empty() {
            return Err(KeyError::Empty);
        }
        if raw.len() > MAX_KEY_LENGTH && raw.chars().count() > MAX_KEY_LENGTH {
            return Err(KeyError::TooLong);
        }
        if !raw.bytes().all(|byte| (0x21..=0x7E).contains(&byte)) {
            return Err(KeyError::InvalidCharacter);
        }
        Ok(Self(raw.to_owned()))
    }

    /// The key as sent.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A completed response recorded under a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedResponse {
    /// The HTTP status of the first execution.
    pub status: u16,
    /// The response body of the first execution.
    pub body: Vec<u8>,
}

impl RecordedResponse {
    /// Length in bytes of the recorded response body.
    #[must_use]
    pub fn body_len(&self) -> usize {
        self.body.len()
    }
}

/// What [`IdempotencyStore::begin`] decided for one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BeginOutcome {
    /// No record exists: the caller executes the request, then
    /// calls [`IdempotencyStore::complete`] with its response.
    Started,
    /// The request already completed under this key with the same
    /// body: replay this response instead of executing again.
    Replay(RecordedResponse),
    /// The same request (same key, same body) is still executing:
    /// the caller should refuse or ask the client to retry later,
    /// never execute a second copy in parallel.
    InProgress,
    /// The key was already used with a different request body: the
    /// caller should answer a client error (the draft's
    /// fingerprint-mismatch case), never execute.
    FingerprintMismatch,
}

#[derive(Clone, Debug)]
enum EntryState {
    InProgress,
    Completed(RecordedResponse),
}

/// Operational occupancy and outcome telemetry for [`IdempotencyStore`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdempotencyStats {
    /// Total entries currently held (in-progress plus completed).
    pub entries: usize,
    /// Configured maximum number of retained entries.
    pub capacity: usize,
    /// Entries currently awaiting [`IdempotencyStore::complete`] or [`IdempotencyStore::abort`].
    pub in_progress: usize,
    /// Entries holding a recorded response ready for replay.
    pub completed: usize,
    /// Total entries evicted due to capacity pressure.
    pub evictions: u64,
    /// Total completed responses replayed.
    pub replays: u64,
    /// Total requests refused due to body fingerprint mismatch.
    pub fingerprint_mismatches: u64,
    /// Total in-progress entries released via [`IdempotencyStore::abort`].
    pub aborts: u64,
}

#[derive(Clone, Debug)]
struct Entry {
    generation: u64,
    fingerprint: [u8; 32],
    state: EntryState,
}

/// A bounded in-memory `Idempotency-Key` store, keyed by
/// (scope, key). See the module documentation for the semantics.
#[derive(Debug)]
pub struct IdempotencyStore {
    capacity: usize,
    len: usize,
    in_progress: usize,
    next_generation: u64,
    evictions: u64,
    replays: u64,
    fingerprint_mismatches: u64,
    aborts: u64,
    entries: HashMap<String, HashMap<IdempotencyKey, Entry>>,
    /// Insertion order of the live entries, oldest first; the
    /// eviction queue. Each entry carries its monotonic generation so
    /// an aborted-then-retried key is never evicted by a stale queue
    /// item.
    order: VecDeque<(String, IdempotencyKey, u64)>,
}

impl IdempotencyStore {
    /// A store holding at most `capacity` entries. A `capacity` of
    /// `0` is clamped to `1`: a store that holds nothing would
    /// silently disable deduplication.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            len: 0,
            in_progress: 0,
            next_generation: 1,
            evictions: 0,
            replays: 0,
            fingerprint_mismatches: 0,
            aborts: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// How many entries the store currently holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the store holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The maximum number of entries this store retains before evicting
    /// the oldest entry.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Snapshot current occupancy and cumulative deduplication telemetry.
    #[must_use]
    pub fn stats(&self) -> IdempotencyStats {
        IdempotencyStats {
            entries: self.len,
            capacity: self.capacity,
            in_progress: self.in_progress,
            completed: self.len.saturating_sub(self.in_progress),
            evictions: self.evictions,
            replays: self.replays,
            fingerprint_mismatches: self.fingerprint_mismatches,
            aborts: self.aborts,
        }
    }

    /// Number of entries currently executing (`InProgress`).
    #[must_use]
    pub fn in_progress_count(&self) -> usize {
        self.entries
            .values()
            .flat_map(|scoped| scoped.values())
            .filter(|entry| matches!(entry.state, EntryState::InProgress))
            .count()
    }

    /// Number of entries with a recorded completed response.
    #[must_use]
    pub fn completed_count(&self) -> usize {
        self.entries
            .values()
            .flat_map(|scoped| scoped.values())
            .filter(|entry| matches!(entry.state, EntryState::Completed(_)))
            .count()
    }

    /// Whether an entry (in progress or completed) is currently stored for `(scope, key)`.
    #[must_use]
    pub fn contains(&self, scope: &str, key: &IdempotencyKey) -> bool {
        self.entries
            .get(scope)
            .is_some_and(|scoped| scoped.contains_key(key))
    }

    fn fingerprint(request_body: &[u8]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(request_body);
        hasher.finalize().into()
    }

    /// Register the start of a request under `key` in `scope`, or
    /// report why it must not execute (see [`BeginOutcome`]).
    pub fn begin(
        &mut self,
        scope: &str,
        key: &IdempotencyKey,
        request_body: &[u8],
    ) -> BeginOutcome {
        let fingerprint = Self::fingerprint(request_body);
        if let Some(entry) = self.entries.get(scope).and_then(|scoped| scoped.get(key)) {
            if entry.fingerprint != fingerprint {
                self.fingerprint_mismatches = self.fingerprint_mismatches.saturating_add(1);
                return BeginOutcome::FingerprintMismatch;
            }
            return match &entry.state {
                EntryState::InProgress => BeginOutcome::InProgress,
                EntryState::Completed(recorded) => {
                    self.replays = self.replays.saturating_add(1);
                    BeginOutcome::Replay(recorded.clone())
                }
            };
        }
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1);
        let entry = Entry {
            generation,
            fingerprint,
            state: EntryState::InProgress,
        };
        if let Some(scoped) = self.entries.get_mut(scope) {
            scoped.insert(key.clone(), entry);
        } else {
            let mut scoped = HashMap::new();
            scoped.insert(key.clone(), entry);
            self.entries.insert(scope.to_owned(), scoped);
        }
        self.len += 1;
        self.in_progress += 1;
        self.order
            .push_back((scope.to_owned(), key.clone(), generation));
        self.evict_past_capacity();
        BeginOutcome::Started
    }

    /// Record the completed response for a request [`Self::begin`]
    /// started. Returns `false` when no in-progress entry exists
    /// (it was evicted, aborted, or `complete` is called twice): the
    /// response is then simply not recorded, and a later retry
    /// re-executes.
    pub fn complete(
        &mut self,
        scope: &str,
        key: &IdempotencyKey,
        status: u16,
        response_body: Vec<u8>,
    ) -> bool {
        let Some(entry) = self
            .entries
            .get_mut(scope)
            .and_then(|scoped| scoped.get_mut(key))
        else {
            return false;
        };
        if matches!(entry.state, EntryState::Completed(_)) {
            return false;
        }
        entry.state = EntryState::Completed(RecordedResponse {
            status,
            body: response_body,
        });
        self.in_progress = self.in_progress.saturating_sub(1);
        true
    }

    /// Release an in-progress entry when execution fails before a
    /// response can be recorded, allowing the client to retry cleanly
    /// instead of remaining blocked behind [`BeginOutcome::InProgress`].
    /// Returns `false` if the key is absent or already completed.
    pub fn abort(&mut self, scope: &str, key: &IdempotencyKey) -> bool {
        let remove_scope = {
            let Some(scoped) = self.entries.get_mut(scope) else {
                return false;
            };
            if !matches!(
                scoped.get(key).map(|entry| &entry.state),
                Some(EntryState::InProgress)
            ) {
                return false;
            }
            scoped.remove(key);
            scoped.is_empty()
        };
        if remove_scope {
            self.entries.remove(scope);
        }
        self.len = self.len.saturating_sub(1);
        self.in_progress = self.in_progress.saturating_sub(1);
        self.aborts = self.aborts.saturating_add(1);
        self.compact_order_if_needed();
        true
    }

    fn compact_order_if_needed(&mut self) {
        let threshold = self.capacity.saturating_mul(2).max(16);
        if self.order.len() <= threshold {
            return;
        }
        self.order.retain(|(scope, key, generation)| {
            self.entries
                .get(scope)
                .and_then(|scoped| scoped.get(key))
                .is_some_and(|entry| entry.generation == *generation)
        });
    }

    fn evict_past_capacity(&mut self) {
        while self.len > self.capacity {
            let Some((scope, key, generation)) = self.order.pop_front() else {
                break;
            };
            let mut remove_scope = false;
            let evicted = if let Some(scoped) = self.entries.get_mut(&scope) {
                if scoped
                    .get(&key)
                    .is_some_and(|entry| entry.generation == generation)
                {
                    let removed = scoped.remove(&key);
                    remove_scope = scoped.is_empty();
                    removed
                } else {
                    None
                }
            } else {
                None
            };
            if remove_scope {
                self.entries.remove(&scope);
            }
            if let Some(entry) = evicted {
                self.len = self.len.saturating_sub(1);
                if matches!(entry.state, EntryState::InProgress) {
                    self.in_progress = self.in_progress.saturating_sub(1);
                }
                self.evictions = self.evictions.saturating_add(1);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn key(raw: &str) -> IdempotencyKey {
        IdempotencyKey::parse(raw).unwrap()
    }

    #[test]
    fn first_request_starts_and_its_replay_returns_the_recorded_response() {
        let mut store = IdempotencyStore::new(8);
        let key = key("order-123");
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::Started
        );
        assert!(store.complete("POST /v1/orders", &key, 201, b"created".to_vec()));
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::Replay(RecordedResponse {
                status: 201,
                body: b"created".to_vec(),
            })
        );
    }

    #[test]
    fn same_key_with_a_different_body_is_a_fingerprint_mismatch() {
        let mut store = IdempotencyStore::new(8);
        let key = key("order-124");
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body-a"),
            BeginOutcome::Started
        );
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body-b"),
            BeginOutcome::FingerprintMismatch
        );
    }

    #[test]
    fn a_duplicate_of_an_in_progress_request_is_reported_not_started() {
        let mut store = IdempotencyStore::new(8);
        let key = key("order-125");
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::Started
        );
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::InProgress
        );
    }

    #[test]
    fn keys_are_scoped_per_route() {
        let mut store = IdempotencyStore::new(8);
        let key = key("shared-key");
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::Started
        );
        // The same key on a different route is a different request.
        assert_eq!(
            store.begin("POST /v1/refunds", &key, b"body"),
            BeginOutcome::Started
        );
    }

    #[test]
    fn the_store_is_bounded_and_evicts_oldest_first() {
        let mut store = IdempotencyStore::new(2);
        for raw in ["k1", "k2", "k3"] {
            let key = key(raw);
            assert_eq!(store.begin("POST /v1/x", &key, b"b"), BeginOutcome::Started);
            assert!(store.complete("POST /v1/x", &key, 200, b"ok".to_vec()));
        }
        assert_eq!(store.len(), 2);
        // k1 was evicted: its replay starts over instead of replaying.
        assert_eq!(
            store.begin("POST /v1/x", &key("k1"), b"b"),
            BeginOutcome::Started
        );
        // k3 survived eviction and still replays.
        assert!(matches!(
            store.begin("POST /v1/x", &key("k3"), b"b"),
            BeginOutcome::Replay(_)
        ));
    }

    #[test]
    fn completing_an_unknown_or_finished_key_records_nothing() {
        let mut store = IdempotencyStore::new(8);
        let key = key("order-126");
        assert!(!store.complete("POST /v1/orders", &key, 200, b"ok".to_vec()));
        assert_eq!(
            store.begin("POST /v1/orders", &key, b"body"),
            BeginOutcome::Started
        );
        assert!(store.complete("POST /v1/orders", &key, 200, b"ok".to_vec()));
        assert!(!store.complete("POST /v1/orders", &key, 200, b"ok".to_vec()));
    }

    #[test]
    fn key_validation_follows_the_draft_abnf() {
        assert_eq!(IdempotencyKey::parse(""), Err(KeyError::Empty));
        assert_eq!(
            IdempotencyKey::parse(&"a".repeat(MAX_KEY_LENGTH + 1)),
            Err(KeyError::TooLong)
        );
        assert!(IdempotencyKey::parse(&"a".repeat(MAX_KEY_LENGTH)).is_ok());
        assert_eq!(
            IdempotencyKey::parse("has space"),
            Err(KeyError::InvalidCharacter)
        );
        assert_eq!(
            IdempotencyKey::parse("unié"),
            Err(KeyError::InvalidCharacter)
        );
        assert!(IdempotencyKey::parse("V1StGXR8_Z5jdHi6B-myT").is_ok());
        assert_eq!(
            IdempotencyKey::parse(&"é".repeat(MAX_KEY_LENGTH)),
            Err(KeyError::InvalidCharacter)
        );
        assert_eq!(
            IdempotencyKey::parse(&"é".repeat(MAX_KEY_LENGTH + 1)),
            Err(KeyError::TooLong)
        );
    }

    #[test]
    fn abort_releases_in_progress_slot_and_ignores_completed_entries() {
        let mut store = IdempotencyStore::new(2);
        let k1 = key("retryable-1");
        let k2 = key("other-2");
        let k3 = key("other-3");

        assert!(!store.abort("POST /v1/orders", &k1));
        assert_eq!(
            store.begin("POST /v1/orders", &k1, b"body"),
            BeginOutcome::Started
        );
        assert!(store.abort("POST /v1/orders", &k1));
        assert!(store.is_empty());

        // Retrying after abort starts cleanly and is not evicted by the stale queue item.
        assert_eq!(
            store.begin("POST /v1/orders", &k1, b"body"),
            BeginOutcome::Started
        );
        assert!(store.complete("POST /v1/orders", &k1, 201, b"ok".to_vec()));
        // Completed entries cannot be aborted.
        assert!(!store.abort("POST /v1/orders", &k1));

        // Insert k2 (reaches capacity=2) — k1 must remain live despite the earlier aborted queue entry.
        assert_eq!(
            store.begin("POST /v1/orders", &k2, b"b2"),
            BeginOutcome::Started
        );
        assert!(matches!(
            store.begin("POST /v1/orders", &k1, b"body"),
            BeginOutcome::Replay(_)
        ));

        // Insert k3 — now k1 (oldest live entry) is evicted and empty scopes are pruned.
        assert_eq!(
            store.begin("POST /v1/other", &k3, b"b3"),
            BeginOutcome::Started
        );
        assert_eq!(store.len(), 2);
        assert_eq!(store.stats().evictions, 1);
    }

    #[test]
    fn stats_and_queue_compaction_stay_bounded_across_aborts_and_evictions() {
        let mut store = IdempotencyStore::new(2);
        assert_eq!(store.capacity(), 2);
        for i in 0..40 {
            let k = key(&format!("abort-{i}"));
            assert_eq!(
                store.begin("POST /v1/jobs", &k, b"p"),
                BeginOutcome::Started
            );
            assert!(store.abort("POST /v1/jobs", &k));
        }
        assert!(store.is_empty());
        assert!(store.order.len() <= 16);

        let k = key("final");
        assert_eq!(
            store.begin("POST /v1/jobs", &k, b"a"),
            BeginOutcome::Started
        );
        assert_eq!(
            store.begin("POST /v1/jobs", &k, b"b"),
            BeginOutcome::FingerprintMismatch
        );
        assert!(store.complete("POST /v1/jobs", &k, 200, b"done".to_vec()));
        assert!(matches!(
            store.begin("POST /v1/jobs", &k, b"a"),
            BeginOutcome::Replay(_)
        ));
        assert_eq!(
            store.stats(),
            IdempotencyStats {
                entries: 1,
                capacity: 2,
                in_progress: 0,
                completed: 1,
                evictions: 0,
                replays: 1,
                fingerprint_mismatches: 1,
                aborts: 40,
            }
        );
    }

    #[test]
    fn observability_helpers_track_capacity_states_and_recorded_body_len() {
        let clamped = IdempotencyStore::new(0);
        assert_eq!(clamped.capacity(), 1);
        assert!(clamped.is_empty());

        let mut store = IdempotencyStore::new(4);
        assert_eq!(store.capacity(), 4);
        let k1 = key("req-1");
        let k2 = key("req-2");

        assert_eq!(
            store.begin("POST /v1/orders", &k1, b"a"),
            BeginOutcome::Started
        );
        assert_eq!(
            store.begin("POST /v1/orders", &k2, b"b"),
            BeginOutcome::Started
        );
        assert!(store.contains("POST /v1/orders", &k1));
        assert!(!store.contains("POST /v1/refunds", &k1));
        assert_eq!(store.in_progress_count(), 2);
        assert_eq!(store.completed_count(), 0);

        assert!(store.complete("POST /v1/orders", &k1, 201, b"created".to_vec()));
        assert_eq!(store.in_progress_count(), 1);
        assert_eq!(store.completed_count(), 1);

        let BeginOutcome::Replay(recorded) = store.begin("POST /v1/orders", &k1, b"a") else {
            panic!("expected replay for completed key");
        };
        assert_eq!(recorded.body_len(), 7);
    }
}
