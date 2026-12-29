//! Property-based integration tests for `id_worlds::world::replication_receiver`
//! and `id_worlds::host_migration` (`Refs #20785`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::host::{LifecycleState, WakeMode};
use id_worlds::host_migration::{
    InboundMigrationMarker, MIGRATION_DIR_NAME, MIGRATION_RECEIPT_VERSION, MigrationError,
    MigrationPhase, MigrationReceipt, MigrationRecord, default_export_path, fresh_migration_id,
    inbound_marker_path, migrations_dir, parse_source_key, read_inbound_marker, read_journal_head,
    source_record_path, write_inbound_marker,
};
use id_worlds::world::{
    DurableReceiver, MAX_STAGED_TRANSFER_BYTES, REPLICA_JOURNAL_FILE, ReceiverError,
    SESSION_NONCE_BYTES,
};
use proptest::prelude::*;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> std::io::Result<Self> {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-{prefix}-{pid}-{id}"));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_phase() -> impl Strategy<Value = MigrationPhase> {
    prop_oneof![
        Just(MigrationPhase::Prepared),
        Just(MigrationPhase::TargetCommitted),
        Just(MigrationPhase::Committed),
        Just(MigrationPhase::RolledBack),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `DurableReceiver` initializes cleanly on an empty directory, cleans up
    /// leftover crash-debris scratch files, enforces session preconditions, and
    /// fails closed on corrupt `journal.jsonl` bytes.
    #[test]
    fn prop_durable_receiver_lifecycle_and_corrupt_journal_refusal(
        world_id in arb_slug(),
        pinned_source in any::<[u8; 32]>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        garbage in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assert_eq!(REPLICA_JOURNAL_FILE, "journal.jsonl");
        prop_assert_eq!(MAX_STAGED_TRANSFER_BYTES, 64 * 1024 * 1024);

        let dir = match TempDirGuard::new("repl-recv") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };

        // Leftover crash-debris scratch file must be cleaned on open.
        let installing_path = dir.path().join("journal.jsonl.installing");
        if let Err(err) = fs::write(&installing_path, &garbage) {
            return Err(TestCaseError::fail(format!("write scratch failed: {err}")));
        }

        let mut receiver = match DurableReceiver::open(dir.path(), &world_id, pinned_source) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        prop_assert!(!installing_path.exists());
        prop_assert!(receiver.committed_cursor().is_none());
        prop_assert!(receiver.header_version().is_none());
        prop_assert!(!receiver.session_active());
        prop_assert_eq!(receiver.journal_path(), dir.path().join(REPLICA_JOURNAL_FILE));

        match receiver.read_journal() {
            Ok(bytes) => prop_assert!(bytes.is_empty()),
            Err(err) => return Err(TestCaseError::fail(format!("read_journal failed: {err}"))),
        }

        // Offering frames with no session fails closed with NoSession.
        prop_assert!(matches!(
            receiver.accept_frame(&garbage),
            Err(ReceiverError::NoSession)
        ));

        // Incremental session without a committed base fails closed.
        prop_assert!(matches!(
            receiver.begin_incremental_session(nonce),
            Err(ReceiverError::NoCommittedBase)
        ));

        // Opening and aborting a session toggles session_active cleanly.
        receiver.begin_session(nonce);
        prop_assert!(receiver.session_active());
        receiver.abort_session();
        prop_assert!(!receiver.session_active());
        drop(receiver);

        // Corrupt journal bytes on disk must be refused at open.
        let corrupt_payload = format!("not-a-valid-journal-{}\n", hex_lower(&garbage));
        if let Err(err) = fs::write(dir.path().join(REPLICA_JOURNAL_FILE), corrupt_payload) {
            return Err(TestCaseError::fail(format!("write corrupt journal failed: {err}")));
        }
        let reopened = DurableReceiver::open(dir.path(), &world_id, pinned_source);
        prop_assert!(matches!(reopened, Err(ReceiverError::CorruptReplica(_))));
    }

    /// `host_migration` key parsing, ID generation, and `.migrations/` path
    /// helpers uphold strict hex/path invariants.
    #[test]
    fn prop_host_migration_source_key_and_path_helpers(
        key_bytes in any::<[u8; 32]>(),
        world in arb_slug(),
        bad_len in 0usize..63usize,
    ) {
        prop_assert_eq!(MIGRATION_DIR_NAME, ".migrations");
        prop_assert_eq!(MIGRATION_RECEIPT_VERSION, 1);

        let lower = hex_lower(&key_bytes);
        let upper = lower.to_ascii_uppercase();
        prop_assert_eq!(parse_source_key(&lower).ok(), Some(key_bytes));
        prop_assert_eq!(parse_source_key(&upper).ok(), Some(key_bytes));

        let short = &lower[..bad_len];
        prop_assert!(matches!(
            parse_source_key(short),
            Err(MigrationError::InvalidInput(_))
        ));

        let non_hex = "z".repeat(64);
        prop_assert!(matches!(
            parse_source_key(&non_hex),
            Err(MigrationError::InvalidInput(_))
        ));

        let mid = fresh_migration_id();
        prop_assert_eq!(mid.len(), 32);
        prop_assert!(mid.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let root = Path::new("/tmp/root");
        let mdir = migrations_dir(root);
        prop_assert_eq!(mdir.clone(), root.join(".migrations"));
        let world_json = format!("{world}.json");
        prop_assert_eq!(source_record_path(root, &world), mdir.join(world_json));
        let world_inbound_json = format!("{world}.inbound.json");
        prop_assert_eq!(
            inbound_marker_path(root, &world),
            mdir.join(world_inbound_json)
        );
        prop_assert_eq!(
            default_export_path(root, &world, &mid),
            mdir.join(format!("{world}-{mid}.idexport"))
        );
    }

    /// `InboundMigrationMarker`, `MigrationReceipt`, and `MigrationRecord`
    /// round-trip through JSON with `deny_unknown_fields`, persist atomically
    /// via `write_inbound_marker`/`read_inbound_marker`, and `read_journal_head`
    /// counts newline-delimited entries with exact BLAKE3 parity.
    #[test]
    fn prop_host_migration_marker_persistence_and_journal_head(
        world in arb_slug(),
        key_bytes in any::<[u8; 32]>(),
        head_entries in 1u64..1000u64,
        at_secs in 1_700_000_000u64..2_000_000_000u64,
        committed in any::<bool>(),
        phase in arb_phase(),
        lines in prop::collection::vec("[a-z0-9]{1,20}", 1..=8),
    ) {
        let dir = match TempDirGuard::new("host-mig") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };

        // 1. Journal head newline count + BLAKE3 digest parity.
        let mut journal_bytes = Vec::new();
        for line in &lines {
            journal_bytes.extend_from_slice(line.as_bytes());
            journal_bytes.push(b'\n');
        }
        if let Err(err) = fs::write(dir.path().join(REPLICA_JOURNAL_FILE), &journal_bytes) {
            return Err(TestCaseError::fail(format!("write journal failed: {err}")));
        }
        let (counted, digest) = match read_journal_head(dir.path()) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("read_journal_head failed: {err}"))),
        };
        prop_assert_eq!(counted, u64::try_from(lines.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(digest.clone(), blake3::hash(&journal_bytes).to_hex().to_string());

        // 2. Inbound marker atomic write/read round-trip.
        let mid = fresh_migration_id();
        let source_key = hex_lower(&key_bytes);
        let marker = InboundMigrationMarker {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: mid.clone(),
            world: world.clone(),
            head_entries,
            journal_digest: digest.clone(),
            source_key: source_key.clone(),
            committed,
            at_secs,
        };
        prop_assert!(write_inbound_marker(dir.path(), &marker).is_ok());
        match read_inbound_marker(dir.path(), &world) {
            Ok(Some(loaded)) => prop_assert_eq!(loaded, marker.clone()),
            Ok(None) => return Err(TestCaseError::fail("expected persisted inbound marker")),
            Err(err) => return Err(TestCaseError::fail(format!("read_inbound_marker failed: {err}"))),
        }

        // 3. MigrationRecord & MigrationReceipt JSON round-trip and deny_unknown_fields.
        let receipt = MigrationReceipt {
            version: MIGRATION_RECEIPT_VERSION,
            migration_id: mid.clone(),
            world: world.clone(),
            head_entries,
            journal_digest: digest,
            source_key,
            header_version: 1,
            export_nonce: mid,
            export_path: dir.path().join("export.idexport"),
            source_prior_state: LifecycleState::Asleep,
            source_prior_wake: WakeMode::Operator,
            created_at_secs: at_secs,
        };
        let record = MigrationRecord {
            receipt,
            phase,
            target_root: None,
            actor: "operator".to_owned(),
            updated_at_secs: at_secs,
            last_error: None,
        };
        let rec_json = match serde_json::to_string(&record) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("record serialize failed: {err}"))),
        };
        let rec_back: MigrationRecord = match serde_json::from_str(&rec_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("record deserialize failed: {err}"))),
        };
        prop_assert_eq!(rec_back, record);

        let poisoned = format!(
            "{},\"unknown_field\":true}}",
            &rec_json[..rec_json.len().saturating_sub(1)]
        );
        prop_assert!(serde_json::from_str::<MigrationRecord>(&poisoned).is_err());
    }
}
