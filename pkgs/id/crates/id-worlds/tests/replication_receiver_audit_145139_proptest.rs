//! Property-based audit tests for `id_worlds::world::replication_receiver`
//! (Run 145139, Refs #20785).
//!
//! Exercises public, ungated APIs re-exported through `id_worlds::world`:
//! 1. Fresh `DurableReceiver::open` state invariants, `NoSession` refusal on
//!    arbitrary frame bytes, and `NoCommittedBase` refusal for incremental
//!    sessions before a snapshot commits.
//! 2. `begin_session` / `abort_session` lifecycle invariants across arbitrary
//!    nonce streams without altering committed state.
//! 3. Crash-debris cleanup of leftover `journal.jsonl.installing` and
//!    `directory.jsonl.installing` files on open.
//! 4. `CorruptReplica` refusal when `journal.jsonl` contains malformed bytes,
//!    plus public constant checks (`REPLICA_JOURNAL_FILE`,
//!    `MAX_STAGED_TRANSFER_BYTES`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world::{
    DurableReceiver, MAX_STAGED_TRANSFER_BYTES, REPLICA_JOURNAL_FILE, ReceiverError,
    SESSION_NONCE_BYTES,
};
use proptest::prelude::*;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(tag: &str) -> Result<Self, std::io::Error> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-rr-145139-{tag}-{pid}-{seq}"));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

proptest! {
    #[test]
    fn fresh_receiver_refuses_frames_and_incremental_without_base(
        world_id in "[a-z0-9_-]{1,20}",
        pinned_source in any::<[u8; 32]>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        frame in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let Ok(root) = TempRoot::new("fresh") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let Ok(mut rx) = DurableReceiver::open(root.path(), &world_id, pinned_source) else {
            return Err(TestCaseError::fail("open on fresh dir failed"));
        };

        prop_assert_eq!(rx.committed_cursor(), None);
        prop_assert_eq!(rx.header_version(), None);
        prop_assert!(!rx.session_active());
        prop_assert_eq!(rx.journal_path(), root.path().join(REPLICA_JOURNAL_FILE));
        prop_assert!(matches!(rx.read_journal(), Ok(bytes) if bytes.is_empty()));

        prop_assert!(matches!(
            rx.accept_frame(&frame),
            Err(ReceiverError::NoSession)
        ));
        prop_assert!(matches!(
            rx.begin_incremental_session(nonce),
            Err(ReceiverError::NoCommittedBase)
        ));
        prop_assert!(!rx.session_active());
    }

    #[test]
    fn begin_and_abort_session_cycle_preserves_empty_replica(
        world_id in "[a-z0-9_-]{1,20}",
        pinned_source in any::<[u8; 32]>(),
        nonces in prop::collection::vec(any::<[u8; SESSION_NONCE_BYTES]>(), 1..=8),
        trailing in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let Ok(root) = TempRoot::new("cycle") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let Ok(mut rx) = DurableReceiver::open(root.path(), &world_id, pinned_source) else {
            return Err(TestCaseError::fail("open on fresh dir failed"));
        };

        for nonce in nonces {
            rx.begin_session(nonce);
            prop_assert!(rx.session_active());
            rx.abort_session();
            prop_assert!(!rx.session_active());
            prop_assert!(matches!(
                rx.accept_frame(&trailing),
                Err(ReceiverError::NoSession)
            ));
        }

        prop_assert_eq!(rx.committed_cursor(), None);
        prop_assert_eq!(rx.header_version(), None);
        prop_assert!(matches!(rx.read_journal(), Ok(bytes) if bytes.is_empty()));
    }

    #[test]
    fn open_cleans_up_leftover_installing_debris_and_rejects_corrupt_journal(
        world_id in "[a-z0-9_-]{1,20}",
        pinned_source in any::<[u8; 32]>(),
        debris in prop::collection::vec(any::<u8>(), 0..=64),
        corrupt_tail in "[a-z0-9!?]{1,32}",
    ) {
        let Ok(root_debris) = TempRoot::new("debris") else {
            return Err(TestCaseError::fail("failed to create debris temp root"));
        };
        let j_inst = root_debris.path().join("journal.jsonl.installing");
        let d_inst = root_debris.path().join("directory.jsonl.installing");
        if fs::write(&j_inst, &debris).is_err() || fs::write(&d_inst, &debris).is_err() {
            return Err(TestCaseError::fail("failed to write debris files"));
        }

        let Ok(rx) = DurableReceiver::open(root_debris.path(), &world_id, pinned_source) else {
            return Err(TestCaseError::fail("open with debris failed"));
        };
        prop_assert!(!j_inst.exists());
        prop_assert!(!d_inst.exists());
        prop_assert_eq!(rx.committed_cursor(), None);

        let Ok(root_corrupt) = TempRoot::new("corrupt") else {
            return Err(TestCaseError::fail("failed to create corrupt temp root"));
        };
        let j_path = root_corrupt.path().join(REPLICA_JOURNAL_FILE);
        if fs::write(&j_path, format!("{{not-json:{corrupt_tail}\n")).is_err() {
            return Err(TestCaseError::fail("failed to write corrupt journal"));
        }
        let res = DurableReceiver::open(root_corrupt.path(), &world_id, pinned_source);
        prop_assert!(matches!(res, Err(ReceiverError::CorruptReplica(_))));
    }
}

#[test]
fn receiver_constants_match_documented_contract() {
    assert_eq!(REPLICA_JOURNAL_FILE, "journal.jsonl");
    assert_eq!(MAX_STAGED_TRANSFER_BYTES, 64 * 1024 * 1024);
}
