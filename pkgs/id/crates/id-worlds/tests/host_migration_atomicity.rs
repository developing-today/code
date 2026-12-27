//! Integration and property tests for Q2 live world migration handoff
//! atomicity (#20627).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_worlds::directory::{Actor as DirectoryActor, Directory};
use id_worlds::frames::{read_frame_from, write_frame_to};
#[cfg(unix)]
use id_worlds::host::open_in_root;
use id_worlds::host::{HostFile, HostLifecycle, LifecycleState, Supervisor, WakeMode};
use id_worlds::host_drill;
#[cfg(unix)]
use id_worlds::host_migration::{ApplyOutcome, CommitResult, RollbackResult};
use id_worlds::host_migration::{
    InboundMigrationMarker, MigrationError, MigrationOptions, MigrationPhase, MigrationReceipt,
    apply_offline, apply_to_supervisor, commit_offline, commit_source, migrate_between_roots,
    migrate_between_supervisors, prepare_offline, prepare_source, read_inbound_marker,
    read_journal_head, read_migration_record, record_target_committed, resume_between_roots,
    resume_between_supervisors, rollback_offline, rollback_source, source_record_path,
    write_inbound_marker,
};
#[cfg(unix)]
use id_worlds::host_opener::HostedOpener;
use id_worlds::world::{
    CapabilityBounds, JoinCapability, JournalEntry, MAX_JOURNAL_VERSION, WorldCore, WorldLimits,
    WorldScopes, journal_entry_line,
};
use id_worlds::world_export::{ExportManifest, journal_digest_bytes, verify_export_set};
#[cfg(unix)]
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_limits::RuntimeLimits;
use id_worlds::world_session::{WorldService, encode_hex};
#[cfg(unix)]
use id_worlds::world_storage::JOURNAL_FILE;
use id_worlds::world_store::open_world;
use proptest::prelude::*;
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

#[cfg(unix)]
struct TestRootOpener {
    root: PathBuf,
}

#[cfg(unix)]
impl WorldOpener for TestRootOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if !self.exists(name) {
                if !create {
                    return Ok(None);
                }
                std::fs::create_dir_all(self.root.join(name))?;
            }
            let (service, _) = open_in_root(&self.root, name).await?;
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.root.join(name).join(JOURNAL_FILE).is_file()
    }

    fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| self.exists(&entry.file_name().to_string_lossy()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn durable(&self) -> bool {
        true
    }
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

async fn seed_world_with_grants(
    root: &Path,
    name: &str,
    members: &[(&str, &[&str])],
) -> Vec<(String, JoinCapability)> {
    let dir = root.join(name);
    let (service, _) = open_world(
        &dir,
        name,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |world| WorldService::new(world, None),
    )
    .await
    .unwrap();
    let mut tokens = Vec::new();
    for (member, messages) in members {
        let (_, token) = service
            .world()
            .issue(*member, WorldScopes::GUEST)
            .await
            .unwrap();
        for msg in *messages {
            service.world().chat(token.clone(), *msg).await.unwrap();
        }
        tokens.push(((*member).to_owned(), token));
    }
    service.world().shutdown().await.unwrap();
    tokens
}

async fn seed_world_with_directory_and_grant(root: &Path, name: &str) -> JoinCapability {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let mut core = WorldCore::new(name, WorldLimits::default()).unwrap();
    *core.directory_mut() = Directory::open(&dir.join("directory.jsonl")).unwrap();
    let (credential, _) = core.directory_mut().sign_up("Ann").unwrap();
    let ann = core.directory().account_for(&credential).unwrap();
    core.directory_mut()
        .verify_account(DirectoryActor::Server, &ann)
        .unwrap();
    let (owner, owner_token) = core
        .issue_for_account(
            &credential,
            WorldScopes::ALL,
            CapabilityBounds::default(),
            "Ann",
        )
        .unwrap();
    let digest: [u8; 32] = Sha256::digest(owner_token.expose().as_bytes()).into();
    let entries = [
        JournalEntry::Created {
            world_id: name.to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
        JournalEntry::Issued {
            participant: owner,
            digest: encode_hex(&digest),
            scopes: WorldScopes::ALL.bits(),
            parent: None,
            expires_at: None,
            uses: None,
            used: 0,
            subject: Some(ann),
            issued_at: Some(0),
        },
    ];
    let journal_bytes: Vec<u8> = entries.iter().flat_map(journal_entry_line).collect();
    drop(core);
    std::fs::write(dir.join("journal.jsonl"), journal_bytes).unwrap();

    let (service, _) = open_world(
        &dir,
        name,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |world| WorldService::new(world, None),
    )
    .await
    .unwrap();
    service
        .world()
        .chat(owner_token.clone(), "directory-bound hello")
        .await
        .unwrap();
    service.world().shutdown().await.unwrap();
    owner_token
}

async fn open_supervisor(root: &Path, key: Option<SigningKey>) -> Supervisor {
    let mut sup = Supervisor::open(root).await.unwrap();
    if let Some(k) = key {
        sup.set_signing_key(k);
    }
    sup
}

// Oracle (#20627 Q2 + Q3): a live pinned world migrates atomically to a
// target host with byte-identical journal.jsonl and directory.jsonl, member
// capability grants continue working immediately on target with zero
// separate ACL artefact, target adopts unpinned (pinned == false), and the
// source is archived so it cannot accidentally restart into split-brain.
#[tokio::test]
async fn live_migration_preserves_identity_journal_grants_directory_and_strips_pins() {
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    let owner_token = seed_world_with_directory_and_grant(src_dir.path(), "plaza").await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(7))).await;
    source.set_pinned("plaza", true).unwrap();
    source.set_disk_limit("plaza", Some(10_000_000)).unwrap();
    source.start("plaza", "ops").await.unwrap();

    // Append one more live chat before migrating.
    source
        .live_service("plaza")
        .unwrap()
        .world()
        .chat(owner_token.clone(), "pre-cutover live message")
        .await
        .unwrap();

    let src_journal_before = std::fs::read(src_dir.path().join("plaza/journal.jsonl")).unwrap();
    let src_directory_before = std::fs::read(src_dir.path().join("plaza/directory.jsonl")).unwrap();

    let mut target = open_supervisor(dst_dir.path(), Some(signing_key(9))).await;
    let options = MigrationOptions {
        start_on_target: true,
        export_path: None,
        actor: "ops".to_owned(),
    };
    let outcome = migrate_between_supervisors(&mut source, &mut target, "plaza", &options)
        .await
        .unwrap();

    assert_eq!(outcome.phase, MigrationPhase::Committed);
    assert_eq!(outcome.source_state, LifecycleState::Archived);
    assert_eq!(outcome.target_state, LifecycleState::Live);
    assert!(!outcome.resumed);
    assert_eq!(outcome.receipt.world, "plaza");
    assert_eq!(
        outcome.receipt.journal_digest,
        journal_digest_bytes(&src_journal_before)
    );

    // Byte-exact journal and directory sidecar parity before new target writes.
    assert_eq!(
        std::fs::read(dst_dir.path().join("plaza/journal.jsonl")).unwrap(),
        src_journal_before
    );
    assert_eq!(
        std::fs::read(dst_dir.path().join("plaza/directory.jsonl")).unwrap(),
        src_directory_before
    );

    // Q3 (#20660): operator pins stay home; target record is fresh and unpinned.
    assert!(source.file().worlds["plaza"].pinned);
    assert!(!target.file().worlds["plaza"].pinned);
    assert_eq!(target.file().worlds["plaza"].wake, WakeMode::Connect);

    // Member grant travels inside signed set and works immediately on live target.
    target
        .live_service("plaza")
        .unwrap()
        .world()
        .chat(owner_token, "post-cutover message on target")
        .await
        .unwrap();

    // Source is archived and refuses direct restart (split-brain prevention).
    assert_eq!(
        source.file().worlds["plaza"].state,
        LifecycleState::Archived
    );
    assert!(source.live_service("plaza").is_none());
    let restart_err = source.start("plaza", "ops").await.unwrap_err();
    assert!(
        format!("{restart_err:#}").contains("archived"),
        "expected archived refusal, got: {restart_err:#}"
    );

    // HostLifecycle wake-on-connect also refuses archived source.
    let lifecycle = HostLifecycle::open(src_dir.path()).unwrap();
    assert!(lifecycle.admit_wake("plaza").is_err());

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
}

// Oracle (#20627 Q2 cutover head): once Phase 1 drains the live source, any
// previously cloned WorldHandle cannot append mutations; the journal head
// on disk matches the signed MigrationReceipt byte-for-byte, and wake mode
// is fenced to Operator while Prepared.
#[tokio::test]
async fn zero_post_quiesce_writes_after_phase1_drain() {
    let src_dir = TempDir::new().unwrap();
    let tokens = seed_world_with_grants(src_dir.path(), "alpha", &[("ann", &["before"])]).await;
    let ann_token = tokens[0].1.clone();

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(11))).await;
    source.start("alpha", "ops").await.unwrap();

    // Hold a live WorldHandle cloned before Phase 1 begins.
    let cloned_handle = source.live_service("alpha").unwrap().world().clone();
    let receipt = prepare_source(&mut source, "alpha", None, "ops")
        .await
        .unwrap();

    // Any post-quiesce mutation attempt on the cloned handle fails immediately.
    let post_write = cloned_handle
        .chat(ann_token, "must not land after drain")
        .await;
    assert!(
        post_write.is_err(),
        "cloned handle must not mutate journal after Phase 1 drain"
    );

    let (entries, digest) = read_journal_head(&src_dir.path().join("alpha")).unwrap();
    assert_eq!(entries, receipt.head_entries);
    assert_eq!(digest, receipt.journal_digest);
    assert_eq!(source.file().worlds["alpha"].state, LifecycleState::Asleep);
    assert_eq!(source.file().worlds["alpha"].wake, WakeMode::Operator);
    assert_eq!(receipt.source_prior_state, LifecycleState::Live);
    assert_eq!(receipt.source_prior_wake, WakeMode::Connect);

    // Wake-on-connect is fenced while Prepared.
    let lifecycle = HostLifecycle::open(src_dir.path()).unwrap();
    assert!(lifecycle.admit_wake("alpha").is_err());

    source.shutdown().await.unwrap();
}

// Oracle (#20627 Q1 + Q2): target collision is ALWAYS rejected (both for
// different resident content AND identical resident content lacking a
// matching migration_id marker), leaving target byte-identical and rolling
// back a Live source to Live (and keeping an Asleep source Asleep) with
// zero data loss and all pins/limits/wake preserved.
#[tokio::test]
async fn target_collision_refuses_and_rolls_back_live_and_asleep_sources() {
    // Case A: Live source collides with different resident world on target.
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    let src_tokens = seed_world_with_grants(src_dir.path(), "w", &[("ann", &["src msg"])]).await;
    seed_world_with_grants(dst_dir.path(), "w", &[("bob", &["resident target msg"])]).await;

    let target_journal_before = std::fs::read(dst_dir.path().join("w/journal.jsonl")).unwrap();
    let source_journal_before = std::fs::read(src_dir.path().join("w/journal.jsonl")).unwrap();

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(21))).await;
    source.set_pinned("w", true).unwrap();
    source.set_disk_limit("w", Some(5_000_000)).unwrap();
    source.start("w", "ops").await.unwrap();

    let mut target = open_supervisor(dst_dir.path(), Some(signing_key(22))).await;
    let err = migrate_between_supervisors(
        &mut source,
        &mut target,
        "w",
        &MigrationOptions {
            start_on_target: true,
            export_path: None,
            actor: "ops".to_owned(),
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, MigrationError::Collision { .. }),
        "expected Collision, got: {err:?}"
    );

    // Target journal is byte-identical; source rolled back cleanly to Live.
    assert_eq!(
        std::fs::read(dst_dir.path().join("w/journal.jsonl")).unwrap(),
        target_journal_before
    );
    assert!(read_inbound_marker(dst_dir.path(), "w").unwrap().is_none());
    assert_eq!(source.file().worlds["w"].state, LifecycleState::Live);
    assert!(source.file().worlds["w"].pinned);
    assert_eq!(source.file().worlds["w"].wake, WakeMode::Connect);
    assert_eq!(source.file().worlds["w"].disk_limit_bytes, Some(5_000_000));
    assert_eq!(
        std::fs::read(src_dir.path().join("w/journal.jsonl")).unwrap(),
        source_journal_before
    );
    assert_eq!(
        read_migration_record(src_dir.path(), "w")
            .unwrap()
            .unwrap()
            .phase,
        MigrationPhase::RolledBack
    );
    // Source still accepts live writes after rollback.
    source
        .live_service("w")
        .unwrap()
        .world()
        .chat(src_tokens[0].1.clone(), "still live after rollback")
        .await
        .unwrap();

    // Case B: Identical journal bytes already resident on target WITHOUT a
    // matching migration_id marker is STILL rejected as a Q1 collision.
    let dst_same = TempDir::new().unwrap();
    std::fs::create_dir_all(dst_same.path().join("w/modules")).unwrap();
    let cur_src_journal = std::fs::read(src_dir.path().join("w/journal.jsonl")).unwrap();
    std::fs::write(dst_same.path().join("w/journal.jsonl"), &cur_src_journal).unwrap();
    let mut target_same = open_supervisor(dst_same.path(), Some(signing_key(23))).await;

    let err_same = migrate_between_supervisors(
        &mut source,
        &mut target_same,
        "w",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err_same, MigrationError::Collision { .. }));
    assert_eq!(source.file().worlds["w"].state, LifecycleState::Live);
    assert_eq!(
        std::fs::read(dst_same.path().join("w/journal.jsonl")).unwrap(),
        cur_src_journal
    );

    // Case C: Asleep source colliding with target stays Asleep (never
    // spuriously started to Live).
    source.stop("w", "ops").await.unwrap();
    assert_eq!(source.file().worlds["w"].state, LifecycleState::Asleep);
    let err_asleep =
        migrate_between_supervisors(&mut source, &mut target, "w", &MigrationOptions::default())
            .await
            .unwrap_err();
    assert!(matches!(err_asleep, MigrationError::Collision { .. }));
    assert_eq!(source.file().worlds["w"].state, LifecycleState::Asleep);
    assert_eq!(source.file().worlds["w"].wake, WakeMode::Connect);

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
    target_same.shutdown().await.unwrap();
}

// Oracle (#18856 + #20627): target deletion tombstone covering head_entries
// rejects migration with MigrationError::Tombstoned, leaves target clean,
// and rolls source back to Live.
#[tokio::test]
async fn target_tombstone_refuses_and_rolls_back_source() {
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "doomed", &[("ann", &["m1"])]).await;
    seed_world_with_grants(
        dst_dir.path(),
        "doomed",
        &[("ann", &["m1", "m2", "m3", "m4"])],
    )
    .await;

    let dst_key = signing_key(31);
    host_drill::delete_world(dst_dir.path(), "doomed", &dst_key, 1_700_000_000)
        .await
        .unwrap();

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(32))).await;
    source.start("doomed", "ops").await.unwrap();
    let mut target = open_supervisor(dst_dir.path(), Some(dst_key)).await;

    let err = migrate_between_supervisors(
        &mut source,
        &mut target,
        "doomed",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, MigrationError::Tombstoned { .. }),
        "expected Tombstoned, got: {err:?}"
    );
    assert!(!dst_dir.path().join("doomed").exists());
    assert!(!target.file().worlds.contains_key("doomed"));
    assert!(
        read_inbound_marker(dst_dir.path(), "doomed")
            .unwrap()
            .is_none()
    );
    assert_eq!(source.file().worlds["doomed"].state, LifecycleState::Live);

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
}

// Oracle (#20627 + unsigned manifest hardening): tampered payload, truncated
// archive, wrong pinned source_key, and forged unsigned manifest.journal_digest
// are ALL rejected before leaving any debris on target, and source rolls back
// cleanly to Live.
#[tokio::test]
async fn tampered_truncated_wrong_key_and_forged_digest_exports_rejected() {
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "vault", &[("ann", &["secret"])]).await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(41))).await;
    source.start("vault", "ops").await.unwrap();
    let receipt = prepare_source(&mut source, "vault", None, "ops")
        .await
        .unwrap();
    let good_bytes = std::fs::read(&receipt.export_path).unwrap();

    let mut target = open_supervisor(dst_dir.path(), Some(signing_key(42))).await;
    let scratch = TempDir::new().unwrap();

    // (a) Byte-tampered signed frame.
    let tampered_path = scratch.path().join("tampered.idexport");
    let mut tampered_bytes = good_bytes.clone();
    let mid = tampered_bytes.len() / 2;
    tampered_bytes[mid] ^= 0xFF;
    std::fs::write(&tampered_path, &tampered_bytes).unwrap();
    let mut r_tampered = receipt.clone();
    r_tampered.export_path = tampered_path;
    assert!(
        apply_to_supervisor(&mut target, &r_tampered, false, "ops")
            .await
            .is_err()
    );

    // (b) Truncated export file.
    let truncated_path = scratch.path().join("truncated.idexport");
    std::fs::write(&truncated_path, &good_bytes[..good_bytes.len() / 2]).unwrap();
    let mut r_trunc = receipt.clone();
    r_trunc.export_path = truncated_path;
    assert!(
        apply_to_supervisor(&mut target, &r_trunc, false, "ops")
            .await
            .is_err()
    );

    // (c) Wrong pinned source_key.
    let mut r_wrong_key = receipt.clone();
    r_wrong_key.source_key = encode_hex(signing_key(99).verifying_key().as_bytes());
    assert!(
        apply_to_supervisor(&mut target, &r_wrong_key, false, "ops")
            .await
            .is_err()
    );

    // (d) Forged unsigned ExportManifest::journal_digest with valid signed frames intact.
    let forged_path = scratch.path().join("forged_digest.idexport");
    let mut cursor = std::io::Cursor::new(&good_bytes);
    let manifest_frame = read_frame_from(&mut cursor).await.unwrap().unwrap();
    let mut manifest: ExportManifest = serde_json::from_slice(&manifest_frame).unwrap();
    let forged_digest = "0".repeat(64);
    manifest.journal_digest.clone_from(&forged_digest);
    let mut rebuilt = Vec::new();
    write_frame_to(&mut rebuilt, &serde_json::to_vec(&manifest).unwrap())
        .await
        .unwrap();
    while let Some(frame) = read_frame_from(&mut cursor).await.unwrap() {
        write_frame_to(&mut rebuilt, &frame).await.unwrap();
    }
    std::fs::write(&forged_path, &rebuilt).unwrap();

    // Direct world_export::verify_export_set must reject forged manifest.journal_digest
    // BEFORE touching target disk (T1, kills M2).
    let pinned_key = *signing_key(41).verifying_key().as_bytes();
    let verify_err = verify_export_set(&mut rebuilt.as_slice(), pinned_key)
        .await
        .unwrap_err();
    assert!(
        format!("{verify_err:#}").contains("journal digest"),
        "verify_export_set must reject forged journal_digest directly, got: {verify_err:#}"
    );

    // Direct world_export::import_world_from_file must ALSO reject the forged manifest digest.
    let direct_dest = scratch.path().join("direct_dest");
    let direct_err =
        id_worlds::world_export::import_world_from_file(&forged_path, &direct_dest, pinned_key)
            .await
            .unwrap_err();
    assert!(
        format!("{direct_err:#}").contains("journal digest"),
        "expected digest mismatch in world_export, got: {direct_err:#}"
    );
    assert!(!direct_dest.exists());

    // And migration apply_to_supervisor rejects even if receipt were mutated to match forged digest.
    let mut r_forged = receipt.clone();
    r_forged.export_path = forged_path;
    r_forged.journal_digest = forged_digest;
    assert!(
        apply_to_supervisor(&mut target, &r_forged, false, "ops")
            .await
            .is_err()
    );

    // Target has ZERO debris after all 4 failures.
    assert!(!dst_dir.path().join("vault").exists());
    assert!(!dst_dir.path().join(".vault.importing").exists());
    assert!(!target.file().worlds.contains_key("vault"));
    assert!(
        read_inbound_marker(dst_dir.path(), "vault")
            .unwrap()
            .is_none()
    );

    // Roll back source cleanly to Live.
    let rb = rollback_source(&mut source, "vault", &receipt.journal_digest, true, "ops")
        .await
        .unwrap();
    assert_eq!(rb.state, LifecycleState::Live);
    assert_eq!(source.file().worlds["vault"].state, LifecycleState::Live);
    assert_eq!(source.file().worlds["vault"].wake, WakeMode::Connect);

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
}

// Oracle (#20627 Q2 crash-recovery resume): resume_between_supervisors
// recovers cleanly from (a) crash after Phase 1, (b) crash mid-Phase 2 with
// orphaned .<world>.importing, (c) crash between Phase 2 and Phase 3 (asleep
// target), (d) crash between Phase 2 and Phase 3 AFTER target started and
// accepted new live writes, (e) double resume idempotency, and (f) STILL
// refuses a genuine Q1 collision without archiving the source.
#[tokio::test]
async fn crash_recovery_idempotent_resume_across_all_boundaries() {
    let opts_live = MigrationOptions {
        start_on_target: true,
        export_path: None,
        actor: "ops".to_owned(),
    };

    // (a) Crash after Phase 1 before Phase 2.
    {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        seed_world_with_grants(src.path(), "c1", &[("ann", &["p1"])]).await;
        let mut s = open_supervisor(src.path(), Some(signing_key(51))).await;
        s.start("c1", "ops").await.unwrap();
        prepare_source(&mut s, "c1", None, "ops").await.unwrap();

        let mut t = open_supervisor(dst.path(), Some(signing_key(52))).await;
        let out = resume_between_supervisors(&mut s, &mut t, "c1", &opts_live)
            .await
            .unwrap();
        assert!(out.resumed);
        assert_eq!(out.source_state, LifecycleState::Archived);
        assert_eq!(out.target_state, LifecycleState::Live);
        s.shutdown().await.unwrap();
        t.shutdown().await.unwrap();
    }

    // (b) Crash mid-Phase 2 leaving orphaned .<world>.importing.
    {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        seed_world_with_grants(src.path(), "c2", &[("ann", &["p2"])]).await;
        let mut s = open_supervisor(src.path(), Some(signing_key(53))).await;
        prepare_source(&mut s, "c2", None, "ops").await.unwrap();

        let orphan = dst.path().join(".c2.importing");
        std::fs::create_dir_all(&orphan).unwrap();
        std::fs::write(orphan.join("partial"), b"debris").unwrap();

        let mut t = open_supervisor(dst.path(), Some(signing_key(54))).await;
        let out = resume_between_supervisors(&mut s, &mut t, "c2", &opts_live)
            .await
            .unwrap();
        assert!(out.resumed);
        assert!(!orphan.exists());
        assert_eq!(out.source_state, LifecycleState::Archived);
        assert_eq!(out.target_state, LifecycleState::Live);
        s.shutdown().await.unwrap();
        t.shutdown().await.unwrap();
    }

    // (c) Crash between Phase 2 (asleep target) and Phase 3 commit.
    {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        seed_world_with_grants(src.path(), "c3", &[("ann", &["p3"])]).await;
        let mut s = open_supervisor(src.path(), Some(signing_key(55))).await;
        let receipt = prepare_source(&mut s, "c3", None, "ops").await.unwrap();
        let mut t = open_supervisor(dst.path(), Some(signing_key(56))).await;
        apply_to_supervisor(&mut t, &receipt, false, "ops")
            .await
            .unwrap();
        // Simulated crash before commit_source: source is still Asleep!
        assert_eq!(s.file().worlds["c3"].state, LifecycleState::Asleep);

        let out = resume_between_supervisors(&mut s, &mut t, "c3", &MigrationOptions::default())
            .await
            .unwrap();
        assert!(out.resumed);
        assert_eq!(out.source_state, LifecycleState::Archived);
        assert_eq!(out.target_state, LifecycleState::Asleep);
        s.shutdown().await.unwrap();
        t.shutdown().await.unwrap();
    }

    // (d) & (e) Crash between Phase 2 (started target accepting NEW live
    // writes!) and Phase 3 commit, followed by double-resume idempotency.
    {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        let tokens = seed_world_with_grants(src.path(), "c4", &[("ann", &["p4"])]).await;
        let mut s = open_supervisor(src.path(), Some(signing_key(57))).await;
        let receipt = prepare_source(&mut s, "c4", None, "ops").await.unwrap();
        let mut t = open_supervisor(dst.path(), Some(signing_key(58))).await;
        apply_to_supervisor(&mut t, &receipt, true, "ops")
            .await
            .unwrap();

        // Target advances past the receipt head with new live writes before crash recovery!
        t.live_service("c4")
            .unwrap()
            .world()
            .chat(tokens[0].1.clone(), "live write 1 on target")
            .await
            .unwrap();
        t.live_service("c4")
            .unwrap()
            .world()
            .chat(tokens[0].1.clone(), "live write 2 on target")
            .await
            .unwrap();
        let (advanced_entries, advanced_digest) =
            read_journal_head(&dst.path().join("c4")).unwrap();
        assert!(
            advanced_entries > receipt.head_entries,
            "expected target journal to advance past {}, got {advanced_entries}",
            receipt.head_entries
        );
        assert_ne!(advanced_digest, receipt.journal_digest);

        let out1 = resume_between_supervisors(&mut s, &mut t, "c4", &opts_live)
            .await
            .unwrap();
        assert!(out1.resumed);
        assert_eq!(out1.source_state, LifecycleState::Archived);
        assert_eq!(out1.target_state, LifecycleState::Live);

        // Double resume on Committed is an idempotent Ok no-op.
        let out2 = resume_between_supervisors(&mut s, &mut t, "c4", &opts_live)
            .await
            .unwrap();
        assert!(out2.resumed);
        assert_eq!(out2.phase, MigrationPhase::Committed);
        assert_eq!(out2.source_state, LifecycleState::Archived);
        assert_eq!(out2.target_state, LifecycleState::Live);
        let (entries_after, digest_after) = read_journal_head(&dst.path().join("c4")).unwrap();
        assert_eq!(entries_after, advanced_entries);
        assert_eq!(digest_after, advanced_digest);

        s.shutdown().await.unwrap();
        t.shutdown().await.unwrap();
    }

    // (f) Resume against a resident target world WITHOUT matching migration_id
    // inbound marker is a genuine Q1 collision — refuses and NEVER archives source.
    {
        let src = TempDir::new().unwrap();
        let dst = TempDir::new().unwrap();
        seed_world_with_grants(src.path(), "c5", &[("ann", &["src"])]).await;
        seed_world_with_grants(dst.path(), "c5", &[("bob", &["resident"])]).await;
        let mut s = open_supervisor(src.path(), Some(signing_key(59))).await;
        prepare_source(&mut s, "c5", None, "ops").await.unwrap();
        let mut t = open_supervisor(dst.path(), Some(signing_key(60))).await;

        let err = resume_between_supervisors(&mut s, &mut t, "c5", &MigrationOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, MigrationError::Collision { .. }));
        assert_eq!(s.file().worlds["c5"].state, LifecycleState::Asleep);
        s.shutdown().await.unwrap();
        t.shutdown().await.unwrap();
    }
}

// Oracle (#20627 safety guards): Archived/unknown sources are refused,
// active Prepared migration blocks concurrent fresh prepare, rollback after
// commit is refused (preventing split-brain revival), and a rollback restart
// failure returns RollbackFailed while keeping the source safely Asleep and
// recoverable once the obstacle (disk limit) is lifted.
#[tokio::test]
async fn invalid_states_and_safety_guards() {
    let src = TempDir::new().unwrap();
    let dst = TempDir::new().unwrap();
    seed_world_with_grants(src.path(), "archived_w", &[("ann", &["a"])]).await;
    seed_world_with_grants(src.path(), "busy_w", &[("ann", &["b"])]).await;
    seed_world_with_grants(src.path(), "limited_w", &[("ann", &["c"])]).await;
    seed_world_with_grants(dst.path(), "limited_w", &[("bob", &["collide"])]).await;

    let mut source = open_supervisor(src.path(), Some(signing_key(61))).await;
    let mut target = open_supervisor(dst.path(), Some(signing_key(62))).await;

    // Unknown world refused.
    assert!(matches!(
        prepare_source(&mut source, "missing", None, "ops")
            .await
            .unwrap_err(),
        MigrationError::UnknownWorld { .. }
    ));

    // Archived source refused before any state change.
    source.archive("archived_w", "ops").unwrap();
    assert!(matches!(
        prepare_source(&mut source, "archived_w", None, "ops")
            .await
            .unwrap_err(),
        MigrationError::InvalidState {
            state: LifecycleState::Archived,
            ..
        }
    ));

    // Active Prepared migration blocks concurrent fresh prepare.
    let receipt = prepare_source(&mut source, "busy_w", None, "ops")
        .await
        .unwrap();
    assert!(matches!(
        prepare_source(&mut source, "busy_w", None, "ops")
            .await
            .unwrap_err(),
        MigrationError::PendingMigrationExists {
            phase: MigrationPhase::Prepared,
            ..
        }
    ));

    // Complete commit, then assert rollback after commit is refused.
    apply_to_supervisor(&mut target, &receipt, false, "ops")
        .await
        .unwrap();
    let committed = commit_source(
        &mut source,
        "busy_w",
        &receipt.journal_digest,
        receipt.head_entries,
        "ops",
    )
    .unwrap();
    assert!(!committed.already_committed);
    // Idempotent second commit returns already_committed = true.
    let committed_again = commit_source(
        &mut source,
        "busy_w",
        &receipt.journal_digest,
        receipt.head_entries,
        "ops",
    )
    .unwrap();
    assert!(committed_again.already_committed);

    assert!(matches!(
        rollback_source(&mut source, "busy_w", &receipt.journal_digest, true, "ops")
            .await
            .unwrap_err(),
        MigrationError::AlreadyCommitted { .. }
    ));

    // RollbackFailed when live source has disk_limit below its journal size:
    // Phase 2 collides, Phase 3b rollback cannot restart while over limit,
    // source stays safely Asleep/Prepared with last_error, and succeeds after
    // operator lifts disk limit.
    source.start("limited_w", "ops").await.unwrap();
    source.set_disk_limit("limited_w", Some(1)).unwrap();
    let rb_err = migrate_between_supervisors(
        &mut source,
        &mut target,
        "limited_w",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(rb_err, MigrationError::RollbackFailed { .. }),
        "expected RollbackFailed, got: {rb_err:?}"
    );
    assert_eq!(
        source.file().worlds["limited_w"].state,
        LifecycleState::Asleep
    );
    let rec = read_migration_record(src.path(), "limited_w")
        .unwrap()
        .unwrap();
    assert_eq!(rec.phase, MigrationPhase::Prepared);
    assert!(rec.last_error.is_some());

    // Lifting the disk limit lets rollback succeed cleanly back to Live.
    source.set_disk_limit("limited_w", None).unwrap();
    let recovered = rollback_source(
        &mut source,
        "limited_w",
        &rec.receipt.journal_digest,
        true,
        "ops",
    )
    .await
    .unwrap();
    assert_eq!(recovered.state, LifecycleState::Live);
    assert_eq!(
        source.file().worlds["limited_w"].state,
        LifecycleState::Live
    );

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
}

// Oracle (#20627 control socket + NodeControl wake fence): two live hosts
// serving Unix host.sock execute MigratePrepare -> Import -> Start ->
// MigrateCommit (and collision -> MigrateRollback) end-to-end; and
// NodeControl (id serve --world-host) fences wake-on-connect while Prepared
// so concurrent client sessions cannot reopen the source during handoff.
#[cfg(unix)]
#[tokio::test]
async fn control_socket_two_root_live_migration_and_node_control_fence() {
    use id_worlds::host_control::{ControlRequest, bind, request, serve};
    use id_worlds::node_control::NodeControl;

    // Part A: Two running Supervisor daemons over Unix host.sock.
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    let staging = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "sock_w", &[("ann", &["over socket"])]).await;
    seed_world_with_grants(src_dir.path(), "sock_rb", &[("ann", &["rollback me"])]).await;
    seed_world_with_grants(dst_dir.path(), "sock_rb", &[("bob", &["already here"])]).await;

    let mut src_sup = open_supervisor(src_dir.path(), Some(signing_key(71))).await;
    src_sup.start("sock_w", "ops").await.unwrap();
    src_sup.start("sock_rb", "ops").await.unwrap();
    let mut dst_sup = open_supervisor(dst_dir.path(), Some(signing_key(72))).await;

    let src_listener = bind(src_dir.path()).unwrap();
    let dst_listener = bind(dst_dir.path()).unwrap();
    let (src_stop_tx, src_stop_rx) = tokio::sync::oneshot::channel::<()>();
    let (dst_stop_tx, dst_stop_rx) = tokio::sync::oneshot::channel::<()>();

    let src_path = src_dir.path().to_path_buf();
    let dst_path = dst_dir.path().to_path_buf();
    let bundle_ok = staging.path().join("sock_w.idexport");
    let bundle_rb = staging.path().join("sock_rb.idexport");

    let client = async move {
        // 1. Live commit flow over host.sock using atomic MigrateApply.
        let prep_resp = request(
            &src_path,
            &ControlRequest::MigratePrepare {
                world: "sock_w".to_owned(),
                path: Some(bundle_ok.clone()),
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(prep_resp.ok, "prepare failed: {prep_resp:?}");
        let receipt: MigrationReceipt = serde_json::from_value(prep_resp.body.unwrap()).unwrap();

        let apply_resp = request(
            &dst_path,
            &ControlRequest::MigrateApply {
                receipt: receipt.clone(),
                start: true,
                resume: false,
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(apply_resp.ok, "migrate_apply failed: {apply_resp:?}");
        let applied: ApplyOutcome = serde_json::from_value(apply_resp.body.unwrap()).unwrap();
        assert_eq!(applied.state, LifecycleState::Live);
        assert!(!applied.already_landed);

        let commit_resp = request(
            &src_path,
            &ControlRequest::MigrateCommit {
                world: "sock_w".to_owned(),
                journal_digest: receipt.journal_digest.clone(),
                head_entries: receipt.head_entries,
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(commit_resp.ok, "commit failed: {commit_resp:?}");
        let committed: CommitResult = serde_json::from_value(commit_resp.body.unwrap()).unwrap();
        assert_eq!(committed.state, LifecycleState::Archived);
        assert!(!committed.already_committed);

        // 2. Collision + rollback flow over host.sock using MigrateApply.
        let prep_rb = request(
            &src_path,
            &ControlRequest::MigratePrepare {
                world: "sock_rb".to_owned(),
                path: Some(bundle_rb.clone()),
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(prep_rb.ok);
        let rb_receipt: MigrationReceipt = serde_json::from_value(prep_rb.body.unwrap()).unwrap();

        let collide_resp = request(
            &dst_path,
            &ControlRequest::MigrateApply {
                receipt: rb_receipt.clone(),
                start: false,
                resume: false,
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(!collide_resp.ok, "expected collision refusal on target");

        let rb_resp = request(
            &src_path,
            &ControlRequest::MigrateRollback {
                world: "sock_rb".to_owned(),
                journal_digest: rb_receipt.journal_digest.clone(),
                restart_live: true,
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(rb_resp.ok, "rollback failed: {rb_resp:?}");
        let rb: RollbackResult = serde_json::from_value(rb_resp.body.unwrap()).unwrap();
        assert_eq!(rb.state, LifecycleState::Live);

        let _ = src_stop_tx.send(());
        let _ = dst_stop_tx.send(());
    };

    let (r1, r2, ()) = tokio::join!(
        serve(&mut src_sup, &src_listener, async {
            let _ = src_stop_rx.await;
        }),
        serve(&mut dst_sup, &dst_listener, async {
            let _ = dst_stop_rx.await;
        }),
        client
    );
    r1.unwrap();
    r2.unwrap();

    assert_eq!(
        src_sup.file().worlds["sock_w"].state,
        LifecycleState::Archived
    );
    assert_eq!(dst_sup.file().worlds["sock_w"].state, LifecycleState::Live);
    assert_eq!(src_sup.file().worlds["sock_rb"].state, LifecycleState::Live);
    assert_eq!(
        std::fs::read(src_dir.path().join("sock_w/journal.jsonl")).unwrap(),
        std::fs::read(dst_dir.path().join("sock_w/journal.jsonl")).unwrap()
    );
    src_sup.shutdown().await.unwrap();
    dst_sup.shutdown().await.unwrap();

    // Part B: NodeControl (`id serve --world-host`) wake-on-connect fence.
    let node_dir = TempDir::new().unwrap();
    seed_world_with_grants(node_dir.path(), "served", &[("ann", &["node live"])]).await;
    let host = Arc::new(HostLifecycle::open(node_dir.path()).unwrap());
    let opener = Arc::new(HostedOpener::new(
        TestRootOpener {
            root: node_dir.path().to_path_buf(),
        },
        Arc::clone(&host),
    ));
    let hub = WorldHub::new(opener, None, "served", HubLimits::default());
    let control = NodeControl::new(hub.clone(), Arc::clone(&host), Some(signing_key(73)));

    assert!(
        control
            .handle(ControlRequest::Start {
                world: "served".to_owned(),
                actor: "ops".to_owned(),
            })
            .await
            .ok
    );
    assert_eq!(host.snapshot().worlds["served"].wake, WakeMode::Connect);

    // Prepare drains hub and fences wake-on-connect.
    let node_bundle1 = staging.path().join("served1.idexport");
    let prep = control
        .handle(ControlRequest::MigratePrepare {
            world: "served".to_owned(),
            path: Some(node_bundle1),
            actor: "ops".to_owned(),
        })
        .await;
    assert!(prep.ok, "node prepare failed: {prep:?}");
    let rec1: MigrationReceipt = serde_json::from_value(prep.body.unwrap()).unwrap();
    assert!(hub.open_service("served").is_none());
    assert_eq!(host.snapshot().worlds["served"].wake, WakeMode::Operator);
    assert!(
        host.admit_wake("served").is_err(),
        "wake-on-connect MUST be fenced while migration is Prepared"
    );

    // Rollback restores WakeMode::Connect and brings world back Live.
    let rb = control
        .handle(ControlRequest::MigrateRollback {
            world: "served".to_owned(),
            journal_digest: rec1.journal_digest,
            restart_live: true,
            actor: "ops".to_owned(),
        })
        .await;
    assert!(rb.ok, "node rollback failed: {rb:?}");
    assert_eq!(host.snapshot().worlds["served"].state, LifecycleState::Live);
    assert_eq!(host.snapshot().worlds["served"].wake, WakeMode::Connect);
    assert!(hub.open_service("served").is_some());

    // Second Prepare -> Commit archives source permanently against wake-on-connect.
    let node_bundle2 = staging.path().join("served2.idexport");
    let prep2 = control
        .handle(ControlRequest::MigratePrepare {
            world: "served".to_owned(),
            path: Some(node_bundle2),
            actor: "ops".to_owned(),
        })
        .await;
    assert!(prep2.ok);
    let rec2: MigrationReceipt = serde_json::from_value(prep2.body.unwrap()).unwrap();
    let commit2 = control
        .handle(ControlRequest::MigrateCommit {
            world: "served".to_owned(),
            journal_digest: rec2.journal_digest,
            head_entries: rec2.head_entries,
            actor: "ops".to_owned(),
        })
        .await;
    assert!(commit2.ok, "node commit failed: {commit2:?}");
    assert_eq!(
        host.snapshot().worlds["served"].state,
        LifecycleState::Archived
    );
    assert!(host.admit_wake("served").is_err());
    let _ = hub.close("served").await;
}

// Oracle (#20627 property test): across randomized multi-grant/multi-event
// worlds, clean migrations always preserve byte-exact journal bytes, exact
// receipt digest/entries, valid member grants on target, unpinned target
// record, and archived source; injected collisions always reject with zero
// target mutation and lossless source rollback to the exact prior state.
proptest! {
    #![proptest_config(ProptestConfig {
        cases: 16,
        failure_persistence: None,
        .. ProptestConfig::default()
    })]

    #[test]
    fn proptest_randomized_migration_preserves_journal_grants_and_rollback(
        member_count in 1usize..=4,
        msg_counts in prop::collection::vec(1usize..=3, 1..=4),
        pinned in any::<bool>(),
        start_live in any::<bool>(),
        inject_collision in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let src_dir = TempDir::new().unwrap();
            let dst_dir = TempDir::new().unwrap();

            let members_owned: Vec<(String, Vec<String>)> = (0..member_count)
                .map(|i| {
                    let count = msg_counts[i % msg_counts.len()];
                    let msgs = (0..count).map(|m| format!("m-{i}-{m}")).collect();
                    (format!("user{i}"), msgs)
                })
                .collect();

            let dir = src_dir.path().join("propw");
            let (service, _) = open_world(
                &dir,
                "propw",
                WorldLimits::default(),
                RuntimeLimits::default(),
                |world| WorldService::new(world, None),
            )
            .await
            .unwrap();
            let mut tokens = Vec::new();
            for (name, msgs) in &members_owned {
                let (_, tok) = service
                    .world()
                    .issue(name, WorldScopes::GUEST)
                    .await
                    .unwrap();
                for msg in msgs {
                    service.world().chat(tok.clone(), msg).await.unwrap();
                }
                tokens.push(tok);
            }
            service.world().shutdown().await.unwrap();

            let src_journal_before =
                std::fs::read(src_dir.path().join("propw/journal.jsonl")).unwrap();
            let expected_digest = journal_digest_bytes(&src_journal_before);
            let expected_entries = src_journal_before
                .iter()
                .fold(0u64, |acc, &b| acc + u64::from(b == b'\n'));

            let target_before = if inject_collision {
                seed_world_with_grants(dst_dir.path(), "propw", &[("resident", &["stay"])]).await;
                Some(std::fs::read(dst_dir.path().join("propw/journal.jsonl")).unwrap())
            } else {
                None
            };

            let mut source = open_supervisor(src_dir.path(), Some(signing_key(81))).await;
            source.set_pinned("propw", pinned).unwrap();
            if start_live {
                source.start("propw", "ops").await.unwrap();
            }
            let mut target = open_supervisor(dst_dir.path(), Some(signing_key(82))).await;

            let res = migrate_between_supervisors(
                &mut source,
                &mut target,
                "propw",
                &MigrationOptions {
                    start_on_target: true,
                    export_path: None,
                    actor: "ops".to_owned(),
                },
            )
            .await;

            if inject_collision {
                assert!(matches!(res, Err(MigrationError::Collision { .. })));
                assert_eq!(
                    std::fs::read(dst_dir.path().join("propw/journal.jsonl")).unwrap(),
                    target_before.unwrap()
                );
                let expected_state = if start_live {
                    LifecycleState::Live
                } else {
                    LifecycleState::Asleep
                };
                assert_eq!(source.file().worlds["propw"].state, expected_state);
                assert_eq!(source.file().worlds["propw"].pinned, pinned);
                assert_eq!(source.file().worlds["propw"].wake, WakeMode::Connect);
                assert_eq!(
                    std::fs::read(src_dir.path().join("propw/journal.jsonl")).unwrap(),
                    src_journal_before
                );
            } else {
                let outcome = res.unwrap();
                assert_eq!(outcome.receipt.head_entries, expected_entries);
                assert_eq!(outcome.receipt.journal_digest, expected_digest);
                assert_eq!(outcome.source_state, LifecycleState::Archived);
                assert_eq!(outcome.target_state, LifecycleState::Live);
                assert!(!target.file().worlds["propw"].pinned);
                assert_eq!(
                    std::fs::read(dst_dir.path().join("propw/journal.jsonl")).unwrap(),
                    src_journal_before
                );
                // Every member's grant works on the live target with zero separate ACL artefact.
                for (idx, tok) in tokens.into_iter().enumerate() {
                    target
                        .live_service("propw")
                        .unwrap()
                        .world()
                        .chat(tok, &format!("after-move-{idx}"))
                        .await
                        .unwrap();
                }
            }

            source.shutdown().await.unwrap();
            target.shutdown().await.unwrap();
        });
    }
}

// Sanity test covering InboundMigrationMarker round-trip matching.
#[test]
fn inbound_marker_matches_only_identical_migration_id_and_head() {
    let receipt = MigrationReceipt {
        version: 1,
        migration_id: "aa".repeat(16),
        world: "w".to_owned(),
        head_entries: 5,
        journal_digest: "bb".repeat(32),
        source_key: "cc".repeat(32),
        header_version: 1,
        export_nonce: "dd".repeat(16),
        export_path: PathBuf::from("/tmp/w.idexport"),
        source_prior_state: LifecycleState::Live,
        source_prior_wake: WakeMode::Connect,
        created_at_secs: 1_700_000_000,
    };
    let marker = InboundMigrationMarker::from_receipt(&receipt, true);
    assert!(marker.matches_receipt(&receipt));

    let mut other_id = receipt.clone();
    other_id.migration_id = "11".repeat(16);
    assert!(!marker.matches_receipt(&other_id));

    let mut other_digest = receipt;
    other_digest.journal_digest = "22".repeat(32);
    assert!(!marker.matches_receipt(&other_digest));
}

// Sanity test verifying offline HostFile round-trip with .migrations directory ignored on rebuild
// even when .migrations/journal.jsonl exists, and prepare_source refuses ".migrations" (T2, kills M4).
#[tokio::test]
async fn host_file_rebuild_ignores_migrations_directory() {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join(".migrations")).unwrap();
    std::fs::write(dir.path().join(".migrations/w.json"), b"{}").unwrap();
    std::fs::write(dir.path().join(".migrations/journal.jsonl"), b"{}\n").unwrap();
    let file = HostFile::rebuild(dir.path()).unwrap();
    assert!(file.worlds.is_empty());

    let mut host_file = HostFile::empty(dir.path());
    assert!(host_file.adopt(dir.path(), ".migrations", "ops").is_err());

    let mut sup = open_supervisor(dir.path(), Some(signing_key(90))).await;
    let err = prepare_source(&mut sup, ".migrations", None, "ops")
        .await
        .unwrap_err();
    assert!(matches!(err, MigrationError::InvalidInput(_)), "got {err}");
    sup.shutdown().await.unwrap();
}

// Oracle (#20627 offline two-root symmetry): offline migrate_between_roots
// and crash-recovery resume_between_roots work cleanly with zero central
// service and archive source on commit while preserving byte-exact journals.
#[tokio::test]
async fn offline_two_root_migrate_and_resume_round_trip() {
    let src = TempDir::new().unwrap();
    let dst = TempDir::new().unwrap();
    seed_world_with_grants(src.path(), "off1", &[("ann", &["offline 1"])]).await;
    seed_world_with_grants(src.path(), "off2", &[("ann", &["offline 2"])]).await;

    let key = signing_key(91);
    let out1 = migrate_between_roots(
        src.path(),
        dst.path(),
        "off1",
        &key,
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(out1.source_state, LifecycleState::Archived);
    assert_eq!(out1.target_state, LifecycleState::Asleep);
    assert_eq!(
        std::fs::read(src.path().join("off1/journal.jsonl")).unwrap(),
        std::fs::read(dst.path().join("off1/journal.jsonl")).unwrap()
    );

    // Simulated crash between offline Phase 2 apply and Phase 3 commit.
    let receipt2 = prepare_offline(src.path(), "off2", &key, None, "ops")
        .await
        .unwrap();
    apply_offline(dst.path(), &receipt2, "ops").await.unwrap();
    let resumed =
        resume_between_roots(src.path(), dst.path(), "off2", &MigrationOptions::default())
            .await
            .unwrap();
    assert!(resumed.resumed);
    assert_eq!(resumed.source_state, LifecycleState::Archived);
    assert_eq!(resumed.target_state, LifecycleState::Asleep);
    assert_eq!(
        HostFile::read_or_rebuild(src.path()).unwrap().worlds["off2"].state,
        LifecycleState::Archived
    );
}

// Regression (B1 + M4):
// - Rollback MUST refuse MigrationPhase::TargetCommitted across Supervisor, offline, and NodeControl
//   without ever reviving an Asleep source back to Live (split-brain prevention).
// - Commit MUST refuse MigrationPhase::RolledBack across Supervisor, offline, and NodeControl.
#[tokio::test]
async fn target_committed_rollback_refused_and_rolled_back_commit_refused() {
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "tc_rb", &[("ann", &["hi"])]).await;
    seed_world_with_grants(src_dir.path(), "rb_cm", &[("ann", &["hi"])]).await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(92))).await;
    let mut target = open_supervisor(dst_dir.path(), Some(signing_key(93))).await;
    source.start("tc_rb", "ops").await.unwrap();

    // Prepare + apply + mark TargetCommitted (simulating crash before Phase 3 commit).
    let receipt = prepare_source(&mut source, "tc_rb", None, "ops")
        .await
        .unwrap();
    apply_to_supervisor(&mut target, &receipt, true, "ops")
        .await
        .unwrap();
    let mut rec = read_migration_record(src_dir.path(), "tc_rb")
        .unwrap()
        .unwrap();
    rec.phase = MigrationPhase::TargetCommitted;
    rec.target_root = Some(dst_dir.path().to_path_buf());
    std::fs::write(
        source_record_path(src_dir.path(), "tc_rb"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    // B1: Supervisor rollback refuses TargetCommitted and keeps source Asleep.
    let err = rollback_source(&mut source, "tc_rb", &receipt.journal_digest, true, "ops")
        .await
        .unwrap_err();
    assert!(
        matches!(err, MigrationError::AlreadyCommitted { .. }),
        "{err}"
    );
    assert_eq!(source.file().worlds["tc_rb"].state, LifecycleState::Asleep);

    // B1: Offline rollback refuses TargetCommitted.
    let err_off =
        rollback_offline(src_dir.path(), "tc_rb", &receipt.journal_digest, "ops").unwrap_err();
    assert!(
        matches!(err_off, MigrationError::AlreadyCommitted { .. }),
        "{err_off}"
    );

    // M4: Roll back an Asleep prepared world, then verify commit_source & commit_offline refuse RolledBack.
    let rb_receipt = prepare_source(&mut source, "rb_cm", None, "ops")
        .await
        .unwrap();
    rollback_source(
        &mut source,
        "rb_cm",
        &rb_receipt.journal_digest,
        false,
        "ops",
    )
    .await
    .unwrap();
    let cm_err = commit_source(
        &mut source,
        "rb_cm",
        &rb_receipt.journal_digest,
        rb_receipt.head_entries,
        "ops",
    )
    .unwrap_err();
    assert!(
        matches!(cm_err, MigrationError::InvalidState { .. }),
        "{cm_err}"
    );
    assert_eq!(source.file().worlds["rb_cm"].state, LifecycleState::Asleep);
    assert_eq!(
        read_migration_record(src_dir.path(), "rb_cm")
            .unwrap()
            .unwrap()
            .phase,
        MigrationPhase::RolledBack
    );
    let cm_off_err = commit_offline(
        src_dir.path(),
        "rb_cm",
        &rb_receipt.journal_digest,
        rb_receipt.head_entries,
        "ops",
    )
    .unwrap_err();
    assert!(
        matches!(cm_off_err, MigrationError::InvalidState { .. }),
        "{cm_off_err}"
    );

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();

    // B1 + M4 on NodeControl as well.
    #[cfg(unix)]
    {
        use id_worlds::host_control::ControlRequest;
        use id_worlds::node_control::NodeControl;

        let host = Arc::new(HostLifecycle::open(src_dir.path()).unwrap());
        let opener = Arc::new(HostedOpener::new(
            TestRootOpener {
                root: src_dir.path().to_path_buf(),
            },
            Arc::clone(&host),
        ));
        let hub = WorldHub::new(opener, None, "tc_rb", HubLimits::default());
        let control = NodeControl::new(hub, Arc::clone(&host), Some(signing_key(92)));

        let rb_resp = control
            .handle(ControlRequest::MigrateRollback {
                world: "tc_rb".to_owned(),
                journal_digest: receipt.journal_digest.clone(),
                restart_live: true,
                actor: "ops".to_owned(),
            })
            .await;
        assert!(
            !rb_resp.ok,
            "NodeControl rollback must refuse TargetCommitted"
        );
        assert_eq!(
            host.snapshot().worlds["tc_rb"].state,
            LifecycleState::Asleep
        );

        let cm_resp = control
            .handle(ControlRequest::MigrateCommit {
                world: "rb_cm".to_owned(),
                journal_digest: rb_receipt.journal_digest.clone(),
                head_entries: rb_receipt.head_entries,
                actor: "ops".to_owned(),
            })
            .await;
        assert!(!cm_resp.ok, "NodeControl commit must refuse RolledBack");
        assert_eq!(
            host.snapshot().worlds["rb_cm"].state,
            LifecycleState::Asleep
        );
    }
}

// Regression (M1, Chal1 Probe 7): TargetCommitted resume MUST verify target_root
// and confirm target actually holds the world before archiving source.
#[tokio::test]
async fn target_committed_resume_refuses_wrong_or_empty_target_root() {
    let src_dir = TempDir::new().unwrap();
    let dst_real = TempDir::new().unwrap();
    let dst_wrong = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "tcw", &[("ann", &["real"])]).await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(94))).await;
    let mut target_real = open_supervisor(dst_real.path(), Some(signing_key(95))).await;
    let mut target_wrong = open_supervisor(dst_wrong.path(), Some(signing_key(96))).await;

    let receipt = prepare_source(&mut source, "tcw", None, "ops")
        .await
        .unwrap();
    apply_to_supervisor(&mut target_real, &receipt, false, "ops")
        .await
        .unwrap();
    let mut rec = read_migration_record(src_dir.path(), "tcw")
        .unwrap()
        .unwrap();
    rec.phase = MigrationPhase::TargetCommitted;
    rec.target_root = Some(dst_real.path().to_path_buf());
    std::fs::write(
        source_record_path(src_dir.path(), "tcw"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    // Wrong empty target root must be rejected without archiving source.
    let err_sup = resume_between_supervisors(
        &mut source,
        &mut target_wrong,
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err_sup, MigrationError::InvalidInput(_)),
        "{err_sup}"
    );
    assert_eq!(source.file().worlds["tcw"].state, LifecycleState::Asleep);

    let err_off = resume_between_roots(
        src_dir.path(),
        dst_wrong.path(),
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err_off, MigrationError::InvalidInput(_)),
        "{err_off}"
    );
    assert_eq!(
        HostFile::read_or_rebuild(src_dir.path()).unwrap().worlds["tcw"].state,
        LifecycleState::Asleep
    );

    // Even if target_root were None, an empty target root still fails because target lacks the world.
    rec.target_root = None;
    std::fs::write(
        source_record_path(src_dir.path(), "tcw"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();
    let err_missing = resume_between_supervisors(
        &mut source,
        &mut target_wrong,
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err_missing, MigrationError::InvalidInput(_)),
        "{err_missing}"
    );
    assert_eq!(source.file().worlds["tcw"].state, LifecycleState::Asleep);

    // Probe 7b (D2): Even with target_root == None, a wrong target root holding an
    // unrelated same-name local world (with NO inbound.json) MUST be refused with
    // Collision on both Supervisor and offline resume without archiving source!
    let dst_unrelated = TempDir::new().unwrap();
    seed_world_with_grants(
        dst_unrelated.path(),
        "tcw",
        &[("eve", &["unrelated local"])],
    )
    .await;
    let mut target_unrelated = open_supervisor(dst_unrelated.path(), Some(signing_key(106))).await;

    let err_unrel_sup = resume_between_supervisors(
        &mut source,
        &mut target_unrelated,
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err_unrel_sup, MigrationError::Collision { .. }),
        "expected Collision for unrelated same-name target without inbound.json, got: {err_unrel_sup}"
    );
    assert_eq!(source.file().worlds["tcw"].state, LifecycleState::Asleep);

    let err_unrel_off = resume_between_roots(
        src_dir.path(),
        dst_unrelated.path(),
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err_unrel_off, MigrationError::Collision { .. }),
        "expected Collision for offline unrelated same-name target without inbound.json, got: {err_unrel_off}"
    );
    assert_eq!(
        HostFile::read_or_rebuild(src_dir.path()).unwrap().worlds["tcw"].state,
        LifecycleState::Asleep
    );

    // Resuming against the real target succeeds and archives source.
    let ok = resume_between_supervisors(
        &mut source,
        &mut target_real,
        "tcw",
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(ok.source_state, LifecycleState::Archived);
    assert_eq!(ok.target_state, LifecycleState::Asleep);

    // D2: Both resume_between_supervisors and resume_between_roots MUST bind target_root
    // when transitioning Prepared -> TargetCommitted.
    let src_bind = TempDir::new().unwrap();
    let dst_bind_sup = TempDir::new().unwrap();
    let dst_bind_off = TempDir::new().unwrap();
    seed_world_with_grants(src_bind.path(), "bind_sup", &[("ann", &["sup"])]).await;
    seed_world_with_grants(src_bind.path(), "bind_off", &[("ann", &["off"])]).await;

    let mut sup_bind_src = open_supervisor(src_bind.path(), Some(signing_key(107))).await;
    let mut sup_bind_dst = open_supervisor(dst_bind_sup.path(), Some(signing_key(108))).await;
    prepare_source(&mut sup_bind_src, "bind_sup", None, "ops")
        .await
        .unwrap();
    assert!(
        read_migration_record(src_bind.path(), "bind_sup")
            .unwrap()
            .unwrap()
            .target_root
            .is_none()
    );
    resume_between_supervisors(
        &mut sup_bind_src,
        &mut sup_bind_dst,
        "bind_sup",
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        read_migration_record(src_bind.path(), "bind_sup")
            .unwrap()
            .unwrap()
            .target_root,
        Some(dst_bind_sup.path().to_path_buf()),
        "resume_between_supervisors must bind target_root on source record"
    );
    sup_bind_src.shutdown().await.unwrap();
    sup_bind_dst.shutdown().await.unwrap();

    prepare_offline(src_bind.path(), "bind_off", &signing_key(109), None, "ops")
        .await
        .unwrap();
    assert!(
        read_migration_record(src_bind.path(), "bind_off")
            .unwrap()
            .unwrap()
            .target_root
            .is_none()
    );
    resume_between_roots(
        src_bind.path(),
        dst_bind_off.path(),
        "bind_off",
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        read_migration_record(src_bind.path(), "bind_off")
            .unwrap()
            .unwrap()
            .target_root,
        Some(dst_bind_off.path().to_path_buf()),
        "resume_between_roots must bind target_root on source record"
    );

    source.shutdown().await.unwrap();
    target_real.shutdown().await.unwrap();
    target_wrong.shutdown().await.unwrap();
    target_unrelated.shutdown().await.unwrap();
}

// Regression (M2, D1): Phase 1 failure during record persistence unwinds prior_wake,
// restarts a previously Live source, and deletes the unreferenced export bundle.
#[tokio::test]
async fn phase1_record_write_failure_unwinds_wake_restarts_live_and_deletes_orphan_bundle() {
    let src_dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "unwind_w", &[("ann", &["stay live"])]).await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(97))).await;
    source.start("unwind_w", "ops").await.unwrap();
    assert_eq!(source.file().worlds["unwind_w"].state, LifecycleState::Live);
    assert_eq!(source.file().worlds["unwind_w"].wake, WakeMode::Connect);
    let (before_entries, _) = read_journal_head(&src_dir.path().join("unwind_w")).unwrap();

    // Sabotage <src>/.migrations/.unwind_w.json.tmp (the temp path written by
    // write_json_atomic) as a directory so check_source_eligible passes, source
    // drains + sets wake fence + writes export_quiesced_world, and write_json_atomic
    // fails with EISDIR, genuinely exercising Phase 1 unwind!
    let blocker =
        source_record_path(src_dir.path(), "unwind_w").with_file_name(".unwind_w.json.tmp");
    std::fs::create_dir_all(&blocker).unwrap();
    let bundle = scratch.path().join("orphan.idexport");

    let err = prepare_source(&mut source, "unwind_w", Some(&bundle), "ops")
        .await
        .unwrap_err();
    assert!(
        matches!(err, MigrationError::Io(_)),
        "expected Io error, got {err}"
    );
    assert_eq!(
        source.file().worlds["unwind_w"].state,
        LifecycleState::Live,
        "previously Live world must be restarted on Phase 1 record-write error"
    );
    assert_eq!(
        source.file().worlds["unwind_w"].wake,
        WakeMode::Connect,
        "prior WakeMode must be restored on Phase 1 record-write error"
    );
    assert!(
        !bundle.exists(),
        "unreferenced export bundle must be deleted when Phase 1 fails to persist record"
    );

    // Verify the restarted Live world genuinely accepts post-unwind writes.
    let svc = source
        .live_service("unwind_w")
        .expect("restarted world must be live in supervisor after Phase 1 unwind");
    let (_, bob) = svc.world().issue("bob", WorldScopes::GUEST).await.unwrap();
    svc.world()
        .chat(bob, "post-unwind live write")
        .await
        .unwrap();
    let (after_entries, _) = read_journal_head(&src_dir.path().join("unwind_w")).unwrap();
    assert!(
        after_entries > before_entries,
        "post-unwind live write must commit to journal ({before_entries} -> {after_entries})"
    );
    source.shutdown().await.unwrap();
}

// Regression (M3): fresh apply must refuse existing .<world>.importing or foreign
// inbound.json with Collision WITHOUT clobbering or deleting the other migration's files.
#[tokio::test]
async fn foreign_staging_and_foreign_inbound_marker_refused_without_clobber() {
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    seed_world_with_grants(src_dir.path(), "alpha", &[("ann", &["m2"])]).await;

    let mut source = open_supervisor(src_dir.path(), Some(signing_key(98))).await;
    let mut target = open_supervisor(dst_dir.path(), Some(signing_key(99))).await;
    let receipt_m2 = prepare_source(&mut source, "alpha", None, "ops")
        .await
        .unwrap();

    // Seed foreign migration M1's marker and staging directory on target.
    let mut m1_receipt = receipt_m2.clone();
    m1_receipt.migration_id = "11".repeat(16);
    let m1_marker = InboundMigrationMarker::from_receipt(&m1_receipt, false);
    write_inbound_marker(dst_dir.path(), &m1_marker).unwrap();
    let staging_file = dst_dir.path().join(".alpha.importing/partial");
    std::fs::create_dir_all(staging_file.parent().unwrap()).unwrap();
    std::fs::write(&staging_file, b"m1-in-flight").unwrap();

    // Fresh apply of M2 via Supervisor and offline must return Collision and preserve M1's files.
    let err_sup = apply_to_supervisor(&mut target, &receipt_m2, false, "ops")
        .await
        .unwrap_err();
    assert!(
        matches!(err_sup, MigrationError::Collision { .. }),
        "{err_sup}"
    );
    assert_eq!(
        read_inbound_marker(dst_dir.path(), "alpha").unwrap(),
        Some(m1_marker.clone()),
        "M1's inbound.json must not be clobbered or deleted"
    );
    assert!(
        staging_file.exists(),
        "M1's .importing directory must stay intact"
    );

    // Even without .importing, a foreign inbound.json alone must be refused without clobber.
    std::fs::remove_dir_all(dst_dir.path().join(".alpha.importing")).unwrap();
    let err_off = apply_offline(dst_dir.path(), &receipt_m2, "ops")
        .await
        .unwrap_err();
    assert!(
        matches!(err_off, MigrationError::Collision { .. }),
        "{err_off}"
    );
    assert_eq!(
        read_inbound_marker(dst_dir.path(), "alpha").unwrap(),
        Some(m1_marker),
        "M1's inbound.json must remain untouched when fresh M2 collides"
    );

    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
}

// Regression (B2 + B3, Chal1 Probe 10 + Chal2 Probe 7):
// - Live Unix host.sock ControlRequest::MigrateApply rolls back target atomically
//   (0 host.json record, 0 world dir, 0 inbound.json) on target start failure for BOTH
//   Supervisor (unreplayable BlobStored) and NodeControl (max_open_worlds = 1 saturated).
// - When target start succeeds, inbound.json is already committed=true so post-start live
//   writes never wedge crash-recovery resume.
#[cfg(unix)]
#[tokio::test]
async fn socket_migrate_apply_and_node_control_atomic_rollback_on_start_failure() {
    use id_worlds::host_control::{ControlRequest, bind, request, serve};
    use id_worlds::node_control::NodeControl;

    // Part A (Chal1 Probe 10): Supervisor over host.sock with validly signed unreplayable BlobStored.
    let src_dir = TempDir::new().unwrap();
    let dst_dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();

    // Build a world whose journal contains a BlobStored entry with a mismatched hash.
    let bad_dir = src_dir.path().join("sockfail");
    std::fs::create_dir_all(bad_dir.join("modules")).unwrap();
    let created = JournalEntry::Created {
        version: MAX_JOURNAL_VERSION,
        world_id: "sockfail".to_owned(),
    };
    let bad_blob = JournalEntry::BlobStored {
        hash: "0".repeat(64),
        data: "aGVsbG8=".to_owned(),
    };
    let mut bad_journal = journal_entry_line(&created);
    bad_journal.extend_from_slice(&journal_entry_line(&bad_blob));
    std::fs::write(bad_dir.join(JOURNAL_FILE), &bad_journal).unwrap();

    // Sign a validly framed id-world-export/1 archive of that exact journal.
    let src_key = signing_key(101);
    let source_bytes = *src_key.verifying_key().as_bytes();
    let (bad_entries, bad_digest) = read_journal_head(&bad_dir).unwrap();
    let bundle_path = scratch.path().join("sockfail.idexport");
    let nonce = [0x5Au8; 16];
    let nonce_hex = encode_hex(&nonce);
    let writer_buf = {
        use id_worlds::world::{ReplicationEnvelope, SignedReplicationEnvelope, frame_digest};
        let manifest = ExportManifest {
            format: "id-world-export/1".to_owned(),
            set_kind: id_worlds::world_export::ExportSetKind::Snapshot,
            world: "sockfail".to_owned(),
            source: encode_hex(&source_bytes),
            nonce: nonce_hex.clone(),
            header_version: MAX_JOURNAL_VERSION,
            entries: bad_entries,
            base_ordinal: 0,
            journal_digest: bad_digest.clone(),
        };
        let mut buf = Vec::new();
        write_frame_to(&mut buf, &serde_json::to_vec(&manifest).unwrap())
            .await
            .unwrap();
        let snap = ReplicationEnvelope::snapshot(
            "sockfail",
            source_bytes,
            MAX_JOURNAL_VERSION,
            nonce,
            [0u8; 32],
            bad_journal,
        )
        .unwrap();
        let cursor = snap.cursor_after;
        let snap_bytes = SignedReplicationEnvelope::sign(snap, &src_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let prev = frame_digest(&snap_bytes);
        write_frame_to(&mut buf, &snap_bytes).await.unwrap();

        let dir_env = ReplicationEnvelope::directory(
            "sockfail",
            source_bytes,
            MAX_JOURNAL_VERSION,
            nonce,
            cursor,
            prev,
            Vec::new(),
        );
        let dir_bytes = SignedReplicationEnvelope::sign(dir_env, &src_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let prev = frame_digest(&dir_bytes);
        write_frame_to(&mut buf, &dir_bytes).await.unwrap();

        let term = ReplicationEnvelope::terminal(
            "sockfail",
            source_bytes,
            MAX_JOURNAL_VERSION,
            nonce,
            cursor,
            prev,
        );
        let term_bytes = SignedReplicationEnvelope::sign(term, &src_key)
            .unwrap()
            .encode_frame()
            .unwrap();
        write_frame_to(&mut buf, &term_bytes).await.unwrap();
        buf
    };
    std::fs::write(&bundle_path, &writer_buf).unwrap();

    let bad_receipt = MigrationReceipt {
        version: 1,
        migration_id: "aa".repeat(16),
        world: "sockfail".to_owned(),
        head_entries: bad_entries,
        journal_digest: bad_digest,
        source_key: encode_hex(src_key.verifying_key().as_bytes()),
        header_version: MAX_JOURNAL_VERSION,
        export_nonce: nonce_hex,
        export_path: bundle_path,
        source_prior_state: LifecycleState::Asleep,
        source_prior_wake: WakeMode::Connect,
        created_at_secs: 1_700_000_000,
    };

    let mut dst_sup = open_supervisor(dst_dir.path(), Some(signing_key(102))).await;
    let dst_listener = bind(dst_dir.path()).unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let dst_root = dst_dir.path().to_path_buf();
    let client = async move {
        let resp = request(
            &dst_root,
            &ControlRequest::MigrateApply {
                receipt: bad_receipt,
                start: true,
                resume: false,
                actor: "ops".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(
            !resp.ok,
            "expected MigrateApply --start failure on bad blob"
        );
        let _ = stop_tx.send(());
    };
    let (srv_res, ()) = tokio::join!(
        serve(&mut dst_sup, &dst_listener, async {
            let _ = stop_rx.await;
        }),
        client
    );
    srv_res.unwrap();
    assert!(
        !dst_dir.path().join("sockfail").exists(),
        "world dir leaked"
    );
    assert!(
        !dst_sup.file().worlds.contains_key("sockfail"),
        "host.json leaked"
    );
    assert!(
        read_inbound_marker(dst_dir.path(), "sockfail")
            .unwrap()
            .is_none(),
        "inbound.json leaked"
    );
    dst_sup.shutdown().await.unwrap();

    // Part B (Chal2 Probe 7): NodeControl with max_open_worlds=1 occupied by pinned "blocker".
    let node_src = TempDir::new().unwrap();
    let node_dst = TempDir::new().unwrap();
    seed_world_with_grants(node_src.path(), "victim", &[("ann", &["move me"])]).await;
    seed_world_with_grants(node_dst.path(), "blocker", &[("ann", &["stay pinned"])]).await;

    let mut src_sup = open_supervisor(node_src.path(), Some(signing_key(103))).await;
    src_sup.start("victim", "ops").await.unwrap();
    let victim_receipt = prepare_source(&mut src_sup, "victim", None, "ops")
        .await
        .unwrap();

    let dst_host = Arc::new(HostLifecycle::open(node_dst.path()).unwrap());
    dst_host.set_pinned("blocker", true).unwrap();
    let dst_opener = Arc::new(HostedOpener::new(
        TestRootOpener {
            root: node_dst.path().to_path_buf(),
        },
        Arc::clone(&dst_host),
    ));
    let dst_hub = WorldHub::new(
        dst_opener,
        None,
        "blocker",
        HubLimits {
            max_open_worlds: 1,
            ..HubLimits::default()
        },
    );
    let dst_control = NodeControl::new(
        dst_hub.clone(),
        Arc::clone(&dst_host),
        Some(signing_key(104)),
    );
    assert!(
        dst_control
            .handle(ControlRequest::Start {
                world: "blocker".to_owned(),
                actor: "ops".to_owned(),
            })
            .await
            .ok
    );

    let apply_resp = dst_control
        .handle(ControlRequest::MigrateApply {
            receipt: victim_receipt.clone(),
            start: true,
            resume: false,
            actor: "ops".to_owned(),
        })
        .await;
    assert!(
        !apply_resp.ok,
        "expected NodeControl MigrateApply start failure"
    );
    assert!(
        !node_dst.path().join("victim").exists(),
        "NodeControl leaked world dir"
    );
    assert!(
        !dst_host.snapshot().worlds.contains_key("victim"),
        "NodeControl leaked HostLifecycle record"
    );
    assert!(
        !HostFile::read_or_rebuild(node_dst.path())
            .unwrap()
            .worlds
            .contains_key("victim"),
        "NodeControl leaked on-disk host.json record"
    );
    assert!(
        read_inbound_marker(node_dst.path(), "victim")
            .unwrap()
            .is_none(),
        "NodeControl leaked inbound.json"
    );
    let _ = dst_hub.close("blocker").await;

    // Part C (B3): Fresh apply with start_on_target=true persists committed=true before start,
    // so post-start live writes on target never wedge crash-recovery resume.
    let dst_clean = TempDir::new().unwrap();
    let mut clean_sup = open_supervisor(dst_clean.path(), Some(signing_key(105))).await;
    let state = apply_to_supervisor(&mut clean_sup, &victim_receipt, true, "ops")
        .await
        .unwrap();
    assert_eq!(state, LifecycleState::Live);
    let marker = read_inbound_marker(dst_clean.path(), "victim")
        .unwrap()
        .unwrap();
    assert!(marker.committed, "marker must be committed=true");
    let (_, bob) = clean_sup
        .live_service("victim")
        .unwrap()
        .world()
        .issue("bob", WorldScopes::GUEST)
        .await
        .unwrap();
    clean_sup
        .live_service("victim")
        .unwrap()
        .world()
        .chat(bob, "live write after target start")
        .await
        .unwrap();
    let resumed = resume_between_supervisors(
        &mut src_sup,
        &mut clean_sup,
        "victim",
        &MigrationOptions {
            start_on_target: true,
            export_path: None,
            actor: "ops".to_owned(),
        },
    )
    .await
    .unwrap();
    assert!(resumed.resumed);
    assert_eq!(resumed.source_state, LifecycleState::Archived);
    assert_eq!(resumed.target_state, LifecycleState::Live);

    src_sup.shutdown().await.unwrap();
    clean_sup.shutdown().await.unwrap();
}

// Regression (S1 / Chal1 Probes 2a-2f): `record_target_committed` must enforce
// world-name validation, distinct source/target roots, terminal phase guards
// (`RolledBack` and `Committed`), and `target_root` immutability while staying
// idempotent for matching `(Prepared | TargetCommitted, target_root)` calls.
#[tokio::test]
async fn record_target_committed_enforces_phase_target_root_and_input_guards() {
    let src = TempDir::new().unwrap();
    let dst_a = TempDir::new().unwrap();
    let dst_b = TempDir::new().unwrap();
    let src_key = signing_key(111);

    // 1. Invalid world name -> InvalidInput (before touching disk).
    assert!(
        matches!(
            record_target_committed(src.path(), "../escape", dst_a.path()),
            Err(MigrationError::InvalidInput(_))
        ),
        "path-traversal world name must fail with InvalidInput"
    );

    // 2. Identical source and target root -> InvalidInput.
    assert!(
        matches!(
            record_target_committed(src.path(), "guard_w", src.path()),
            Err(MigrationError::InvalidInput(_))
        ),
        "identical source and target root must fail with InvalidInput"
    );

    // 3. Missing migration record -> NoPendingMigration.
    assert!(
        matches!(
            record_target_committed(src.path(), "missing_w", dst_a.path()),
            Err(MigrationError::NoPendingMigration { ref world }) if world == "missing_w"
        ),
        "missing source record must fail with NoPendingMigration"
    );

    // 4. Prepared -> TargetCommitted binds target_root, stays idempotent for
    //    matching dst_a, and rejects conflicting dst_b without clobbering dst_a.
    seed_world_with_grants(src.path(), "guard_w", &[("alice", &["hello"])]).await;
    let receipt = prepare_offline(src.path(), "guard_w", &src_key, None, "ops")
        .await
        .unwrap();

    // If Prepared is already pre-bound to dst_a, conflicting dst_b is rejected.
    let mut rec = read_migration_record(src.path(), "guard_w")
        .unwrap()
        .unwrap();
    rec.target_root = Some(dst_a.path().to_path_buf());
    std::fs::write(
        source_record_path(src.path(), "guard_w"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();
    assert!(
        matches!(
            record_target_committed(src.path(), "guard_w", dst_b.path()),
            Err(MigrationError::InvalidInput(_))
        ),
        "conflicting target_root on Prepared record must fail with InvalidInput"
    );
    let rec_after_prep_conflict = read_migration_record(src.path(), "guard_w")
        .unwrap()
        .unwrap();
    assert_eq!(rec_after_prep_conflict.phase, MigrationPhase::Prepared);
    assert_eq!(
        rec_after_prep_conflict.target_root,
        Some(dst_a.path().to_path_buf())
    );

    // Clear target_root back to None to verify fresh binding from Prepared -> TargetCommitted.
    rec.target_root = None;
    std::fs::write(
        source_record_path(src.path(), "guard_w"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();
    record_target_committed(src.path(), "guard_w", dst_a.path()).unwrap();
    let rec_tc = read_migration_record(src.path(), "guard_w")
        .unwrap()
        .unwrap();
    assert_eq!(rec_tc.phase, MigrationPhase::TargetCommitted);
    assert_eq!(rec_tc.target_root, Some(dst_a.path().to_path_buf()));

    // Repeat call with the same dst_a is idempotent Ok(()).
    record_target_committed(src.path(), "guard_w", dst_a.path()).unwrap();

    // Conflicting dst_b on TargetCommitted is refused and preserves dst_a.
    assert!(
        matches!(
            record_target_committed(src.path(), "guard_w", dst_b.path()),
            Err(MigrationError::InvalidInput(_))
        ),
        "conflicting target_root on TargetCommitted must fail with InvalidInput"
    );
    let rec_tc_after = read_migration_record(src.path(), "guard_w")
        .unwrap()
        .unwrap();
    assert_eq!(rec_tc_after.phase, MigrationPhase::TargetCommitted);
    assert_eq!(rec_tc_after.target_root, Some(dst_a.path().to_path_buf()));

    // 5. Committed -> AlreadyCommitted, preserving phase == Committed and dst_a.
    apply_offline(dst_a.path(), &receipt, "ops").await.unwrap();
    let commit = commit_offline(
        src.path(),
        "guard_w",
        &receipt.journal_digest,
        receipt.head_entries,
        "ops",
    )
    .unwrap();
    assert_eq!(commit.state, LifecycleState::Archived);
    assert!(
        matches!(
            record_target_committed(src.path(), "guard_w", dst_b.path()),
            Err(MigrationError::AlreadyCommitted { ref world }) if world == "guard_w"
        ),
        "Committed record must refuse record_target_committed with AlreadyCommitted"
    );
    assert!(
        matches!(
            record_target_committed(src.path(), "guard_w", dst_a.path()),
            Err(MigrationError::AlreadyCommitted { ref world }) if world == "guard_w"
        ),
        "Committed record must refuse even matching target_root with AlreadyCommitted"
    );
    let rec_committed = read_migration_record(src.path(), "guard_w")
        .unwrap()
        .unwrap();
    assert_eq!(rec_committed.phase, MigrationPhase::Committed);
    assert_eq!(
        rec_committed.target_root,
        Some(dst_a.path().to_path_buf()),
        "Committed target_root must remain intact"
    );

    // 6. RolledBack -> InvalidState leaving phase == RolledBack intact, and
    //    subsequent commit_offline STILL fails (closing the RolledBack commit-guard bypass).
    let src_rb = TempDir::new().unwrap();
    seed_world_with_grants(src_rb.path(), "rb_w", &[("bob", &["hi"])]).await;
    let rb_receipt = prepare_offline(src_rb.path(), "rb_w", &src_key, None, "ops")
        .await
        .unwrap();
    rollback_offline(src_rb.path(), "rb_w", &rb_receipt.journal_digest, "ops").unwrap();
    assert!(
        matches!(
            record_target_committed(src_rb.path(), "rb_w", dst_a.path()),
            Err(MigrationError::InvalidState { ref world, .. }) if world == "rb_w"
        ),
        "RolledBack record must refuse record_target_committed with InvalidState"
    );
    let rec_rb = read_migration_record(src_rb.path(), "rb_w")
        .unwrap()
        .unwrap();
    assert_eq!(
        rec_rb.phase,
        MigrationPhase::RolledBack,
        "RolledBack phase must remain untouched"
    );
    assert!(
        matches!(
            commit_offline(
                src_rb.path(),
                "rb_w",
                &rb_receipt.journal_digest,
                rb_receipt.head_entries,
                "ops",
            ),
            Err(MigrationError::InvalidState { ref world, .. }) if world == "rb_w"
        ),
        "commit_offline must still refuse an already-rolled-back migration"
    );
    let host_after = HostFile::read_or_rebuild(src_rb.path()).unwrap();
    assert_eq!(
        host_after.worlds["rb_w"].state,
        LifecycleState::Asleep,
        "rolled-back source world must remain Asleep, never Archived"
    );
}

// Regression (R4-1): when a `Prepared` migration record is already bound to
// `target_root = Some(dst_a)`, offline `resume_between_roots(src, dst_b, ...)`
// MUST fail with `InvalidInput` BEFORE mutating `dst_b`, leaving `src` in
// `Prepared` so resuming against `dst_a` succeeds cleanly.
#[tokio::test]
async fn prepared_resume_between_roots_rejects_conflicting_bound_target_root_before_touching_target()
 {
    let src = TempDir::new().unwrap();
    let dst_a = TempDir::new().unwrap();
    let dst_b = TempDir::new().unwrap();
    let src_key = signing_key(112);

    seed_world_with_grants(src.path(), "prep_off", &[("alice", &["offline bound"])]).await;
    prepare_offline(src.path(), "prep_off", &src_key, None, "ops")
        .await
        .unwrap();

    // Simulate a crash after `migrate_between_roots` binds `target_root = Some(dst_a)`
    // while `phase == MigrationPhase::Prepared`.
    let mut rec = read_migration_record(src.path(), "prep_off")
        .unwrap()
        .unwrap();
    assert_eq!(rec.phase, MigrationPhase::Prepared);
    rec.target_root = Some(dst_a.path().to_path_buf());
    std::fs::write(
        source_record_path(src.path(), "prep_off"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    let err = resume_between_roots(
        src.path(),
        dst_b.path(),
        "prep_off",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, MigrationError::InvalidInput(_)),
        "expected InvalidInput on conflicting bound target_root, got: {err}"
    );
    assert!(
        !dst_b.path().join("prep_off").exists(),
        "dst_b world directory must not be created"
    );
    assert!(
        !dst_b.path().join("host.json").exists(),
        "dst_b host.json must not be created"
    );
    assert!(
        !dst_b.path().join(".migrations").exists(),
        "dst_b .migrations directory must not be created"
    );
    assert!(
        read_inbound_marker(dst_b.path(), "prep_off")
            .unwrap()
            .is_none(),
        "dst_b must have no inbound marker"
    );

    let rec_after = read_migration_record(src.path(), "prep_off")
        .unwrap()
        .unwrap();
    assert_eq!(rec_after.phase, MigrationPhase::Prepared);
    assert_eq!(rec_after.target_root, Some(dst_a.path().to_path_buf()));
    assert_eq!(
        HostFile::read_or_rebuild(src.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Asleep
    );

    // Resuming against the bound `dst_a` succeeds cleanly.
    let outcome = resume_between_roots(
        src.path(),
        dst_a.path(),
        "prep_off",
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(outcome.phase, MigrationPhase::Committed);
    assert!(outcome.resumed);
    assert_eq!(
        HostFile::read_or_rebuild(src.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Archived
    );
    assert_eq!(
        HostFile::read_or_rebuild(dst_a.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Asleep
    );
    assert!(!dst_b.path().join("prep_off").exists());
}

// Regression (R4-1): when a `Prepared` migration record is already bound to
// `target_root = Some(dst_a)`, live Supervisor `resume_between_supervisors(src, dst_b, ...)`
// with `start_on_target: true` MUST fail with `InvalidInput` BEFORE restoring,
// adopting, writing `inbound.json`, or starting the world on `dst_b`, leaving
// `src` in `Prepared` so resuming against `dst_a` succeeds cleanly.
#[tokio::test]
async fn prepared_resume_between_supervisors_rejects_conflicting_bound_target_root_before_touching_target()
 {
    let src = TempDir::new().unwrap();
    let bound_dst = TempDir::new().unwrap();
    let wrong_dst = TempDir::new().unwrap();

    seed_world_with_grants(src.path(), "prep_sup", &[("alice", &["live bound"])]).await;

    let mut src_sup = open_supervisor(src.path(), Some(signing_key(113))).await;
    let mut bound_sup = open_supervisor(bound_dst.path(), Some(signing_key(114))).await;
    let mut wrong_sup = open_supervisor(wrong_dst.path(), Some(signing_key(115))).await;
    src_sup.start("prep_sup", "ops").await.unwrap();

    prepare_source(&mut src_sup, "prep_sup", None, "ops")
        .await
        .unwrap();

    // Simulate a crash after `migrate_between_supervisors` binds `target_root = Some(bound_dst)`
    // while `phase == MigrationPhase::Prepared`.
    let mut rec = read_migration_record(src.path(), "prep_sup")
        .unwrap()
        .unwrap();
    assert_eq!(rec.phase, MigrationPhase::Prepared);
    rec.target_root = Some(bound_dst.path().to_path_buf());
    std::fs::write(
        source_record_path(src.path(), "prep_sup"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    let live_opts = MigrationOptions {
        start_on_target: true,
        export_path: None,
        actor: "ops".to_owned(),
    };
    let err = resume_between_supervisors(&mut src_sup, &mut wrong_sup, "prep_sup", &live_opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, MigrationError::InvalidInput(_)),
        "expected InvalidInput on conflicting bound target_root, got: {err}"
    );
    assert!(
        !wrong_dst.path().join("prep_sup").exists(),
        "wrong_dst world directory must not be created"
    );
    assert!(
        !wrong_sup.file().worlds.contains_key("prep_sup"),
        "wrong_sup supervisor must not adopt world into host.json"
    );
    assert!(
        !HostFile::load(wrong_dst.path())
            .unwrap()
            .worlds
            .contains_key("prep_sup"),
        "wrong_dst host.json on disk must not record world"
    );
    assert!(
        wrong_sup.live_service("prep_sup").is_none(),
        "wrong_sup supervisor must not start world"
    );
    assert!(
        !wrong_dst.path().join(".migrations").exists(),
        "wrong_dst .migrations directory must not be created"
    );
    assert!(
        read_inbound_marker(wrong_dst.path(), "prep_sup")
            .unwrap()
            .is_none(),
        "wrong_dst must have no inbound marker"
    );

    let rec_after = read_migration_record(src.path(), "prep_sup")
        .unwrap()
        .unwrap();
    assert_eq!(rec_after.phase, MigrationPhase::Prepared);
    assert_eq!(rec_after.target_root, Some(bound_dst.path().to_path_buf()));
    assert_eq!(
        src_sup.file().worlds["prep_sup"].state,
        LifecycleState::Asleep
    );

    // Resuming against the bound `bound_dst` succeeds cleanly and starts the world Live.
    let outcome = resume_between_supervisors(&mut src_sup, &mut bound_sup, "prep_sup", &live_opts)
        .await
        .unwrap();
    assert_eq!(outcome.phase, MigrationPhase::Committed);
    assert!(outcome.resumed);
    assert_eq!(outcome.target_state, LifecycleState::Live);
    assert_eq!(
        src_sup.file().worlds["prep_sup"].state,
        LifecycleState::Archived
    );
    assert_eq!(
        bound_sup.file().worlds["prep_sup"].state,
        LifecycleState::Live
    );
    assert!(bound_sup.live_service("prep_sup").is_some());
    assert!(!wrong_dst.path().join("prep_sup").exists());
    assert!(wrong_sup.live_service("prep_sup").is_none());

    src_sup.shutdown().await.unwrap();
    bound_sup.shutdown().await.unwrap();
    wrong_sup.shutdown().await.unwrap();
}
