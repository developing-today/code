//! Property-based invariant tests for the durable replication receiver.
//!
//! Covers `DurableReceiver` fresh-directory open invariants, session-active
//! transitions, `accept_frame` refusal when no session is active, and
//! `begin_incremental_session` refusal without a committed snapshot base.
//! The `replication_receiver` module itself is private; these use its
//! public re-exports at `id_worlds::world` (which do not include
//! `REPLICA_DIRECTORY_FILE`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world::{
    DurableReceiver, MAX_STAGED_TRANSFER_BYTES, REPLICA_JOURNAL_FILE, ReceiverError,
    SESSION_NONCE_BYTES,
};
use proptest::prelude::*;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(tag: u64) -> Self {
        let seq = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "id-worlds-repl-recv-invariants-{}-{tag}-{seq}",
            std::process::id()
        ));
        // Clear any stale directory a crashed earlier run left at this
        // path, so `open` always sees a fresh replica directory.
        let _ = std::fs::remove_dir_all(&path);
        Self { path }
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
    #[test]
    fn receiver_constants_are_non_empty_and_bounded(_unit in any::<u8>()) {
        prop_assert!(!REPLICA_JOURNAL_FILE.is_empty());
        prop_assert!(MAX_STAGED_TRANSFER_BYTES > 0);
        prop_assert!(SESSION_NONCE_BYTES > 0);
    }

    #[test]
    fn open_on_empty_dir_starts_inactive_without_committed_cursor(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        world_id in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let dir = TempDirGuard::new(tag);
        let opened = DurableReceiver::open(dir.path(), &world_id, source);
        prop_assert!(opened.is_ok());
        if let Ok(receiver) = opened {
            prop_assert_eq!(receiver.committed_cursor(), None);
            prop_assert_eq!(receiver.header_version(), None);
            prop_assert!(!receiver.session_active());
            prop_assert_eq!(
                receiver.journal_path(),
                dir.path().join(REPLICA_JOURNAL_FILE)
            );
        }
    }

    #[test]
    fn accept_frame_without_session_returns_no_session(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        frame in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = TempDirGuard::new(tag);
        let opened = DurableReceiver::open(dir.path(), "world-test", source);
        prop_assert!(opened.is_ok());
        if let Ok(mut receiver) = opened {
            let err = receiver.accept_frame(&frame).err();
            prop_assert!(matches!(err, Some(ReceiverError::NoSession)));
        }
    }

    #[test]
    fn begin_and_abort_session_toggles_session_active(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
    ) {
        let dir = TempDirGuard::new(tag);
        let opened = DurableReceiver::open(dir.path(), "world-test", source);
        prop_assert!(opened.is_ok());
        if let Ok(mut receiver) = opened {
            prop_assert!(!receiver.session_active());
            receiver.begin_session(nonce);
            prop_assert!(receiver.session_active());
            receiver.abort_session();
            prop_assert!(!receiver.session_active());
        }
    }

    #[test]
    fn begin_incremental_without_committed_base_returns_error(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
    ) {
        let dir = TempDirGuard::new(tag);
        let opened = DurableReceiver::open(dir.path(), "world-test", source);
        prop_assert!(opened.is_ok());
        if let Ok(mut receiver) = opened {
            let err = receiver.begin_incremental_session(nonce).err();
            prop_assert!(matches!(err, Some(ReceiverError::NoCommittedBase)));
            prop_assert!(!receiver.session_active());
        }
    }
}
