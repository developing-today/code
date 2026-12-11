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
    use crate::world::WorldScopes;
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
}
