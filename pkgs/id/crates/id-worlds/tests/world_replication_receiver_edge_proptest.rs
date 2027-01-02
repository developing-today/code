//! Property-based edge-case tests for `id_worlds::world::replication_receiver`
//! session lifecycle guards, malformed frame rejection, and corrupt-replica detection.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world::{DurableReceiver, REPLICA_JOURNAL_FILE, ReceiverError, SESSION_NONCE_BYTES};
use proptest::prelude::*;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(tag: &str) -> Result<Self, std::io::Error> {
        let seq = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "id-worlds-repl-recv-proptest-{tag}-{}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self { path: dir })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn fresh_receiver_enforces_session_and_base_preconditions(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        pinned_source in any::<[u8; 32]>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        raw_frame in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let tmp = TempDirGuard::new("fresh");
        prop_assert!(tmp.is_ok());
        if let Ok(guard) = tmp {
            let opened = DurableReceiver::open(guard.path(), &world_id, pinned_source);
            prop_assert!(opened.is_ok());
            if let Ok(mut recv) = opened {
                prop_assert!(recv.committed_cursor().is_none());
                prop_assert!(recv.header_version().is_none());
                prop_assert!(!recv.session_active());
                prop_assert!(recv.journal_path().ends_with(REPLICA_JOURNAL_FILE));

                // Incremental session without a committed snapshot fails with NoCommittedBase
                let inc = recv.begin_incremental_session(nonce);
                prop_assert!(matches!(inc, Err(ReceiverError::NoCommittedBase)));
                prop_assert!(!recv.session_active());

                // Offering frames without an active session fails with NoSession
                let no_sess = recv.accept_frame(&raw_frame);
                prop_assert!(matches!(no_sess, Err(ReceiverError::NoSession)));

                // Starting a session flips session_active and rejects arbitrary garbage frames
                recv.begin_session(nonce);
                prop_assert!(recv.session_active());
                let bad = recv.accept_frame(&raw_frame);
                prop_assert!(bad.is_err());

                // Aborting clears active session without mutating committed cursor
                recv.abort_session();
                prop_assert!(!recv.session_active());
                prop_assert!(recv.committed_cursor().is_none());
                prop_assert!(recv.header_version().is_none());
            }
        }
    }

    #[test]
    fn corrupt_on_disk_journal_is_refused_at_open(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        pinned_source in any::<[u8; 32]>(),
        corrupt_line in "[a-zA-Z0-9 _-]{1,64}",
    ) {
        let tmp = TempDirGuard::new("corrupt");
        prop_assert!(tmp.is_ok());
        if let Ok(guard) = tmp {
            let journal_path = guard.path().join(REPLICA_JOURNAL_FILE);
            let write_res = std::fs::write(&journal_path, format!("{corrupt_line}\n"));
            prop_assert!(write_res.is_ok());

            let opened = DurableReceiver::open(guard.path(), &world_id, pinned_source);
            prop_assert!(matches!(opened, Err(ReceiverError::CorruptReplica(_))));
        }
    }
}
