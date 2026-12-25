//! Live world migration between hosts (#20627, hosted worlds v3 R1 on
//! #6285): export, transfer, import, with the world's identity kept.
//!
//! Migration reuses the custody primitives and adds no new format: the
//! source writes an ordinary signed export ([`crate::world_export`]), the
//! operator carries the file to the target host, and the target restores
//! it with the plain import, which pins the source key and refuses a world
//! ID it already holds (the collision rule recorded in
//! [`super::live`]). Membership rides inside the signed set; operator pins
//! stay home (see the module docs of [`crate::world_export`]).
//!
//! ## Handoff atomicity (decided)
//!
//! - **The fence.** The source stops accepting writes when
//!   [`Supervisor::migrate_out`] drains the world (a live world is stopped
//!   first) and records it archived *before* it exports. Archived is the
//!   one state nothing wakes: wake-on-connect, an operator start and
//!   automation all refuse it. So the export is taken from a journal no
//!   writer can reach, and its head is the handoff head: every write the
//!   source accepted is in the file, and the source accepts none after it.
//! - **The marker.** Once the export is written, the world's record keeps a
//!   [`MigrationOut`] naming that head, the journal digest, the signing key
//!   and the file. While it stands, a plain restore of the world is refused
//!   (the check lives in the lifecycle transition itself, so the running
//!   host's control path and the serving node both obey it): restoring would
//!   let two hosts write one world and fork it.
//! - **Resume.** Every step before the import is repeatable. Running
//!   `migrate_out` again on the fenced world writes a fresh export of the
//!   same head (nothing can have changed it) and moves the marker to the new
//!   file, so a lost or damaged transfer is redone, never patched. On the
//!   target, a retried import of a file that already landed is refused by
//!   the collision rule, so it can never land twice.
//! - **Rollback.** [`Supervisor::abort_migration`] clears the marker and
//!   restores the world asleep on the source. It is the operator's explicit
//!   act, and only correct when the target never adopted the world: no host
//!   can see the other side, so the source does not guess. A failed export
//!   rolls itself back: a world fenced by this call goes back to asleep and
//!   no marker is written.
//! - **Completion.** After the target has imported and serves the world, the
//!   source operator keeps the fenced world as a cold copy or deletes it
//!   (`id host delete-world`, which leaves the deletion tombstone).
//!
//! Re-pointing clients at the new host is an address change outside the
//! world (DNS, an invite link, a peer ticket), deferred on #20627: nothing
//! in the journal names the host serving it.
//!
//! A host file rebuilt from the directories forgets lifecycle state, the
//! marker included, exactly as it forgets an archive; that rebuild is a
//! recovery act an operator takes knowingly.

use super::*;

/// The source host's record that it handed a world to another host
/// (#20627): the fenced head and the export that carries it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationOut {
    /// Unix seconds (UTC) when the export was written.
    pub at_secs: u64,
    /// Journal entries in the export: the handoff head.
    pub journal_entries: u64,
    /// Lowercase hex of the blake3 hash of the exported journal bytes.
    pub journal_digest: String,
    /// Lowercase hex of the key that signed the export: what the target
    /// operator pins when importing.
    pub source: String,
    /// The export file written for the target host.
    pub file: PathBuf,
}

/// Reserved nested host-root directory for verified, not-yet-adopted
/// migration candidates. Host-file rebuild only adopts immediate journal dirs.
const MIGRATION_STAGING_DIR: &str = ".migration-staging";

/// Versioned receipt for a verified new-ID import candidate. Memberships
/// remain pending; this record is not authority to serve the candidate.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationCandidateRecord {
    /// Stable candidate-record format.
    pub format: String,
    /// World identity that signed the source export.
    pub source_world_id: String,
    /// Fresh identity written to the staged target journal.
    pub target_world_id: String,
    /// Lowercase hex source key pinned by the importer.
    pub source_public_key: String,
    /// Digest of the exact signed source-export file used for idempotent retry.
    pub source_export_digest: String,
    /// Journal digest claimed by the source manifest.
    pub source_journal_digest: String,
    /// Journal entries claimed by the source manifest.
    pub source_entries: u64,
    /// Digest of the staged target journal after its new-ID fork record.
    pub target_journal_digest: String,
    /// The target must remain unregistered until policy memberships are reissued.
    pub membership_reissue_required: bool,
}

/// A source-verified target candidate. `world_dir` is nested under the
/// host's migration-staging directory and is not registered or served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedMigrationCandidate {
    /// The durable source/target identity and content receipt.
    pub record: MigrationCandidateRecord,
    /// Staged target world directory, not an immediate host-root world.
    pub world_dir: PathBuf,
}

impl HostLifecycle {
    /// Verify a signed source export and prepare a distinct, unregistered
    /// target ID. The source remains authoritative; membership reissue and
    /// adoption are deliberately separate later steps.
    pub async fn prepare_migration_candidate(
        &self,
        export_path: &Path,
        pinned_source: [u8; 32],
        target_world_id: &str,
    ) -> anyhow::Result<PreparedMigrationCandidate> {
        // The target ID becomes a directory name under the staging root
        // and, on adoption, under the host root itself, so it must pass
        // the same plain-name containment check as every other world
        // name (#25201): absolute, `..`, separator-bearing, over-long
        // and reserved (host file / snapshot dir) names are refused
        // before any join. The staging dir name is reserved too.
        if validate_name(target_world_id).is_err()
            || target_world_id == MIGRATION_STAGING_DIR
            || target_world_id.contains('\0')
            || target_world_id.trim() != target_world_id
        {
            bail!("invalid target world ID {target_world_id:?}");
        }
        if self.snapshot().worlds.contains_key(target_world_id)
            || self.root.join(target_world_id).exists()
        {
            bail!("target world ID {target_world_id:?} already exists on this host");
        }
        let export_bytes = std::fs::read(export_path)
            .with_context(|| format!("read export {}", export_path.display()))?;
        let source_export_digest = blake3::hash(&export_bytes).to_hex().to_string();
        let source_public_key = {
            let mut out = String::with_capacity(64);
            for byte in pinned_source {
                use std::fmt::Write as _;
                let _ = write!(out, "{byte:02x}");
            }
            out
        };
        let stage_root = self.root.join(MIGRATION_STAGING_DIR).join(target_world_id);
        let world_dir = stage_root.join("world");
        let receipt_path = stage_root.join("candidate.json");
        if receipt_path.is_file() {
            let existing: MigrationCandidateRecord = serde_json::from_slice(
                &std::fs::read(&receipt_path)
                    .with_context(|| format!("read {}", receipt_path.display()))?,
            )
            .with_context(|| format!("parse {}", receipt_path.display()))?;
            let actual_journal = std::fs::read(world_dir.join(JOURNAL_FILE))
                .with_context(|| format!("read staged journal in {}", world_dir.display()))?;
            let actual_digest = blake3::hash(&actual_journal).to_hex().to_string();
            anyhow::ensure!(
                existing.target_world_id == target_world_id
                    && existing.source_public_key == source_public_key
                    && existing.source_export_digest == source_export_digest
                    && existing.target_journal_digest == actual_digest,
                "existing staged candidate {target_world_id:?} does not match this export"
            );
            return Ok(PreparedMigrationCandidate {
                record: existing,
                world_dir,
            });
        }
        std::fs::create_dir_all(&stage_root)
            .with_context(|| format!("create {}", stage_root.display()))?;
        let tmp_import = stage_root.join("source-import");
        if tmp_import.exists() {
            std::fs::remove_dir_all(&tmp_import)
                .with_context(|| format!("remove stale {}", tmp_import.display()))?;
        }
        let manifest =
            crate::world_export::import_world_from_file(export_path, &tmp_import, pinned_source)
                .await?;
        if manifest.world == target_world_id {
            let _ = std::fs::remove_dir_all(&tmp_import);
            bail!(
                "target world ID must differ from source world ID {:?}",
                manifest.world
            );
        }
        if world_dir.exists() {
            let _ = std::fs::remove_dir_all(&world_dir);
        }
        let fork_res = crate::world_store::fork_world(
            &tmp_import,
            &world_dir,
            &crate::world_store::ForkSpec {
                from_world_id: manifest.world.clone(),
                to_world_id: target_world_id.to_owned(),
                template: false,
            },
        );
        let _ = std::fs::remove_dir_all(&tmp_import);
        fork_res?;
        let target_journal = std::fs::read(world_dir.join(JOURNAL_FILE))
            .with_context(|| format!("read staged journal in {}", world_dir.display()))?;
        let target_journal_digest = blake3::hash(&target_journal).to_hex().to_string();
        let record = MigrationCandidateRecord {
            format: "id.migration-candidate.v1".to_owned(),
            source_world_id: manifest.world,
            target_world_id: target_world_id.to_owned(),
            source_public_key,
            source_export_digest,
            source_journal_digest: manifest.journal_digest,
            source_entries: manifest.entries,
            target_journal_digest,
            membership_reissue_required: true,
        };
        let receipt_tmp = stage_root.join("candidate.json.tmp");
        let receipt_bytes = serde_json::to_vec_pretty(&record)?;
        id_core::durable_write::write_durable(&receipt_path, &receipt_tmp, &receipt_bytes)
            .with_context(|| format!("durably write {}", receipt_path.display()))?;
        Ok(PreparedMigrationCandidate { record, world_dir })
    }
}

/// Refuse moving a migrated-out world off its fence: a restore of a world
/// another host may now serve would fork it.
pub(super) fn check_fence(name: &str, record: &WorldRecord, to: LifecycleState) -> Result<()> {
    if let Some(migration) = &record.migrated_out
        && to != LifecycleState::Archived
    {
        bail!(
            "world {name:?} was migrated out of this host at journal entry {} \
             (export {}): abort the migration to serve it here again, and only \
             if the target host never adopted it",
            migration.journal_entries,
            migration.file.display()
        );
    }
    Ok(())
}

impl Supervisor {
    /// Hand `name` to another host (#20627): stop it if live, fence it
    /// archived, export it signed to the new file `path`, and record the
    /// handoff head in the world's [`MigrationOut`] marker.
    ///
    /// Running it again on a fenced world re-exports the same head to a new
    /// file and moves the marker there (resuming a failed transfer).
    ///
    /// # Errors
    ///
    /// Fails before changing anything for a non-operator actor, a host with
    /// no signing key, an existing `path` and an unknown world. A failed
    /// stop leaves the world as the stop left it. A failed export removes
    /// what it wrote, writes no marker and, when this call fenced the world,
    /// records it asleep again.
    pub async fn migrate_out(
        &mut self,
        name: &str,
        path: &Path,
        actor: &str,
    ) -> Result<MigrationOut> {
        check_operator_actor(actor)?;
        if self.signing_key.is_none() {
            bail!("this host has no signing key for exports");
        }
        if path.try_exists()? {
            bail!("{} already exists", path.display());
        }
        let state = self
            .file
            .worlds
            .get(name)
            .map(|record| record.state)
            .with_context(|| format!("no world {name:?} in this data root"))?;
        if state == LifecycleState::Live {
            self.stop(name, actor).await?;
        }
        let fenced_here = state != LifecycleState::Archived;
        if fenced_here {
            self.archive(name, actor)?;
        }
        match self.export_fenced(name, path).await {
            Ok(manifest) => {
                let migration = MigrationOut {
                    at_secs: now_secs(),
                    journal_entries: manifest.entries,
                    journal_digest: manifest.journal_digest,
                    source: manifest.source,
                    file: path.to_path_buf(),
                };
                let mut next = self.file.clone();
                next.record_mut(name)?.migrated_out = Some(migration.clone());
                next.save(&self.root)?;
                self.file = next;
                Ok(migration)
            }
            Err(error) => {
                let _ = std::fs::remove_file(path);
                if fenced_here {
                    let mut next = self.file.clone();
                    if let Some(record) = next.worlds.get_mut(name) {
                        record.state = LifecycleState::Asleep;
                        record.history.pop();
                    }
                    next.save(&self.root)?;
                    self.file = next;
                }
                Err(error).with_context(|| format!("migrating world {name:?} out"))
            }
        }
    }

    /// Take back a migration of `name` (#20627): clear its marker and
    /// restore it asleep, so this host serves it again. Correct only when
    /// the target host never adopted the world.
    ///
    /// # Errors
    ///
    /// Fails for a non-operator actor, an unknown world, a world with no
    /// migration recorded, and a failed save (nothing changes then).
    pub fn abort_migration(&mut self, name: &str, actor: &str) -> Result<()> {
        check_operator_actor(actor)?;
        let mut next = self.file.clone();
        if next.record_mut(name)?.migrated_out.take().is_none() {
            bail!("world {name:?} has no migration to abort");
        }
        next.transition(name, LifecycleState::Asleep, actor, now_secs())?;
        next.save(&self.root)?;
        self.file = next;
        Ok(())
    }

    /// Open the fenced world outside the live set, export it, shut it down.
    async fn export_fenced(&self, name: &str, path: &Path) -> Result<ExportManifest> {
        let key = self
            .signing_key
            .as_ref()
            .context("this host has no signing key for exports")?;
        let (service, _report) = self.open_unrecorded(name).await?;
        let exported = export_world_to_file(&service, key, path).await;
        let shut = service.world().shutdown().await;
        let manifest = exported?;
        shut.with_context(|| format!("shutting world {name:?} down after its export"))?;
        if manifest.world != name {
            bail!(
                "the export of {name:?} names world {:?}; refusing to migrate it",
                manifest.world
            );
        }
        Ok(manifest)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world::{JournalEntry, WorldScopes};
    use proptest::prelude::*;
    use tempfile::TempDir;

    const OPERATOR: &str = "test-operator";

    /// A host on a fresh root holding `alpha` live, with one chat line in
    /// its journal, and a signing key.
    async fn source_host() -> (TempDir, Supervisor) {
        let root = TempDir::new().unwrap();
        let dir = root.path().join("alpha");
        std::fs::create_dir_all(dir.join("modules")).unwrap();
        std::fs::write(dir.join(JOURNAL_FILE), "").unwrap();
        let mut sup = Supervisor::open(root.path()).await.unwrap();
        sup.set_signing_key(SigningKey::from_bytes(&[9; 32]));
        sup.start("alpha", OPERATOR).await.unwrap();
        let world = sup.live["alpha"].service.world();
        let (_, ann) = world.issue("ann", WorldScopes::GUEST).await.unwrap();
        world.chat(ann, "before the move").await.unwrap();
        (root, sup)
    }

    fn pinned() -> [u8; 32] {
        *SigningKey::from_bytes(&[9; 32]).verifying_key().as_bytes()
    }

    // Oracle (#20627 handoff atomicity): the export is taken behind the
    // archived fence, so the target's journal is byte for byte the
    // source's at the recorded head; the source then refuses to wake or
    // restore the world while the marker stands.
    #[tokio::test]
    async fn migrate_out_fences_the_source_and_the_target_imports_its_head() {
        let (root, mut sup) = source_host().await;
        let transfer = TempDir::new().unwrap();
        let path = transfer.path().join("alpha.idexport");

        let migration = sup.migrate_out("alpha", &path, OPERATOR).await.unwrap();
        let record = &sup.file().worlds["alpha"];
        assert_eq!(record.state, LifecycleState::Archived);
        assert_eq!(record.migrated_out.as_ref(), Some(&migration));
        assert!(!sup.live.contains_key("alpha"), "the source drained it");
        assert_eq!(migration.file, path);
        assert!(migration.journal_entries > 0);

        // The marker survives a reload of the host file.
        let reloaded = HostFile::load(root.path()).unwrap();
        assert_eq!(
            reloaded.worlds["alpha"].migrated_out,
            Some(migration.clone())
        );

        // Nothing serves the world here any more.
        assert!(sup.start("alpha", OPERATOR).await.is_err());
        let refused = sup.restore("alpha", OPERATOR).unwrap_err();
        assert!(
            format!("{refused:#}").contains("migrated out"),
            "{refused:#}"
        );
        assert_eq!(sup.file().worlds["alpha"].state, LifecycleState::Archived);

        // The target imports exactly the fenced journal.
        let target = TempDir::new().unwrap();
        let manifest = import_into_root(target.path(), &path, pinned(), "target-operator")
            .await
            .unwrap();
        assert_eq!(manifest.entries, migration.journal_entries);
        assert_eq!(manifest.journal_digest, migration.journal_digest);
        assert_eq!(
            std::fs::read(target.path().join("alpha").join(JOURNAL_FILE)).unwrap(),
            std::fs::read(root.path().join("alpha").join(JOURNAL_FILE)).unwrap(),
        );
        // A retried import of the same file cannot land twice.
        assert!(
            import_into_root(target.path(), &path, pinned(), "target-operator")
                .await
                .is_err()
        );
    }

    // Oracle (#20627 resume): a second migrate-out of the fenced world
    // writes a fresh export of the same head and moves the marker.
    #[tokio::test]
    async fn migrate_out_again_reexports_the_same_head() {
        let (_root, mut sup) = source_host().await;
        let transfer = TempDir::new().unwrap();
        let first = sup
            .migrate_out("alpha", &transfer.path().join("one.idexport"), OPERATOR)
            .await
            .unwrap();
        let history = sup.file().worlds["alpha"].history.len();
        let second_path = transfer.path().join("two.idexport");
        let second = sup
            .migrate_out("alpha", &second_path, OPERATOR)
            .await
            .unwrap();
        assert_eq!(second.journal_entries, first.journal_entries);
        assert_eq!(second.journal_digest, first.journal_digest);
        assert_eq!(
            sup.file().worlds["alpha"]
                .migrated_out
                .as_ref()
                .unwrap()
                .file,
            second_path
        );
        // Fenced once: the resume added no transition.
        assert_eq!(sup.file().worlds["alpha"].history.len(), history);
    }

    // Oracle (#20627 rollback): aborting clears the marker and the
    // source serves the world again from the same journal.
    #[tokio::test]
    async fn abort_migration_restores_the_source() {
        let (_root, mut sup) = source_host().await;
        let transfer = TempDir::new().unwrap();
        sup.migrate_out("alpha", &transfer.path().join("a.idexport"), OPERATOR)
            .await
            .unwrap();
        sup.abort_migration("alpha", OPERATOR).unwrap();
        let record = &sup.file().worlds["alpha"];
        assert_eq!(record.state, LifecycleState::Asleep);
        assert_eq!(record.migrated_out, None);
        sup.start("alpha", OPERATOR).await.unwrap();
        // With no migration left, a second abort is refused.
        sup.stop("alpha", OPERATOR).await.unwrap();
        assert!(sup.abort_migration("alpha", OPERATOR).is_err());
    }

    // A refused migrate-out changes nothing: no key, an existing file,
    // an automated actor.
    #[tokio::test]
    async fn refused_migrate_out_leaves_the_world_live() {
        let (_root, mut sup) = source_host().await;
        let transfer = TempDir::new().unwrap();
        let taken = transfer.path().join("taken.idexport");
        std::fs::write(&taken, b"occupied").unwrap();
        assert!(sup.migrate_out("alpha", &taken, OPERATOR).await.is_err());
        assert!(
            sup.migrate_out("alpha", &transfer.path().join("x"), IDLE_CLOSE)
                .await
                .is_err()
        );
        sup.signing_key = None;
        assert!(
            sup.migrate_out("alpha", &transfer.path().join("y"), OPERATOR)
                .await
                .is_err()
        );
        assert_eq!(sup.file().worlds["alpha"].state, LifecycleState::Live);
        assert_eq!(sup.file().worlds["alpha"].migrated_out, None);
        assert!(sup.live.contains_key("alpha"));
        assert_eq!(std::fs::read(&taken).unwrap(), b"occupied");
    }

    // Oracle: a signed source export can be staged under a distinct target ID
    // without changing the source or registering/serving the candidate. Repeating
    // the same import is idempotent and returns the same verified candidate.
    #[tokio::test]
    async fn migration_candidate_is_verified_unregistered_and_idempotent() {
        let (source_root, source) = source_host().await;
        let source_journal =
            std::fs::read(source_root.path().join("alpha").join(JOURNAL_FILE)).unwrap();
        let export_root = TempDir::new().unwrap();
        let export_path = export_root.path().join("alpha.idexport");
        let source_manifest = source.export("alpha", &export_path).await.unwrap();
        let target_root = TempDir::new().unwrap();
        let target = HostLifecycle::open(target_root.path()).unwrap();
        let host_file_before = std::fs::read(HostFile::path_for(target_root.path())).unwrap();

        let candidate = target
            .prepare_migration_candidate(&export_path, pinned(), "alpha-target")
            .await
            .unwrap();
        assert_eq!(candidate.record.source_world_id, "alpha");
        assert_eq!(candidate.record.target_world_id, "alpha-target");
        assert_eq!(
            candidate.record.source_journal_digest,
            source_manifest.journal_digest
        );
        assert!(candidate.record.membership_reissue_required);
        assert!(
            candidate.world_dir.starts_with(
                target_root
                    .path()
                    .join(MIGRATION_STAGING_DIR)
                    .join("alpha-target")
            )
        );
        assert!(!target_root.path().join("alpha-target").exists());
        assert!(!target.snapshot().worlds.contains_key("alpha-target"));
        assert_eq!(
            std::fs::read(HostFile::path_for(target_root.path())).unwrap(),
            host_file_before,
            "preparing a candidate must not modify the target host registry"
        );
        assert_eq!(
            std::fs::read(source_root.path().join("alpha").join(JOURNAL_FILE)).unwrap(),
            source_journal,
            "preparing a candidate must leave the source journal byte-identical"
        );
        assert_eq!(source.file().worlds["alpha"].state, LifecycleState::Live);
        assert!(source.live.contains_key("alpha"));

        let journal = std::fs::read(candidate.world_dir.join(JOURNAL_FILE)).unwrap();
        let entries: Vec<JournalEntry> = journal
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        assert!(matches!(
            entries.first(),
            Some(JournalEntry::Created { world_id, .. }) if world_id == "alpha-target"
        ));
        assert!(matches!(
            entries.last(),
            Some(JournalEntry::Forked { from_world_id, .. }) if from_world_id == "alpha"
        ));

        let retry = target
            .prepare_migration_candidate(&export_path, pinned(), "alpha-target")
            .await
            .unwrap();
        assert_eq!(retry, candidate);
        assert_eq!(
            std::fs::read(retry.world_dir.join(JOURNAL_FILE)).unwrap(),
            journal,
            "an identical retry must not rewrite the staged target"
        );
    }

    // Oracle (#25201): a target ID that is not a plain directory name
    // is refused before the export is read or anything is staged, so
    // no join can escape the staging root or collide with reserved
    // host-root entries on adoption.
    #[tokio::test]
    async fn migration_candidate_rejects_non_plain_target_ids() {
        let target_root = TempDir::new().unwrap();
        let target = HostLifecycle::open(target_root.path()).unwrap();
        let missing_export = target_root.path().join("missing.idexport");
        let over_long = "a".repeat(129);
        for bad in [
            "/abs",
            "../escape",
            "..",
            ".",
            "a/b",
            HOST_FILE_NAME,
            SNAPSHOT_DIR_NAME,
            MIGRATION_STAGING_DIR,
            over_long.as_str(),
        ] {
            let err = target
                .prepare_migration_candidate(&missing_export, pinned(), bad)
                .await
                .unwrap_err();
            assert!(
                format!("{err:#}").contains("invalid target world ID"),
                "{bad:?}: {err:#}"
            );
        }
        assert!(
            !target_root.path().join(MIGRATION_STAGING_DIR).exists(),
            "rejected target IDs must not create the staging directory"
        );
    }

    proptest! {
        #[test]
        fn prop_migration_out_json_round_trips(
            at_secs in any::<u64>(),
            journal_entries in any::<u64>(),
            digest_bytes in any::<[u8; 32]>(),
            source_bytes in any::<[u8; 32]>(),
            filename in "[a-z0-9_.-]{1,24}",
        ) {
            let marker = MigrationOut {
                at_secs,
                journal_entries,
                journal_digest: crate::world::hex_encode(&digest_bytes),
                source: crate::world::hex_encode(&source_bytes),
                file: PathBuf::from(filename),
            };
            let json = serde_json::to_string(&marker).unwrap();
            let decoded: MigrationOut = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, marker);
        }

        #[test]
        fn prop_migration_candidate_record_round_trips_and_denies_unknown_fields(
            source_world_id in "[a-z0-9-]{1,16}",
            target_world_id in "[a-z0-9-]{1,16}",
            key_bytes in any::<[u8; 32]>(),
            export_bytes in any::<[u8; 32]>(),
            src_journal_bytes in any::<[u8; 32]>(),
            tgt_journal_bytes in any::<[u8; 32]>(),
            source_entries in any::<u64>(),
            reissue in any::<bool>(),
        ) {
            let record = MigrationCandidateRecord {
                format: "id.migration-candidate.v1".to_owned(),
                source_world_id,
                target_world_id,
                source_public_key: crate::world::hex_encode(&key_bytes),
                source_export_digest: crate::world::hex_encode(&export_bytes),
                source_journal_digest: crate::world::hex_encode(&src_journal_bytes),
                source_entries,
                target_journal_digest: crate::world::hex_encode(&tgt_journal_bytes),
                membership_reissue_required: reissue,
            };
            let mut value = serde_json::to_value(&record).unwrap();
            let decoded: MigrationCandidateRecord = serde_json::from_value(value.clone()).unwrap();
            prop_assert_eq!(decoded, record);

            if let Some(obj) = value.as_object_mut() {
                obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
            }
            prop_assert!(serde_json::from_value::<MigrationCandidateRecord>(value).is_err());
        }

        #[test]
        fn prop_check_fence_blocks_all_non_archived_transitions_when_marker_present(
            name in "[a-z0-9-]{1,16}",
            at_secs in any::<u64>(),
            journal_entries in any::<u64>(),
            has_marker in any::<bool>(),
            target_idx in 0_usize..3,
        ) {
            let target = LifecycleState::ALL[target_idx];
            let mut record: WorldRecord = serde_json::from_str(r#"{"state":"archived"}"#).unwrap();
            if has_marker {
                record.migrated_out = Some(MigrationOut {
                    at_secs,
                    journal_entries,
                    journal_digest: "aa".repeat(32),
                    source: "bb".repeat(32),
                    file: PathBuf::from("export.idexport"),
                });
            }

            let res = check_fence(&name, &record, target);
            if has_marker && target != LifecycleState::Archived {
                let err = format!("{:#}", res.unwrap_err());
                prop_assert!(err.contains("migrated out"));
                prop_assert!(err.contains(&journal_entries.to_string()));
            } else {
                prop_assert!(res.is_ok());
            }
        }
    }
}
