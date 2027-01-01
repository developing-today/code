//! Property-based invariant tests for [`id_worlds::world::replication_receiver`].
//!
//! Covers [`DurableReceiver`] fresh-directory open invariants, session-active
//! transitions, `accept_frame` refusal when no session is active, and
//! `begin_incremental_session` refusal without a committed snapshot base.

use std::path::PathBuf;

use id_worlds::world::replication::SESSION_NONCE_BYTES;
use id_worlds::world::replication_receiver::{
    DurableReceiver, MAX_STAGED_TRANSFER_BYTES, REPLICA_DIRECTORY_FILE, REPLICA_JOURNAL_FILE,
    ReceiverError,
};
use proptest::prelude::*;

fn unique_temp_dir(tag: u64) -> PathBuf {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    base.join(format!("id-worlds-repl-recv-{pid}-{tag}"))
}

proptest! {
    #[test]
    fn receiver_constants_are_non_empty_and_bounded(_unit in any::<u8>()) {
        prop_assert!(!REPLICA_JOURNAL_FILE.is_empty());
        prop_assert!(!REPLICA_DIRECTORY_FILE.is_empty());
        prop_assert!(MAX_STAGED_TRANSFER_BYTES > 0);
    }

    #[test]
    fn open_on_empty_dir_starts_inactive_without_committed_cursor(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        world_id in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let dir = unique_temp_dir(tag);
        let opened = DurableReceiver::open(&dir, &world_id, source);
        let _ = std::fs::remove_dir_all(&dir);
        prop_assert!(opened.is_ok());
        if let Ok(receiver) = opened {
            prop_assert_eq!(receiver.committed_cursor(), None);
            prop_assert_eq!(receiver.header_version(), None);
            prop_assert!(!receiver.session_active());
            prop_assert_eq!(receiver.journal_path(), dir.join(REPLICA_JOURNAL_FILE));
        }
    }

    #[test]
    fn accept_frame_without_session_returns_no_session(
        tag in any::<u64>(),
        source in any::<[u8; 32]>(),
        frame in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = unique_temp_dir(tag);
        let opened = DurableReceiver::open(&dir, "world-test", source);
        let _ = std::fs::remove_dir_all(&dir);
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
        let dir = unique_temp_dir(tag);
        let opened = DurableReceiver::open(&dir, "world-test", source);
        let _ = std::fs::remove_dir_all(&dir);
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
        let dir = unique_temp_dir(tag);
        let opened = DurableReceiver::open(&dir, "world-test", source);
        let _ = std::fs::remove_dir_all(&dir);
        prop_assert!(opened.is_ok());
        if let Ok(mut receiver) = opened {
            let err = receiver.begin_incremental_session(nonce).err();
            prop_assert!(matches!(err, Some(ReceiverError::NoCommittedBase)));
            prop_assert!(!receiver.session_active());
        }
    }
}
