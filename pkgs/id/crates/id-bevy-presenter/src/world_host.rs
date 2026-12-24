//! The host posture (design §3, second posture; #13706): the Bevy
//! process also runs the world's append gate and journal.
//!
//! [`EmbeddedHost`] is a hosted world whose journal is a
//! [`JournalStore`] on disk. It is the same kind of thing a presenter
//! joins from outside: a [`JournalSource`], an [`AppendGate`] and a
//! [`HostedWorld`] with grants and admission. Hosting adds lifecycle and
//! nothing else:
//!
//! - **Lifecycle:** [`EmbeddedHost::create`] starts a journal with its
//!   genesis positions, [`EmbeddedHost::open`] resumes a stored one from
//!   its last position, the gate appends durably, and
//!   [`EmbeddedHost::close`] syncs it and stops admitting and appending.
//! - **Admission:** other presenters join through [`listen`] and are
//!   admitted by their v1 device manifest, up to a capacity.
//! - **No back door:** after genesis the only way into the journal is the
//!   gate, and the host's own Bevy side joins through
//!   [`crate::Session::host`], which connects the bridge to this world's
//!   journal and gate exactly as [`crate::Session::join`] connects it to
//!   a remote one. There is no method that writes world state.
//!
//! [`listen`]: crate::remote::listen

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use id_bevy_bridge::{
    AppendGate, GateVerdict, JournalDelta, JournalSource, PositionBatch, judge_intent,
};

use crate::host::{ARENA_HALF_EXTENT, OUTSIDE_ARENA, arena_genesis, outside_arena};
use crate::journal_store::{DEFAULT_COMPACTION_THRESHOLD, JournalStore, StoreError};
use crate::remote::HostedWorld;

/// The gate's reason once the world is closed.
pub const WORLD_CLOSED: &str = "the world is closed";

/// Presenters a world admits unless told otherwise.
pub const DEFAULT_CAPACITY: usize = 8;

/// The rules the world's gate keeps besides the bridge's own (stale
/// intents are always refused).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldRules {
    /// Refuse a position more than this far from the centre on either
    /// axis.
    pub half_extent: Option<f64>,
    /// Refuse any intent that writes one of these predicates.
    pub denied: Vec<String>,
}

impl WorldRules {
    /// The demo arena's rules: stay inside the arena.
    #[must_use]
    pub const fn arena() -> Self {
        Self {
            half_extent: Some(ARENA_HALF_EXTENT),
            denied: Vec::new(),
        }
    }

    /// Whether `predicate` is permitted by these rules (not listed in `denied`).
    #[must_use]
    pub fn allows_predicate(&self, predicate: &str) -> bool {
        !self.denied.iter().any(|denied| denied == predicate)
    }
}

/// How a hosted world treats the presenters that join it.
#[derive(Debug, Clone, PartialEq)]
pub struct HostSettings {
    /// The gate's rules.
    pub rules: WorldRules,
    /// Provider names granted to every presenter, the host's own
    /// included.
    pub granted: Vec<String>,
    /// Most presenters admitted at once, the host's own not counted.
    pub capacity: usize,
    /// Number of durable journal positions retained before snapshot compaction.
    /// Zero disables automatic compaction.
    pub journal_compaction_threshold: usize,
}

impl HostSettings {
    /// The demo arena, granting `granted`.
    #[must_use]
    pub const fn arena(granted: Vec<String>) -> Self {
        Self {
            rules: WorldRules::arena(),
            granted,
            capacity: DEFAULT_CAPACITY,
            journal_compaction_threshold: DEFAULT_COMPACTION_THRESHOLD,
        }
    }

    /// Whether automatic journal snapshot compaction is enabled (`threshold > 0`).
    #[must_use]
    pub const fn compaction_enabled(&self) -> bool {
        self.journal_compaction_threshold > 0
    }
}

#[derive(Debug)]
struct Core {
    /// The open journal; `None` once the world is closed.
    store: Option<JournalStore>,
    /// The journal as it was closed, still readable.
    closed: Vec<PositionBatch>,
    /// Presenters admitted and not yet departed.
    present: usize,
}

impl Core {
    /// The positions presenters may see: only those on disk.
    fn batches(&self) -> &[PositionBatch] {
        self.store
            .as_ref()
            .map_or(self.closed.as_slice(), JournalStore::durable_batches)
    }
}

/// A world hosted in this process, with its journal on disk.
///
/// Intents are group-committed (#21542): each accepted intent is written
/// under the world's lock, then one sync covers every intent written
/// before it started, so presenters submitting at once share an fsync
/// instead of queueing one each. A position still reaches disk before
/// its presenter, or any reader, hears of it. A failed sync rolls back
/// every position it would have covered and each of their presenters is
/// refused.
#[derive(Debug)]
pub struct EmbeddedHost {
    core: Mutex<Core>,
    /// Held by whichever submitter is running the group sync.
    sync: Mutex<()>,
    settings: HostSettings,
}

impl EmbeddedHost {
    const fn with_store(store: JournalStore, settings: HostSettings) -> Self {
        Self {
            core: Mutex::new(Core {
                store: Some(store),
                closed: Vec::new(),
                present: 0,
            }),
            sync: Mutex::new(()),
            settings,
        }
    }

    /// Create a world at `path` whose journal starts with `genesis`, one
    /// position per entry. Fails if `path` exists.
    ///
    /// # Errors
    ///
    /// The journal could not be created or written.
    pub fn create(
        path: &Path,
        genesis: Vec<Vec<JournalDelta>>,
        settings: HostSettings,
    ) -> Result<Self, StoreError> {
        let mut store =
            JournalStore::create_with_threshold(path, settings.journal_compaction_threshold)?;
        for position in genesis {
            store.append(position)?;
            if let Some(error) = store.take_compaction_error() {
                eprintln!("id-bevy-presenter journal compaction deferred: {error}");
            }
        }
        Ok(Self::with_store(store, settings))
    }

    /// Open the world stored at `path`. It resumes from its last
    /// position; see [`JournalStore::open`].
    ///
    /// # Errors
    ///
    /// The journal could not be read or is not whole and ordered.
    pub fn open(path: &Path, settings: HostSettings) -> Result<Self, StoreError> {
        let mut store =
            JournalStore::open_with_threshold(path, settings.journal_compaction_threshold)?;
        if let Err(error) = store.compact_if_needed() {
            eprintln!("id-bevy-presenter journal compaction deferred: {error}");
        }
        Ok(Self::with_store(store, settings))
    }

    /// The demo arena stored at `path`: opened if it exists, otherwise
    /// created with the arena's genesis.
    ///
    /// # Errors
    ///
    /// As [`Self::open`] and [`Self::create`].
    pub fn arena(path: &Path, granted: Vec<String>) -> Result<Self, StoreError> {
        let settings = HostSettings::arena(granted);
        if path.exists() {
            Self::open(path, settings)
        } else {
            Self::create(path, arena_genesis(), settings)
        }
    }

    fn core(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The whole journal.
    #[must_use]
    pub fn journal(&self) -> Vec<PositionBatch> {
        self.core().batches().to_vec()
    }

    /// The last position, if any.
    #[must_use]
    pub fn head(&self) -> Option<u64> {
        self.core().batches().last().map(|batch| batch.position)
    }

    /// Presenters admitted now, the host's own not counted.
    #[must_use]
    pub fn present(&self) -> usize {
        self.core().present
    }

    /// Whether the world has been closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.core().store.is_none()
    }

    /// The immutable host settings configured for this world.
    #[must_use]
    pub const fn settings(&self) -> &HostSettings {
        &self.settings
    }

    /// Maximum remote presenters admitted simultaneously.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.settings.capacity
    }

    /// Remaining presenter admission slots (always `0` once the world is closed).
    #[must_use]
    pub fn remaining_capacity(&self) -> usize {
        let core = self.core();
        if core.store.is_none() {
            0
        } else {
            self.settings.capacity.saturating_sub(core.present)
        }
    }

    /// Whether no additional presenters can currently be admitted.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.remaining_capacity() == 0
    }

    /// Number of durable journal position batches currently visible to presenters.
    #[must_use]
    pub fn batch_count(&self) -> usize {
        self.core().batches().len()
    }

    /// Close the world: sync the journal, then refuse new presenters and
    /// every intent. The journal stays readable. Closing twice is fine.
    ///
    /// # Errors
    ///
    /// The final sync failed. The world is closed all the same.
    pub fn close(&self) -> Result<(), StoreError> {
        let mut core = self.core();
        let Some(store) = core.store.take() else {
            return Ok(());
        };
        core.closed = store.batches().to_vec();
        store.close()
    }
}

impl JournalSource for EmbeddedHost {
    fn read_after(&self, after: Option<u64>, max: usize) -> Vec<PositionBatch> {
        self.core()
            .batches()
            .iter()
            .filter(|batch| after.is_none_or(|after| batch.position > after))
            .take(max)
            .cloned()
            .collect()
    }

    fn pending_after(&self, after: Option<u64>) -> u64 {
        let pending = self
            .core()
            .batches()
            .iter()
            .filter(|batch| after.is_none_or(|after| batch.position > after))
            .count();
        u64::try_from(pending).unwrap_or(u64::MAX)
    }
}

/// The reason a presenter hears when its position's sync failed.
pub const SYNC_FAILED: &str = "the journal could not take it: the sync failed";

impl EmbeddedHost {
    /// Judge `frame` and write it, unsynced, under the world's lock.
    /// Returns the position and the store generation it was written in.
    fn write_intent(&self, frame: &serde_json::Value) -> Result<(u64, u64), GateVerdict> {
        // One lock for the checks and the write, so nothing lands in
        // between and positions stay in order.
        let mut core = self.core();
        let Some(store) = core.store.as_mut() else {
            return Err(GateVerdict::Rejected {
                reason: WORLD_CLOSED.to_owned(),
            });
        };
        let rules = &self.settings.rules;
        if rules
            .half_extent
            .is_some_and(|half_extent| outside_arena(frame, half_extent))
        {
            return Err(GateVerdict::Rejected {
                reason: OUTSIDE_ARENA.to_owned(),
            });
        }
        // Judged against every written position, synced or not: a
        // roll-back drops this one too, so nothing is judged against a
        // position that ends up undone and still survives.
        let delta = judge_intent(store.batches(), &rules.denied, frame)
            .map_err(|reason| GateVerdict::Rejected { reason })?;
        let generation = store.generation();
        store
            .write(vec![delta])
            .map(|position| (position, generation))
            .map_err(|error| GateVerdict::Rejected {
                reason: format!("the journal could not take it: {error}"),
            })
    }

    /// Wait until `position`, written in `generation`, is on disk,
    /// running the group sync if no one else has covered it yet.
    fn await_durable(&self, position: u64, generation: u64) -> GateVerdict {
        let _syncing = self.sync.lock().unwrap_or_else(PoisonError::into_inner);
        let (mark, handle) = {
            let mut core = self.core();
            let Some(store) = core.store.as_mut() else {
                // Closed meanwhile: close synced everything it kept.
                return if core.closed.iter().any(|batch| batch.position == position) {
                    GateVerdict::Accepted { position }
                } else {
                    GateVerdict::Rejected {
                        reason: SYNC_FAILED.to_owned(),
                    }
                };
            };
            if store.generation() != generation {
                return GateVerdict::Rejected {
                    reason: SYNC_FAILED.to_owned(),
                };
            }
            if store.durable_head().is_some_and(|head| head >= position) {
                // An earlier sync or compaction already covered this write.
                return GateVerdict::Accepted { position };
            }
            (store.written_mark(), store.sync_handle())
        };
        // The sync runs without the world's lock, so other presenters keep
        // writing; whatever they write now rides on the next sync.
        let synced = handle.is_ok_and(|file| file.sync_data().is_ok());
        let mut core = self.core();
        let Some(store) = core.store.as_mut() else {
            return if synced {
                GateVerdict::Accepted { position }
            } else {
                GateVerdict::Rejected {
                    reason: SYNC_FAILED.to_owned(),
                }
            };
        };
        if synced {
            store.mark_synced(mark);
            if let Err(error) = store.compact_if_needed() {
                // Compaction is maintenance after the append is durable. A
                // failed replacement must not turn an accepted write into
                // a refusal and invite the presenter to retry it.
                eprintln!("id-bevy-presenter journal compaction deferred: {error}");
            }
            GateVerdict::Accepted { position }
        } else {
            store.roll_back_unsynced(mark);
            GateVerdict::Rejected {
                reason: SYNC_FAILED.to_owned(),
            }
        }
    }
}

impl AppendGate for EmbeddedHost {
    fn submit(&self, frame: &serde_json::Value) -> GateVerdict {
        match self.write_intent(frame) {
            // The position is on disk before the presenter hears of it.
            Ok((position, generation)) => self.await_durable(position, generation),
            Err(verdict) => verdict,
        }
    }
}

impl HostedWorld for EmbeddedHost {
    fn granted(&self) -> Vec<String> {
        self.settings.granted.clone()
    }

    fn admit(&self) -> Result<(), String> {
        let mut core = self.core();
        if core.store.is_none() {
            return Err(WORLD_CLOSED.to_owned());
        }
        if core.present >= self.settings.capacity {
            return Err(format!(
                "the world is full: it admits {} presenters",
                self.settings.capacity
            ));
        }
        core.present += 1;
        Ok(())
    }

    fn depart(&self) {
        let mut core = self.core();
        core.present = core.present.saturating_sub(1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use id_bevy_bridge::{Intent, Proposal};

    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("id-bevy-group-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("world.journal")
    }

    fn world(name: &str) -> (EmbeddedHost, PathBuf) {
        let path = temp_path(name);
        let settings = HostSettings {
            rules: WorldRules::default(),
            granted: Vec::new(),
            capacity: DEFAULT_CAPACITY,
            journal_compaction_threshold: DEFAULT_COMPACTION_THRESHOLD,
        };
        (
            EmbeddedHost::create(&path, Vec::new(), settings).unwrap(),
            path,
        )
    }

    /// A fresh upsert of entity `id`, which nothing has touched.
    fn frame(id: &str) -> serde_json::Value {
        Intent {
            intent_id: 1,
            based_on: None,
            proposal: Proposal::Upsert {
                id: id.to_owned(),
                values: vec![("position".to_owned(), serde_json::json!([1.0, 0.0]))],
            },
        }
        .to_input_frame()
    }

    #[test]
    fn concurrent_intents_all_land_in_order_and_survive_a_reopen() {
        let (host, path) = world("concurrent");
        let host = Arc::new(host);
        // Collected so every thread is running before the first join.
        #[allow(clippy::needless_collect)]
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let host = Arc::clone(&host);
                std::thread::spawn(move || {
                    (0..10)
                        .map(|i| host.submit(&frame(&format!("t{t}-{i}"))))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut positions: Vec<u64> = threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .map(|verdict| match verdict {
                GateVerdict::Accepted { position } => position,
                GateVerdict::Rejected { reason } => panic!("refused: {reason}"),
            })
            .collect();
        positions.sort_unstable();
        assert_eq!(positions, (1..=80).collect::<Vec<u64>>());
        assert_eq!(host.head(), Some(80));
        host.close().unwrap();
        let reopened = JournalStore::open(&path).unwrap();
        assert_eq!(reopened.head(), Some(80));
    }

    #[test]
    fn readers_see_a_position_only_once_it_is_synced() {
        let (host, _path) = world("visible");
        let (position, generation) = host.write_intent(&frame("a")).unwrap();
        assert_eq!(position, 1);
        // Written, not yet synced: no presenter may hear of it.
        assert_eq!(host.head(), None);
        assert_eq!(host.read_after(None, 10), Vec::new());
        assert_eq!(
            host.await_durable(position, generation),
            GateVerdict::Accepted { position }
        );
        assert_eq!(host.head(), Some(1));
        assert_eq!(host.read_after(None, 10).len(), 1);
    }

    #[test]
    fn one_sync_covers_every_position_written_before_it() {
        let (host, _path) = world("covered");
        let (first, generation) = host.write_intent(&frame("a")).unwrap();
        let (second, _) = host.write_intent(&frame("b")).unwrap();
        assert_eq!(
            host.await_durable(second, generation),
            GateVerdict::Accepted { position: second }
        );
        // The first rides on the second's sync.
        assert_eq!(host.head(), Some(second));
        assert_eq!(
            host.await_durable(first, generation),
            GateVerdict::Accepted { position: first }
        );
    }

    #[test]
    fn a_rolled_back_position_is_refused_and_its_number_reused() {
        let (host, path) = world("rollback");
        assert_eq!(
            host.submit(&frame("a")),
            GateVerdict::Accepted { position: 1 }
        );
        let (position, generation) = host.write_intent(&frame("b")).unwrap();
        {
            let mut core = host.core();
            let store = core.store.as_mut().unwrap();
            let mark = store.written_mark();
            store.roll_back_unsynced(mark);
        }
        assert_eq!(
            host.await_durable(position, generation),
            GateVerdict::Rejected {
                reason: SYNC_FAILED.to_owned()
            }
        );
        // The next intent takes the same number, in the new generation.
        assert_eq!(host.submit(&frame("c")), GateVerdict::Accepted { position });
        host.close().unwrap();
        let reopened = JournalStore::open(&path).unwrap();
        assert_eq!(reopened.head(), Some(2));
    }

    #[test]
    fn closing_mid_wait_keeps_what_close_synced() {
        let (host, _path) = world("closing");
        let (position, generation) = host.write_intent(&frame("a")).unwrap();
        host.close().unwrap();
        assert_eq!(
            host.await_durable(position, generation),
            GateVerdict::Accepted { position }
        );
        assert_eq!(host.head(), Some(position));
    }
}

#[cfg(test)]
mod query_tests {
    use super::*;

    #[test]
    fn rules_and_settings_query_helpers_reflect_configuration() {
        let mut rules = WorldRules::arena();
        assert!(rules.allows_predicate("position"));
        rules.denied.push("position".to_owned());
        assert!(!rules.allows_predicate("position"));
        assert!(rules.allows_predicate("name"));

        let mut settings = HostSettings::arena(vec!["render".to_owned()]);
        assert!(settings.compaction_enabled());
        settings.journal_compaction_threshold = 0;
        assert!(!settings.compaction_enabled());
    }

    #[test]
    fn embedded_host_capacity_and_batch_queries_track_lifecycle() {
        let dir = std::env::temp_dir().join(format!(
            "id-bevy-host-queries-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let path = dir.join("world.journal");
        let settings = HostSettings {
            rules: WorldRules::default(),
            granted: vec!["render".to_owned()],
            capacity: 2,
            journal_compaction_threshold: DEFAULT_COMPACTION_THRESHOLD,
        };
        let host_res = EmbeddedHost::create(&path, arena_genesis(), settings);
        assert!(host_res.is_ok());
        if let Ok(host) = host_res {
            assert_eq!(host.capacity(), 2);
            assert_eq!(host.settings().capacity, 2);
            assert_eq!(host.remaining_capacity(), 2);
            assert!(!host.is_full());
            assert_eq!(host.batch_count(), 2);

            assert!(host.admit().is_ok());
            assert_eq!(host.remaining_capacity(), 1);
            assert!(!host.is_full());

            assert!(host.admit().is_ok());
            assert_eq!(host.remaining_capacity(), 0);
            assert!(host.is_full());

            host.depart();
            assert_eq!(host.remaining_capacity(), 1);
            assert!(!host.is_full());

            assert!(host.close().is_ok());
            assert_eq!(host.remaining_capacity(), 0);
            assert!(host.is_full());
            assert_eq!(host.batch_count(), 2);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
