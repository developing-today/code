//! Template worlds (create, resume, gap records) and offline program
//! install acts on a durable world. Extracted from `world_store.rs` for
//! the production-line guard (#1411): moves only, no behaviour change.

use super::*;

/// Project a durable world on disk into a template source (#8282).
///
/// Reads `dir/journal.jsonl` as [`fork_world`] does, tolerating a torn
/// final entry, and hands the entries to
/// [`crate::world_template::template_source_from_journal`]. Only the
/// `kv` keys in `keep_state` become template state.
///
/// # Errors
///
/// A missing or corrupt journal, or any refusal of the projection.
pub fn template_source_from_dir(
    dir: &Path,
    keep_state: &[String],
) -> Result<crate::world_template::TemplateSource> {
    let entries = read_journal_entries(&dir.join("journal.jsonl"))?;
    Ok(crate::world_template::template_source_from_journal(
        &entries, keep_state,
    )?)
}

/// The file in a template-created world's directory that records the
/// program references the importer did not hold (v1 record §5: the
/// world is created with the gap recorded). Absent when there were
/// none.
pub const TEMPLATE_GAPS_FILE: &str = "template-gaps.json";

/// Write `bytes` to the template-gaps file at `path` crash-durably
/// (#16274): stage in a sibling temp file, sync the file, rename over
/// the final name, then sync the parent directory — the same idiom as
/// `program_registry::write_atomically`. A bare `fs::write` reports
/// success for a record a crash can tear or lose, and the only reader
/// hard-fails on a torn or absent gaps file.
#[cfg(feature = "sandbox-exec")]
pub(super) fn write_template_gaps(path: &Path, bytes: &[u8]) -> Result<()> {
    write_template_gaps_with_dir_sync(path, bytes, &sync_directory)
}

/// [`write_template_gaps`] with the directory-sync step supplied, so a
/// test can inject the post-rename sync failure that must be reported
/// instead of acknowledged as durable.
#[cfg(feature = "sandbox-exec")]
pub(super) fn write_template_gaps_with_dir_sync(
    path: &Path,
    bytes: &[u8],
    sync_dir: &dyn Fn(&Path) -> Result<()>,
) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("{} has no parent", path.display()))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)
        .with_context(|| format!("stage template gaps in {}", dir.display()))?;
    staged
        .write_all(bytes)
        .with_context(|| format!("write {}", path.display()))?;
    staged
        .as_file()
        .sync_all()
        .with_context(|| format!("sync {}", path.display()))?;
    staged
        .persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("replace {}", path.display()))?;
    sync_dir(dir).with_context(|| {
        format!(
            "{}: sync after rename; the write at {} is not durable",
            dir.display(),
            path.display()
        )
    })
}

/// Remove the template-gaps file at `path` and sync its parent
/// directory (#16274): without the directory sync a crash can
/// resurrect an already-cleared gaps file.
#[cfg(feature = "sandbox-exec")]
pub(super) fn remove_template_gaps(path: &Path) -> Result<()> {
    remove_template_gaps_with_dir_sync(path, &sync_directory)
}

/// [`remove_template_gaps`] with the directory-sync step supplied, for
/// fault injection in tests.
#[cfg(feature = "sandbox-exec")]
pub(super) fn remove_template_gaps_with_dir_sync(
    path: &Path,
    sync_dir: &dyn Fn(&Path) -> Result<()>,
) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("{} has no parent", path.display()))?;
    std::fs::remove_file(path).with_context(|| format!("remove {}", path.display()))?;
    sync_dir(dir).with_context(|| {
        format!(
            "{}: sync after remove; the removal of {} is not durable",
            dir.display(),
            path.display()
        )
    })
}

/// What [`create_world_from_template`] made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateWorld {
    /// The new world's id.
    pub world_id: String,
    /// Module hashes installed from held bundles, in template order.
    pub installed: Vec<String>,
    /// References the importer did not hold, also written to
    /// [`TEMPLATE_GAPS_FILE`] so a later install can finish them.
    pub gaps: Vec<crate::program_bundle::ProgramIdentity>,
    /// Template state keys the new world starts with.
    pub state_keys: Vec<String>,
}

/// Create a new durable world in `dir` from a resolved template import
/// (#8282, design D5).
///
/// The world gets the import's fresh id and starts with the template
/// state as its `kv` store. Each held bundle installs through the
/// ordinary bundle path ([`WorldService::install_bundle`]), so its hash,
/// signature and the world's trust list (`trusted_keys`, empty for
/// none) are checked exactly as for a sideloaded file. Unresolved
/// references are recorded in [`TEMPLATE_GAPS_FILE`]. No network is
/// used.
///
/// `dir` must be absent or empty. On any refusal the directory is left
/// as it was found, so a failed create never leaves half a world.
///
/// # Errors
///
/// A non-empty `dir`, a template naming more than one program (a world
/// runs one program), template state the world store refuses, a bundle
/// the install path refuses, and I/O failures.
#[cfg(feature = "sandbox-exec")]
pub async fn create_world_from_template(
    dir: &Path,
    import: &crate::world_template::TemplateImport,
    trusted_keys: Vec<[u8; 32]>,
    seed: u64,
) -> Result<TemplateWorld> {
    let existed = dir.exists();
    if existed {
        ensure!(
            std::fs::read_dir(dir)?.next().is_none(),
            "{} is not empty",
            dir.display()
        );
    }
    let programs = import.installs.len().saturating_add(import.gaps.len());
    ensure!(
        programs <= 1,
        "a world runs one program, and the template names {programs}"
    );
    let result = populate_template_world(dir, import, trusted_keys, seed).await;
    if result.is_err() {
        // The directory was absent or empty: put it back that way.
        let _ = std::fs::remove_dir_all(dir);
        if existed {
            let _ = std::fs::create_dir_all(dir);
        }
    }
    result
}

#[cfg(feature = "sandbox-exec")]
async fn populate_template_world(
    dir: &Path,
    import: &crate::world_template::TemplateImport,
    trusted_keys: Vec<[u8; 32]>,
    seed: u64,
) -> Result<TemplateWorld> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    {
        let (mut journal, _) = FileJournal::open(&dir.join("journal.jsonl"), &import.world_id)?;
        if !import.roles.is_empty() {
            journal.append(&JournalEntry::TemplateRolesSet {
                roles: import.roles.clone(),
            })?;
        }
        for (key, value) in &import.state {
            journal.append(&JournalEntry::KvSet {
                key: key.clone(),
                value: value.clone(),
            })?;
        }
    }

    // Opening re-checks every seeded entry against the store's bounds,
    // so template state the world could not hold refuses here.
    let admin = {
        use rand::RngExt as _;
        format!("{:032x}", rand::rng().random::<u128>())
    };
    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let service_admin = admin.clone();
    let (service, _) = open_world(
        dir,
        &import.world_id,
        WorldLimits::default(),
        crate::world_limits::RuntimeLimits::default(),
        move |handle| {
            WorldService::new(handle, Some(service_admin))
                .with_blob_store(blobs)
                .with_module_trust_keys(trusted_keys)
        },
    )
    .await
    .context("open the new world")?;

    let mut installed = Vec::new();
    for bundle in &import.installs {
        let identity = bundle.identity();
        let (hash, _) = service
            .install_bundle(Some(&admin), &bundle.to_bytes(), seed)
            .await
            .map_err(|error| {
                anyhow::anyhow!(
                    "install {}/{}@{}: {error}",
                    identity.author,
                    identity.name,
                    identity.version
                )
            })?;
        installed.push(hash);
    }
    // Stop the actor rather than only dropping the service, so its
    // journal lock is released and the world can be opened again.
    service
        .world()
        .shutdown()
        .await
        .context("close the world")?;

    if !import.gaps.is_empty() {
        let path = dir.join(TEMPLATE_GAPS_FILE);
        let mut text = serde_json::to_vec_pretty(&import.gaps)?;
        text.push(b'\n');
        write_template_gaps(&path, &text)?;
    }
    Ok(TemplateWorld {
        world_id: import.world_id.clone(),
        installed,
        gaps: import.gaps.clone(),
        state_keys: import.state.keys().cloned().collect(),
    })
}

/// What [`resume_template_world`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateResume {
    /// Module hashes installed from bundles that filled a gap.
    pub installed: Vec<String>,
    /// References still unresolved; [`TEMPLATE_GAPS_FILE`] now lists
    /// exactly these, and is removed when none are left.
    pub gaps: Vec<crate::program_bundle::ProgramIdentity>,
}

/// Finish a template-created world's recorded gaps from bundles the
/// importer now holds (v1 record §5: a gap is resumable).
///
/// Each gap resolves exactly as at create time
/// ([`crate::world_template::TemplateImport::resolve_gaps`]): only an
/// exact identity match fills it, and the same version under another
/// hash is refused as a provenance violation. Filled gaps install
/// through [`WorldService::install_bundle`] with the world's trust list
/// (`trusted_keys`). A world that already runs a program is refused,
/// because an install would replace it.
///
/// # Errors
///
/// A directory with no recorded gaps, a world that already runs a
/// program, a provenance violation, a bundle the install path refuses,
/// and I/O failures.
#[cfg(feature = "sandbox-exec")]
pub async fn resume_template_world(
    dir: &Path,
    held: &[crate::program_bundle::ProgramBundle],
    trusted_keys: Vec<[u8; 32]>,
    seed: u64,
) -> Result<TemplateResume> {
    let gaps_path = dir.join(TEMPLATE_GAPS_FILE);
    let text = std::fs::read(&gaps_path)
        .with_context(|| format!("{} records no template gaps", dir.display()))?;
    let gaps: Vec<crate::program_bundle::ProgramIdentity> = serde_json::from_slice(&text)
        .with_context(|| format!("{} is corrupt", gaps_path.display()))?;
    let entries = read_journal_entries(&dir.join("journal.jsonl"))?;
    let Some(JournalEntry::Created { world_id, .. }) = entries.first() else {
        bail!("{} has no Created header", dir.display());
    };
    let mut import = crate::world_template::TemplateImport {
        world_id: world_id.clone(),
        roles: Vec::new(),
        state: std::collections::BTreeMap::new(),
        installs: Vec::new(),
        gaps,
    };
    import.resolve_gaps(held)?;
    if import.installs.is_empty() {
        return Ok(TemplateResume {
            installed: Vec::new(),
            gaps: import.gaps,
        });
    }

    let admin = {
        use rand::RngExt as _;
        format!("{:032x}", rand::rng().random::<u128>())
    };
    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let service_admin = admin.clone();
    let (service, report) = open_world(
        dir,
        &import.world_id,
        WorldLimits::default(),
        crate::world_limits::RuntimeLimits::default(),
        move |handle| {
            WorldService::new(handle, Some(service_admin))
                .with_blob_store(blobs)
                .with_module_trust_keys(trusted_keys)
        },
    )
    .await
    .context("open the world")?;
    if let Some(active) = report.module_hash {
        bail!("the world already runs program {active}, and installing a gap would replace it");
    }
    let mut installed = Vec::new();
    for bundle in &import.installs {
        let identity = bundle.identity();
        let (hash, _) = service
            .install_bundle(Some(&admin), &bundle.to_bytes(), seed)
            .await
            .map_err(|error| {
                anyhow::anyhow!(
                    "install {}/{}@{}: {error}",
                    identity.author,
                    identity.name,
                    identity.version
                )
            })?;
        installed.push(hash);
    }
    // Stop the actor rather than only dropping the service, so its
    // journal lock is released and the world can be opened again.
    service
        .world()
        .shutdown()
        .await
        .context("close the world")?;

    if import.gaps.is_empty() {
        remove_template_gaps(&gaps_path)?;
    } else {
        let mut text = serde_json::to_vec_pretty(&import.gaps)?;
        text.push(b'\n');
        write_template_gaps(&gaps_path, &text)?;
    }
    Ok(TemplateResume {
        installed,
        gaps: import.gaps,
    })
}

/// A durable world opened offline for one owner act on its program
/// install (#8546): the service and the one-off admin secret it accepts.
#[cfg(feature = "sandbox-exec")]
pub(super) struct OfflineWorld {
    pub(super) service: WorldService,
    pub(super) admin: String,
}

#[cfg(feature = "sandbox-exec")]
impl OfflineWorld {
    /// Open the world in `dir` with a fresh admin secret, trusting
    /// `trusted_keys` for bundle installs. A world that a running host
    /// holds is refused by the journal lock.
    pub(super) async fn open(dir: &Path, trusted_keys: Vec<[u8; 32]>) -> Result<Self> {
        let entries = read_journal_entries(&dir.join("journal.jsonl"))?;
        let Some(JournalEntry::Created { world_id, .. }) = entries.first() else {
            bail!("{} has no Created header", dir.display());
        };
        let admin = {
            use rand::RngExt as _;
            format!("{:032x}", rand::rng().random::<u128>())
        };
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let service_admin = admin.clone();
        let (service, _) = open_world(
            dir,
            world_id,
            WorldLimits::default(),
            crate::world_limits::RuntimeLimits::default(),
            move |handle| {
                WorldService::new(handle, Some(service_admin))
                    .with_blob_store(blobs)
                    .with_module_trust_keys(trusted_keys)
            },
        )
        .await
        .context("open the world")?;
        Ok(Self { service, admin })
    }

    /// Stop the actor rather than only dropping the service, so its
    /// journal lock is released and the world can be opened again.
    pub(super) async fn close(self) -> Result<()> {
        self.service
            .world()
            .shutdown()
            .await
            .context("close the world")
    }
}

/// Apply a program bundle update to a durable world on disk (#8546),
/// offline: the same verification, envelope decision and carried-state
/// upgrade as [`WorldService::update_bundle`]. Without `approved`, a
/// pinned install or an out-of-envelope candidate returns
/// [`crate::program_update::BundleUpdate::ApprovalRequired`] and changes
/// nothing.
///
/// # Errors
///
/// The world cannot be opened or closed, or the update is refused or
/// rolled back ([`crate::program_update::BundleUpdateError`]); every
/// refusal leaves the running program and its install record as they
/// were.
#[cfg(feature = "sandbox-exec")]
pub async fn update_world_program(
    dir: &Path,
    bundle: &[u8],
    trusted_keys: Vec<[u8; 32]>,
    seed: u64,
    approved: bool,
) -> Result<crate::program_update::BundleUpdate> {
    let world = OfflineWorld::open(dir, trusted_keys).await?;
    let result = world
        .service
        .update_bundle(Some(&world.admin), bundle, seed, approved)
        .await;
    world.close().await?;
    Ok(result?)
}

/// Change how a durable world's bundle install follows later versions
/// (#8546), offline and journaled. Returns whether the policy changed.
///
/// # Errors
///
/// The world cannot be opened or closed, runs no bundle install, or the
/// journal write fails.
#[cfg(feature = "sandbox-exec")]
pub async fn set_world_install_policy(
    dir: &Path,
    policy: crate::world::InstallPolicy,
) -> Result<bool> {
    let world = OfflineWorld::open(dir, Vec::new()).await?;
    let result = world
        .service
        .set_install_policy(Some(&world.admin), policy)
        .await;
    world.close().await?;
    result
}

/// What a durable world's bundle install is and which offered records
/// are later releases of its line (#8546), offline. Changes nothing.
///
/// # Errors
///
/// The world cannot be opened or closed, or runs no bundle install.
#[cfg(feature = "sandbox-exec")]
pub async fn discover_world_updates(
    dir: &Path,
    offered: &[crate::program_bundle::BundleRecord],
) -> Result<(
    crate::world::BundleProvenance,
    crate::program_update::Discovery,
)> {
    let world = OfflineWorld::open(dir, Vec::new()).await?;
    let installed = world.service.active_bundle_provenance().await;
    let discovery = world.service.discover_updates(offered).await;
    world.close().await?;
    let discovery = discovery?;
    let installed = installed.ok_or(crate::program_update::BundleUpdateError::NotABundleInstall)?;
    Ok((installed, discovery))
}
#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn template_gaps_filename_is_stable_and_empty_dir_fails_projection() {
        assert_eq!(TEMPLATE_GAPS_FILE, "template-gaps.json");
        let Ok(dir) = tempfile::tempdir() else {
            panic!("tempdir creation should succeed");
        };
        assert!(template_source_from_dir(dir.path(), &[]).is_err());
    }

    proptest! {
        #[test]
        fn template_world_clone_eq_and_debug_roundtrip(
            world_id in "[a-z0-9_-]{1,24}",
            installed in prop::collection::vec("[0-9a-f]{8,16}", 0..4),
            state_keys in prop::collection::vec("[a-z0-9_]{1,16}", 0..6),
        ) {
            let world = TemplateWorld {
                world_id,
                installed,
                gaps: Vec::new(),
                state_keys,
            };
            prop_assert_eq!(world.clone(), world.clone());
            prop_assert!(!format!("{world:?}").is_empty(), "debug rendering must be non-empty");
        }
    }

    #[cfg(feature = "sandbox-exec")]
    mod sandbox_exec_props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn template_gaps_write_overwrite_and_remove_roundtrip(
                first in prop::collection::vec(any::<u8>(), 0..256),
                second in prop::collection::vec(any::<u8>(), 0..256),
            ) {
                let Ok(dir) = tempfile::tempdir() else {
                    prop_assert!(false, "tempdir creation should succeed");
                    unreachable!();
                };
                let path = dir.path().join(TEMPLATE_GAPS_FILE);

                let w1 = write_template_gaps_with_dir_sync(&path, &first, &|_| Ok(()));
                prop_assert!(w1.is_ok(), "first write failed: {:?}", w1.err());
                let r1 = std::fs::read(&path);
                prop_assert!(r1.is_ok());
                if let Ok(bytes) = r1 {
                    prop_assert_eq!(bytes, first);
                }

                let w2 = write_template_gaps_with_dir_sync(&path, &second, &|_| Ok(()));
                prop_assert!(w2.is_ok(), "overwrite failed: {:?}", w2.err());
                let r2 = std::fs::read(&path);
                prop_assert!(r2.is_ok());
                if let Ok(bytes) = r2 {
                    prop_assert_eq!(bytes, second);
                }

                let rem = remove_template_gaps_with_dir_sync(&path, &|_| Ok(()));
                prop_assert!(rem.is_ok(), "remove failed: {:?}", rem.err());
                prop_assert!(!path.exists());
            }

            #[test]
            fn template_gaps_propagates_dir_sync_errors(
                payload in prop::collection::vec(any::<u8>(), 0..128),
            ) {
                let Ok(dir) = tempfile::tempdir() else {
                    prop_assert!(false, "tempdir creation should succeed");
                    unreachable!();
                };
                let path = dir.path().join(TEMPLATE_GAPS_FILE);

                let write_err = write_template_gaps_with_dir_sync(
                    &path,
                    &payload,
                    &|_| Err(anyhow::anyhow!("injected dir sync failure")),
                );
                prop_assert!(write_err.is_err());

                let remove_err = remove_template_gaps_with_dir_sync(
                    &path,
                    &|_| Err(anyhow::anyhow!("injected dir sync failure")),
                );
                prop_assert!(remove_err.is_err());
            }
        }
    }
}
