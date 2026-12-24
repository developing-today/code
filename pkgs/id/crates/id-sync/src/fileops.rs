//! File-level operations shared by the CLI, REPL, meta protocol and web UI.
//!
//! A "file" in `id` is a *name* (an iroh-blobs tag) pointing at an immutable
//! blob hash, plus a set of metadata tags in the [`TagStore`]. Operations that
//! touch both halves — `put`, `rename`, `copy`, `delete` — used to be
//! implemented separately in the web routes, the meta protocol and the REPL,
//! and they drifted apart (for example: copy over the meta protocol did not
//! copy metadata, and delete left metadata behind). This module is the single
//! implementation; every entry point calls it.
//!
//! # Semantics
//!
//! - [`FileOps::put`] verifies that the blob is present **before** creating the
//!   name, so a failed upload can never leave a dangling reference.
//! - [`FileOps::rename`] and [`FileOps::copy`] archive a file they replace
//!   (`<name>.archive.<unix-ts>`) and record `archive.replace` / `archive.rename`
//!   metadata. Metadata moves (rename) or is duplicated (copy) with the file,
//!   and the `name`/`file` identity tags are refreshed to the new name.
//! - [`FileOps::delete`] is a *hard* delete: the name, its metadata and its
//!   archive tags are removed. The blob bytes stay until garbage collected.
//!
//! # Name and archive contract
//!
//! - **One canonical name.** Every entry point resolves names through
//!   [`FileOps::validate_name`] / [`FileOps::validate_target`]. A stored name
//!   is never padded: leading or trailing whitespace is refused with
//!   [`FileOpError::InvalidName`], never trimmed at the store. Surfaces that
//!   want to be forgiving trim before calling in.
//! - **The archive namespace is reserved at the writer.** A name for which
//!   `is_archive_tag_name` holds (`{stem}.archive.{digits}` or the directory
//!   form `.archive/{digits}/{tail}`, unsigned ASCII digits that fit in u64,
//!   the [`archive_tag_timestamp`] rule readers share)
//!   is refused with [`FileOpError::ReservedArchiveName`]. Non-numeric or
//!   overflowing lookalikes such as `a.archive.notes` remain valid user files.
//! - **Archive references are ownership.** `archive.rename` and
//!   `archive.replace` on a live file name the archives it owns; `archive.owner`
//!   on an archive names the file it belongs to. These stay on the live name
//!   when its metadata moves onto an archive, move with the name on
//!   [`FileOps::rename`] (the source name ceases to exist), and are never copied
//!   by [`FileOps::copy`], which sets only the `archive.replace` it creates
//!   itself for a file it replaces.
//! - **Archives are dropped only with their owner.** [`FileOps::delete`]
//!   validates its name like every other entry point, so naming an archive
//!   tag itself is refused with [`FileOpError::ReservedArchiveName`]; there
//!   is no per-archive delete.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use futures_lite::StreamExt;
use iroh_blobs::{Hash, api::Store};
use thiserror::Error;

use id_store::tags::{TagStore, TagValue, now_unix};

const ARCHIVE_IDENTITY_TAG_KEYS: [&[u8]; 6] = [
    b"name",
    b"file",
    b"path",
    // Archive references describe the live file's archives, so they
    // stay on the live name when its other metadata moves onto an
    // archive. Letting one travel onto the archive subject orphans
    // every earlier archive from the live file's delete (#4574).
    b"archive.rename",
    b"archive.replace",
    // The owner back-reference belongs to the archive it names; it
    // must never travel onto another subject either.
    b"archive.owner",
];

/// Errors from file operations, distinguishable so callers can map them to
/// protocol errors or HTTP status codes.
#[derive(Debug, Error)]
pub enum FileOpError {
    /// The new name was empty or whitespace.
    #[error("name cannot be empty")]
    EmptyName,
    /// The name is rooted or contains a traversal component.
    #[error("name must be a safe relative path: {0}")]
    InvalidName(String),
    /// The name collides with the namespace used for system archives.
    #[error("name is reserved for archives: {0}")]
    ReservedArchiveName(String),
    /// Source and destination are the same name.
    #[error("new name must differ from the current name")]
    SameName,
    /// The named file does not exist.
    #[error("file not found: {0}")]
    NotFound(String),
    /// The blob to be named is not (completely) in the store.
    #[error("blob {0} is not present in the store (upload the content before naming it)")]
    BlobMissing(Hash),
    /// Any other storage failure.
    #[error(transparent)]
    Store(#[from] anyhow::Error),
}

/// Whether an error message from a server means "the blob is not (yet) there".
///
/// Clients use this to retry a `Put` while an upload is still being finalized.
pub fn is_blob_missing_message(message: &str) -> bool {
    message.contains("is not present in the store") || message.contains("blob not found")
}

/// Result of [`FileOps::rename`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameOutcome {
    /// Hash of the renamed content.
    pub hash: Hash,
    /// Archive tag created for the original name, if any.
    pub archived_original: Option<String>,
    /// Archive tag created for a file that was replaced at the destination.
    pub archived_replaced: Option<String>,
}

/// Result of [`FileOps::copy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOutcome {
    /// Hash of the copied content.
    pub hash: Hash,
    /// Archive tag created for a file that was replaced at the destination.
    pub archived_replaced: Option<String>,
}

/// Result of [`FileOps::delete`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteOutcome {
    /// Whether the name existed.
    pub existed: bool,
    /// Number of archive tags removed.
    pub archives_removed: usize,
    /// Number of metadata tags removed.
    pub metadata_removed: usize,
}

/// File operations over a blob [`Store`] and a [`TagStore`].
#[derive(Debug, Clone)]
pub struct FileOps<'a> {
    store: &'a Store,
    tags: &'a TagStore,
    blob_wait: Duration,
    /// Node that originated a write, stamped as the file's `origin` tag
    /// (#4973). `None` when the caller does not know its node id: no
    /// origin is stamped and listings show the file's origin as unknown.
    origin: Option<String>,
}

/// Serialises archive-name resolve+claim within this process (#2462).
///
/// On its own, resolving a free archive name is check-then-act: the name
/// comes back *unclaimed* and the caller claims it with a later
/// unconditional `tags().set`, so two concurrent same-second replaces of
/// one name could resolve the same candidate and the second claim would
/// silently overwrite the first replace's archive.
/// [`claim_archive_name`] holds this lock across the whole
/// resolve-and-set, so a name is never handed out unclaimed.
///
/// Scope: this is an in-process lock. It is sound because the `id` server
/// is the single process writing this tag store; a second writer process
/// sharing the store would need store-level compare-and-set instead.
static ARCHIVE_CLAIM_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// Serialize hash-bound replacement commits, including their archive metadata.
// This is separate from archive-name allocation (which commits also use).
static REPLACEMENT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The archive tag for `name` at `ts`, bumped past any archive tag that
/// already exists: `{name}.archive.{ts}`, then `{name}.archive.{ts + 1}`,
/// and so on until the name is free.
///
/// Archive names carry second-resolution timestamps, so two replaces of
/// one name within the same second would otherwise pick the same tag and
/// the second would silently overwrite the first replace's archive
/// (#1612). The suffix stays all digits: `delete` enumerates a file's
/// archives by exactly that shape, and the web layer parses the suffix
/// as the archive timestamp.
///
/// The returned name is NOT claimed: callers must go through
/// [`claim_archive_name`], which holds [`ARCHIVE_CLAIM_LOCK`]; this
/// helper may only be called with that lock held.
async fn free_archive_name(store: &Store, name: &str, ts: u64) -> Result<String> {
    let mut suffix = ts;
    loop {
        let candidate = format!("{name}.archive.{suffix}");
        if store.tags().get(&candidate).await?.is_none() {
            return Ok(candidate);
        }
        suffix = suffix
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("archive timestamp space exhausted for {name:?}"))?;
    }
}

/// The archive timestamp of `name` when it has one of the archive tag shapes
/// used by FileOps: `{stem}.archive.{ts}` with a non-empty stem and an
/// unsigned decimal `ts` that fits in u64, or the directory form
/// `.archive/{ts}/{tail}` with a non-empty tail. Readers that classify
/// archives must use this same rule so writer and reader never disagree on
/// a name.
pub fn archive_tag_timestamp(name: &str) -> Option<u64> {
    if let Some(rest) = name.strip_prefix(".archive/") {
        let (ts, tail) = rest.split_once('/')?;
        if ts.is_empty() || tail.is_empty() || !ts.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return ts.parse::<u64>().ok();
    }
    let (file_name, suffix) = name.rsplit_once(".archive.")?;
    if file_name.is_empty() || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse::<u64>().ok()
}

/// Whether `name` has the archive tag shape used by FileOps.
fn is_archive_tag_name(name: &str) -> bool {
    archive_tag_timestamp(name).is_some()
}

/// Resolve a free archive name for `name` at `ts` and claim it for
/// `hash` in the same critical section (#2462): when this returns, the
/// tag already points at `hash`, and no concurrent claim in this process
/// can receive the same name.
pub async fn claim_archive_name(store: &Store, name: &str, ts: u64, hash: Hash) -> Result<String> {
    let _guard = ARCHIVE_CLAIM_LOCK.lock().await;
    let candidate = free_archive_name(store, name, ts).await?;
    store.tags().set(&candidate, hash).await?;
    Ok(candidate)
}

/// Provenance metadata keys recorded at a file's first write (#4973):
/// the origin node and the upload (`created`) timestamp. Listings read
/// a file's origin and upload time from these tags on its own name.
pub(crate) const PROVENANCE_TAG_KEYS: [&[u8]; 2] = [b"origin", b"created"];

/// Snapshot `from`'s recorded provenance tags onto `to` (#5383).
///
/// An archive alias points at the same blob as its source but lives
/// under a new name, so without this copy a listing reports the
/// archive's origin as unknown and origin filtering misses it. Tags
/// are copied by content hash so the recorded values are preserved
/// exactly; a source with no recorded provenance leaves `to` with
/// none — unknown stays unknown, provenance is never invented.
pub async fn snapshot_provenance_tags(tags: &TagStore, from: &str, to: &str) -> Result<()> {
    for key in PROVENANCE_TAG_KEYS {
        for tag in tags.get_by_key(&tags.global, from.as_bytes(), key).await? {
            tags.set_tag_hash(
                &tags.global,
                to.as_bytes(),
                &tag.key,
                tag.value.as_ref().map(TagValue::as_bytes),
                tag.hash,
                tag.len,
            )
            .await?;
        }
    }
    Ok(())
}

impl<'a> FileOps<'a> {
    /// Create file operations over the given stores.
    pub const fn new(store: &'a Store, tags: &'a TagStore) -> Self {
        Self {
            store,
            tags,
            blob_wait: Duration::ZERO,
            origin: None,
        }
    }

    /// How long [`FileOps::put`] waits for a blob that is still being
    /// uploaded to become complete before declaring it missing.
    ///
    /// A pushing client can finish *sending* slightly before the server has
    /// finished *storing*, so a `Put` that immediately follows a push may
    /// arrive first. Servers set a few seconds here; local puts keep the
    /// default of zero, since their blob is already complete.
    #[must_use]
    pub const fn with_blob_wait(mut self, wait: Duration) -> Self {
        self.blob_wait = wait;
        self
    }

    /// Stamp writes with `origin` (a node id) as the file's origin node
    /// (#4973). The stamp is set-if-absent: the node that first wrote a
    /// file stays its origin across later writes and renames, and files
    /// written before origin stamping existed simply have no origin tag.
    #[must_use]
    pub fn with_origin(mut self, origin: String) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Whether the blob is complete, waiting up to `blob_wait` for it.
    async fn blob_present(&self, hash: Hash) -> Result<bool> {
        let deadline = Instant::now().checked_add(self.blob_wait);
        loop {
            if self
                .store
                .blobs()
                .has(hash)
                .await
                .map_err(anyhow::Error::from)?
            {
                return Ok(true);
            }
            if deadline.is_some_and(|limit| Instant::now() >= limit) {
                return Ok(false);
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// The single canonical-name rule for every FileOps entry point.
    ///
    /// A name is stored exactly as given, so any name that cannot be
    /// re-specified identically is refused rather than stored under a
    /// look-alike: leading or trailing padding, control characters, empty
    /// components (`a//b`, `a/`, `a\`), rooted names, drive prefixes, and
    /// `.`/`..` components all fail with [`FileOpError::InvalidName`]. Forgiving
    /// surfaces (CLI, REPL, web) trim user input before calling in.
    pub fn validate_name(name: &str) -> Result<(), FileOpError> {
        if name.trim().is_empty() {
            return Err(FileOpError::EmptyName);
        }
        let bytes = name.as_bytes();
        let has_windows_drive_prefix =
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if name != name.trim()
            || name.chars().any(|c| c.is_control())
            || name.starts_with('/')
            || name.starts_with('\\')
            || has_windows_drive_prefix
            || name
                .split(['/', '\\'])
                .any(|component| component.is_empty() || matches!(component, "." | ".."))
        {
            return Err(FileOpError::InvalidName(name.to_owned()));
        }
        if is_archive_tag_name(name) {
            return Err(FileOpError::ReservedArchiveName(name.to_owned()));
        }
        Ok(())
    }

    /// Validate a rename/copy target without normalising it: the target is
    /// stored verbatim, so trimming here would create the padded-value twins
    /// the canonical-name rule exists to prevent.
    fn validate_target(from: &str, to: &str) -> Result<String, FileOpError> {
        Self::validate_name(to)?;
        if from == to {
            return Err(FileOpError::SameName);
        }
        Ok(to.to_owned())
    }

    /// Archive whatever currently lives at `name`, returning the archive tag.
    async fn archive_existing(&self, name: &str, ts: u64) -> Result<Option<String>> {
        let Some(existing) = self.store.tags().get(name).await? else {
            return Ok(None);
        };
        // Archive references belong to the live file: they name the
        // archives a future delete of this file must also remove. The
        // transfer below discards them from this name (and the
        // exclusion list keeps them off the archive), so snapshot them
        // here and restore them onto the live name afterwards -
        // otherwise each replacement orphans every earlier archive.
        let mut archive_refs = Vec::new();
        for key in [&b"archive.rename"[..], &b"archive.replace"[..]] {
            for tag in self
                .tags
                .get_by_key(&self.tags.global, name.as_bytes(), key)
                .await?
            {
                if let Some(value) = tag.value.as_ref().and_then(|value| value.as_str()) {
                    archive_refs.push((key, value.to_owned()));
                }
            }
        }
        let archive = claim_archive_name(self.store, name, ts, existing.hash)
            .await
            .with_context(|| format!("archiving replaced file {name}"))?;
        self.tags
            .transfer_all_tags_except(
                &self.tags.global,
                name.as_bytes(),
                archive.as_bytes(),
                &ARCHIVE_IDENTITY_TAG_KEYS,
            )
            .await
            .with_context(|| format!("moving metadata for archived file {name}"))?;
        self.tags
            .refresh_identity_tags(&self.tags.global, archive.as_bytes())
            .await
            .with_context(|| format!("refreshing identity for archive {archive}"))?;
        // Record the live file this archive belongs to (#8815 review):
        // delete() trusts this back-reference, maintained across renames,
        // not the archive's name alone.
        if let Err(e) = self
            .tags
            .set_tag(
                &self.tags.global,
                archive.as_bytes(),
                b"archive.owner",
                Some(name.as_bytes()),
                b"",
            )
            .await
        {
            tracing::warn!("failed to set archive.owner tag on {archive}: {e:#}");
        }
        for (key, value) in &archive_refs {
            self.tags
                .set_tag(
                    &self.tags.global,
                    name.as_bytes(),
                    key,
                    Some(value.as_bytes()),
                    b"",
                )
                .await
                .with_context(|| format!("restoring archive references for {name}"))?;
        }
        Ok(Some(archive))
    }

    /// Name `hash` as `name`, after verifying the blob is complete in the store.
    ///
    /// Sets the `created` tag only if absent and always refreshes `modified`,
    /// stamps the `origin` node on a genuine first write (no `created` tag
    /// recorded yet) if one is configured, then auto-tags `name`/`file`.
    /// A legacy file that predates origin stamping keeps an unknown origin
    /// when it is overwritten: absence of an `origin` tag alone does not
    /// prove this write is the file's first.
    pub async fn put(&self, name: &str, hash: Hash) -> Result<(), FileOpError> {
        Self::validate_name(name)?;
        if !self.blob_present(hash).await? {
            return Err(FileOpError::BlobMissing(hash));
        }
        self.store
            .tags()
            .set(name, hash)
            .await
            .map_err(anyhow::Error::from)?;
        self.stamp(name, false).await;
        Ok(())
    }

    /// Install exactly `hash`, preserving different existing content as an archive.
    ///
    /// There is no temporary user name to collide with, resolve, or delete.
    /// Verify bytes before any mutation and serialize replacement commits so
    /// concurrent transfers preserve each other's installed content in archives.
    pub async fn put_replacing(&self, name: &str, hash: Hash) -> Result<(), FileOpError> {
        Self::validate_name(name)?;
        if !self.blob_present(hash).await? {
            return Err(FileOpError::BlobMissing(hash));
        }
        let _guard = REPLACEMENT_LOCK.lock().await;
        if self
            .store
            .tags()
            .get(name)
            .await
            .map_err(anyhow::Error::from)?
            .is_some_and(|existing| existing.hash == hash)
        {
            return Ok(());
        }
        let archived = self.archive_existing(name, now_unix()).await?;
        self.store
            .tags()
            .set(name, hash)
            .await
            .map_err(anyhow::Error::from)?;
        self.stamp(name, true).await;
        if let Some(archive) = archived
            && let Err(e) = self
                .tags
                .set_tag(
                    &self.tags.global,
                    name.as_bytes(),
                    b"archive.replace",
                    Some(archive.as_bytes()),
                    b"",
                )
                .await
        {
            tracing::warn!("failed to set archive.replace tag on {name}: {e:#}");
        }
        Ok(())
    }

    /// Record `created` (if absent or `reset_created`), `modified`, and identity tags.
    ///
    /// Metadata bookkeeping failures are logged, not fatal: the name already
    /// points at the right content.
    async fn stamp(&self, name: &str, reset_created: bool) {
        let ns = &self.tags.global;
        let now = now_unix().to_string();
        let subject = name.as_bytes();
        // Origin is stamped only for a genuine first write: a name with a
        // `created` tag but no `origin` tag is a legacy file whose true
        // origin is unknown and must stay unknown (Codex review, PR #5191).
        let first_write = self
            .tags
            .get_by_key(ns, subject, b"created")
            .await
            .map(|existing| existing.is_empty())
            .unwrap_or(false);
        let created = if reset_created {
            self.tags
                .set_singleton(ns, subject, b"created", Some(now.as_bytes()), b"")
                .await
        } else {
            self.tags
                .set_if_absent(ns, subject, b"created", Some(now.as_bytes()), b"")
                .await
                .map(|_| ())
        };
        if let Err(e) = created {
            tracing::warn!("failed to set created tag for {name}: {e:#}");
        }
        if let Err(e) = self
            .tags
            .set_singleton(ns, subject, b"modified", Some(now.as_bytes()), b"")
            .await
        {
            tracing::warn!("failed to set modified tag for {name}: {e:#}");
        }
        if first_write
            && let Some(origin) = &self.origin
            && let Err(e) = self
                .tags
                .set_if_absent(ns, subject, b"origin", Some(origin.as_bytes()), b"")
                .await
        {
            tracing::warn!("failed to set origin tag for {name}: {e:#}");
        }
        if let Err(e) = self.tags.auto_tag(ns, subject, None).await {
            tracing::warn!("failed to auto-tag {name}: {e:#}");
        }
    }

    /// Rename `from` to `to`.
    ///
    /// A file already at `to` is archived first. When `archive` is true the
    /// original name is also archived. Metadata follows the file.
    pub async fn rename(
        &self,
        from: &str,
        to: &str,
        archive: bool,
    ) -> Result<RenameOutcome, FileOpError> {
        let to = Self::validate_target(from, to)?;
        let hash = self
            .store
            .tags()
            .get(from)
            .await
            .map_err(anyhow::Error::from)?
            .ok_or_else(|| FileOpError::NotFound(from.to_owned()))?
            .hash;
        let ts = now_unix();

        let archived_replaced = self.archive_existing(&to, ts).await?;
        self.store
            .tags()
            .set(&to, hash)
            .await
            .map_err(anyhow::Error::from)?;

        let archived_original = if archive {
            match claim_archive_name(self.store, from, ts, hash).await {
                Ok(name) => Some(name),
                Err(e) => {
                    tracing::error!("failed to archive original {from}: {e}");
                    None
                }
            }
        } else {
            None
        };

        // The archive alias keeps the source's recorded provenance
        // (#5383): snapshot it now, before the transfer below moves
        // (and deletes) the source name's tags onto `to`.
        if let Some(archive_name) = &archived_original
            && let Err(e) = snapshot_provenance_tags(self.tags, from, archive_name).await
        {
            tracing::warn!("failed to snapshot provenance {from} -> {archive_name}: {e:#}");
        }

        self.store
            .tags()
            .delete(from)
            .await
            .map_err(anyhow::Error::from)?;

        let ns = &self.tags.global;
        if let Err(e) = self
            .tags
            .transfer_all_tags(ns, from.as_bytes(), to.as_bytes())
            .await
        {
            tracing::warn!("failed to transfer tags {from} -> {to}: {e:#}");
        }
        if let Err(e) = self.tags.refresh_identity_tags(ns, to.as_bytes()).await {
            tracing::warn!("failed to refresh identity tags for {to}: {e:#}");
        }
        for (key, value) in [
            ("archive.rename", &archived_original),
            ("archive.replace", &archived_replaced),
        ] {
            if let Some(archive_name) = value
                && let Err(e) = self
                    .tags
                    .set_tag(
                        ns,
                        to.as_bytes(),
                        key.as_bytes(),
                        Some(archive_name.as_bytes()),
                        b"",
                    )
                    .await
            {
                tracing::warn!("failed to set {key} tag on {to}: {e:#}");
            }
        }

        // Maintain the `archive.owner` back-references delete() trusts
        // (#8815 review): archives created here belong to `to`, and
        // archives already attributed to `from` follow the file to its
        // new name. A reference that fails attribution is left
        // untouched, so a forged reference can never adopt another
        // file's archive by being carried through a rename.
        for key in [&b"archive.rename"[..], &b"archive.replace"[..]] {
            let refs = match self.tags.get_by_key(ns, to.as_bytes(), key).await {
                Ok(tags) => tags,
                Err(e) => {
                    tracing::warn!("failed to read archive references on {to}: {e:#}");
                    continue;
                }
            };
            for tag in refs {
                let Some(archive_name) = tag.value.as_ref().and_then(|value| value.as_str()) else {
                    continue;
                };
                let current_owner = match read_archive_owner(self.tags, archive_name).await {
                    Ok(OwnerRead::Owner(owner)) => Some(owner),
                    Ok(OwnerRead::Absent) => None,
                    Ok(OwnerRead::Undecodable) => {
                        tracing::warn!(
                            "archive.owner on {archive_name} is undecodable; left unchanged"
                        );
                        continue;
                    }
                    Err(e) => {
                        tracing::warn!("failed to read archive.owner on {archive_name}: {e:#}");
                        continue;
                    }
                };
                let created_here = archived_original.as_deref() == Some(archive_name)
                    || archived_replaced.as_deref() == Some(archive_name);
                let follows_from = current_owner.as_deref() == Some(from);
                let legacy_owned =
                    current_owner.is_none() && is_owned_archive_tag_name(from, archive_name);
                if created_here || follows_from || legacy_owned {
                    set_archive_owner(self.tags, archive_name, &to).await;
                }
            }
        }

        Ok(RenameOutcome {
            hash,
            archived_original,
            archived_replaced,
        })
    }

    /// Copy `from` to `to` (a second name for the same content).
    ///
    /// A file already at `to` is archived first. Metadata is duplicated, the
    /// identity tags are refreshed, and the copy gets its own `created` and
    /// `modified` timestamps. Required metadata write failures are returned.
    /// This operation is not atomic: if a write fails after the destination
    /// binding or replacement archive has been written, those earlier writes
    /// remain and the destination may be partial.
    pub async fn copy(&self, from: &str, to: &str) -> Result<CopyOutcome, FileOpError> {
        let to = Self::validate_target(from, to)?;
        let hash = self
            .store
            .tags()
            .get(from)
            .await
            .map_err(anyhow::Error::from)?
            .ok_or_else(|| FileOpError::NotFound(from.to_owned()))?
            .hash;
        let ts = now_unix();

        let archived_replaced = self.archive_existing(&to, ts).await?;
        self.store
            .tags()
            .set(&to, hash)
            .await
            .map_err(anyhow::Error::from)?;

        let ns = &self.tags.global;
        // #21713 contract: propagate. A tag-copy, identity-refresh,
        // or archive.replace failure is an error the caller sees,
        // never a warn-only clean `Ok` with partial tags.
        injected_tag_copy_failure()?;
        self.tags
            .copy_all_tags_except(
                ns,
                from.as_bytes(),
                to.as_bytes(),
                &[b"archive.rename", b"archive.replace", b"archive.owner"],
            )
            .await
            .with_context(|| format!("failed to copy tags {from} -> {to}"))?;
        self.tags
            .refresh_identity_tags(ns, to.as_bytes())
            .await
            .with_context(|| format!("failed to refresh identity tags for {to}"))?;
        self.stamp(&to, true).await;
        if let Some(archive_name) = &archived_replaced {
            self.tags
                .set_tag(
                    ns,
                    to.as_bytes(),
                    b"archive.replace",
                    Some(archive_name.as_bytes()),
                    b"",
                )
                .await
                .with_context(|| format!("failed to set archive.replace tag on {to}"))?;
        }

        Ok(CopyOutcome {
            hash,
            archived_replaced,
        })
    }

    /// Hard-delete `name`: the name itself, its metadata, and its archive tags.
    pub async fn delete(&self, name: &str) -> Result<DeleteOutcome, FileOpError> {
        Self::validate_name(name)?;

        // Renames move the file identity metadata, including these archive
        // references, to the current name. Read them before deleting metadata.
        let mut archives = BTreeSet::new();
        for key in [&b"archive.rename"[..], &b"archive.replace"[..]] {
            for tag in self
                .tags
                .get_by_key(&self.tags.global, name.as_bytes(), key)
                .await?
            {
                if let Some(archive_name) = tag.value.as_ref().and_then(|value| value.as_str()) {
                    // Stored references are only actionable when FileOps
                    // attribution ties them to this file: either they point
                    // into this file's own archive namespace, or the
                    // archive carries an `archive.owner` back-reference
                    // naming this file (the provenance FileOps maintains
                    // across renames, #8815 review). Metadata may predate
                    // protocol-level reservation of these keys, so an
                    // unattributed foreign reference is never honored.
                    let owner_attributed = is_archive_tag_name(archive_name)
                        && archive_owner(self.tags, archive_name).await?.as_deref() == Some(name);
                    if is_owned_archive_tag_name(name, archive_name) || owner_attributed {
                        archives.insert(archive_name.to_owned());
                    } else {
                        tracing::warn!("ignoring invalid or foreign archive reference on {name}");
                    }
                }
            }
        }

        // Keep the legacy/current-name scan for archives without metadata.
        // Collect before mutation so a listing failure cannot leave a partial
        // hard delete behind.
        let prefix = format!("{name}.archive.");
        let mut list = self
            .store
            .tags()
            .list()
            .await
            .map_err(anyhow::Error::from)?;
        while let Some(item) = list.next().await {
            let item = item.map_err(anyhow::Error::from)?;
            let tag = String::from_utf8_lossy(item.name.as_ref()).into_owned();
            // The suffix must satisfy the shared archive_tag_timestamp
            // rule: digits that fit in u64. An overflowing digit string is
            // an ordinary user file (#13291), never an archive of this name.
            if let Some(rest) = tag.strip_prefix(&prefix)
                && !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_digit())
                && rest.parse::<u64>().is_ok()
            {
                // Keep metadata-free legacy archives owned by their name,
                // but do not let a matching name override an explicit owner
                // back-reference (or an undecodable one).
                match read_archive_owner(self.tags, &tag).await? {
                    OwnerRead::Absent => {
                        archives.insert(tag);
                    }
                    OwnerRead::Owner(owner) if owner == name => {
                        archives.insert(tag);
                    }
                    OwnerRead::Owner(_) | OwnerRead::Undecodable => {
                        tracing::warn!("ignoring foreign or undecodable archive owner on {tag}");
                    }
                }
            }
        }

        let existed = self
            .store
            .tags()
            .get(name)
            .await
            .map_err(anyhow::Error::from)?
            .is_some();
        self.store
            .tags()
            .delete(name)
            .await
            .map_err(anyhow::Error::from)?;

        let metadata_removed = self
            .tags
            .del_all_tags(&self.tags.global, name.as_bytes())
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("failed to delete metadata for {name}: {e:#}");
                0
            });

        let mut archives_removed: usize = 0;
        for tag in archives {
            match self.store.tags().delete(&tag).await {
                Ok(_) => archives_removed = archives_removed.saturating_add(1),
                Err(e) => tracing::warn!("failed to delete archive tag {tag}: {e}"),
            }
            // Archives created by rename/copy carry the replaced file's
            // metadata (archive_existing moves it onto the archive subject);
            // remove it too, or it stays searchable after the archive blob
            // tag is gone.
            if let Err(e) = self
                .tags
                .del_all_tags(&self.tags.global, tag.as_bytes())
                .await
            {
                tracing::warn!("failed to delete metadata for archive {tag}: {e:#}");
            }
        }

        Ok(DeleteOutcome {
            existed,
            archives_removed,
            metadata_removed,
        })
    }
}

/// The live file an archive is attributed to, read from the
/// `archive.owner` back-reference FileOps stamps when it creates the
/// archive and maintains across renames (#8815). Peers cannot forge the
/// back-reference: the key is reserved at the protocol layer.
async fn archive_owner(tags: &TagStore, archive_name: &str) -> Result<Option<String>> {
    Ok(match read_archive_owner(tags, archive_name).await? {
        OwnerRead::Owner(owner) => Some(owner),
        OwnerRead::Absent | OwnerRead::Undecodable => None,
    })
}

/// What an `archive.owner` lookup proved. A failed lookup is an `Err`, and
/// an undecodable value is kept apart from absence: neither may be treated
/// as proof that the archive has no owner.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OwnerRead {
    Absent,
    Owner(String),
    Undecodable,
}

#[cfg(test)]
thread_local! {
    static FAIL_OWNER_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FAIL_TAG_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn injected_owner_read_failure() -> Result<()> {
    if FAIL_OWNER_READS.with(std::cell::Cell::get) {
        anyhow::bail!("injected archive.owner read failure");
    }
    Ok(())
}

#[cfg(not(test))]
fn injected_owner_read_failure() -> Result<()> {
    Ok(())
}

#[cfg(test)]
fn injected_tag_copy_failure() -> Result<()> {
    if FAIL_TAG_COPY.with(std::cell::Cell::get) {
        anyhow::bail!("injected tag-copy failure");
    }
    Ok(())
}

#[cfg(not(test))]
fn injected_tag_copy_failure() -> Result<()> {
    Ok(())
}

async fn read_archive_owner(tags: &TagStore, archive_name: &str) -> Result<OwnerRead> {
    injected_owner_read_failure()?;
    let mut read = OwnerRead::Absent;
    for tag in tags
        .get_by_key(&tags.global, archive_name.as_bytes(), b"archive.owner")
        .await?
    {
        read = match tag.value.as_ref().and_then(|value| value.as_str()) {
            Some(value) if read != OwnerRead::Undecodable => OwnerRead::Owner(value.to_owned()),
            _ => OwnerRead::Undecodable,
        };
    }
    Ok(read)
}

/// Stamp the `archive.owner` back-reference on an archive (best-effort
/// metadata bookkeeping, like the other archive tags).
async fn set_archive_owner(tags: &TagStore, archive_name: &str, owner: &str) {
    if let Err(e) = tags
        .set_tag(
            &tags.global,
            archive_name.as_bytes(),
            b"archive.owner",
            Some(owner.as_bytes()),
            b"",
        )
        .await
    {
        tracing::warn!("failed to set archive.owner tag on {archive_name}: {e:#}");
    }
}

/// Whether `archive_name` is a FileOps archive owned by `name`. The suffix
/// must satisfy the shared [`archive_tag_timestamp`] rule (digits that fit
/// in u64): an overflowing digit suffix is an ordinary user file, not an
/// archive of `name`.
fn is_owned_archive_tag_name(name: &str, archive_name: &str) -> bool {
    archive_name
        .strip_prefix(&format!("{name}.archive."))
        .is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix.bytes().all(|b| b.is_ascii_digit())
                && suffix.parse::<u64>().is_ok()
        })
}

#[cfg(test)]
mod archive_tag_shape_tests {
    use super::archive_tag_timestamp;

    #[test]
    fn archive_tag_timestamp_matches_writer_and_reader_rule() {
        assert_eq!(archive_tag_timestamp("x.archive.5"), Some(5));
        assert_eq!(
            archive_tag_timestamp("x.archive.18446744073709551615"),
            Some(u64::MAX)
        );
        assert_eq!(archive_tag_timestamp(".archive.5"), None);
        assert_eq!(
            archive_tag_timestamp("x.archive.18446744073709551616"),
            None
        );
        assert_eq!(archive_tag_timestamp("x.archive.+5"), None);
        assert_eq!(archive_tag_timestamp("x.archive.notes"), None);
    }

    #[test]
    fn archive_tag_timestamp_directory_form() {
        assert_eq!(
            archive_tag_timestamp(".archive/1700000000/doc.txt"),
            Some(1_700_000_000)
        );
        assert_eq!(archive_tag_timestamp(".archive/007/doc.txt"), Some(7));
        assert_eq!(archive_tag_timestamp(".archive/notes/doc.txt"), None);
        assert_eq!(archive_tag_timestamp(".archive/1700000000"), None);
        assert_eq!(archive_tag_timestamp(".archive//doc.txt"), None);
        assert_eq!(
            archive_tag_timestamp(".archive/18446744073709551616/doc.txt"),
            None
        );
    }

    #[test]
    fn archive_tag_timestamp_padded_suffix_is_archive_shaped() {
        // The #4767 probe set includes padded components: the shared
        // rule parses the suffix as a u64, so `007` is the timestamp 7
        // for the writer and every reader alike.
        assert_eq!(archive_tag_timestamp("x.archive.007"), Some(7));
        assert_eq!(archive_tag_timestamp("x.archive.000"), Some(0));
    }
}

#[cfg(test)]
mod archive_reference_tests {
    use super::is_owned_archive_tag_name;

    #[test]
    fn deletion_ignores_foreign_archive_reference_but_accepts_owned_reference() {
        assert!(!is_owned_archive_tag_name(
            "my-file",
            "other-file.archive.123"
        ));
        assert!(is_owned_archive_tag_name("my-file", "my-file.archive.123"));
        assert!(!is_owned_archive_tag_name(
            "my-file",
            "my-file.archive.nope"
        ));
        assert!(is_owned_archive_tag_name(
            "my-file",
            "my-file.archive.18446744073709551615"
        ));
        assert!(!is_owned_archive_tag_name(
            "my-file",
            "my-file.archive.18446744073709551616"
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod archive_owner_read_tests {
    use iroh::endpoint::{Endpoint, RelayMode, presets};
    use iroh_blobs::{Hash, api::Store, store::mem::MemStore};
    use iroh_docs::protocol::Docs;
    use iroh_gossip::net::Gossip;

    use super::*;

    const ARCHIVE: &str = "a.archive.123";

    struct Env {
        store: Store,
        tags: TagStore,
        _dir: tempfile::TempDir,
        _endpoint: Endpoint,
        _docs: Docs,
    }

    /// File `a` is renamed to `b`; `b` carries a rename reference to the
    /// archive `a` left behind, which is the case legacy inference covers.
    async fn env_with_archive_reference() -> Env {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let store: Store = MemStore::new().into();
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = Docs::memory()
            .spawn(endpoint.clone(), store.clone(), gossip)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tags = TagStore::init_in(&docs, "archive-owner-read-test", dir.path().join("meta"))
            .await
            .unwrap();
        store.tags().set("a", Hash::from([1; 32])).await.unwrap();
        tags.set_tag(
            &tags.global,
            b"b",
            b"archive.rename",
            Some(ARCHIVE.as_bytes()),
            b"",
        )
        .await
        .unwrap();
        Env {
            store,
            tags,
            _dir: dir,
            _endpoint: endpoint,
            _docs: docs,
        }
    }

    async fn owner_values(tags: &TagStore, archive: &str) -> Vec<Vec<u8>> {
        tags.get_by_key(&tags.global, archive.as_bytes(), b"archive.owner")
            .await
            .unwrap()
            .into_iter()
            .filter_map(|tag| tag.value.map(TagValue::into_bytes))
            .collect()
    }

    #[tokio::test]
    async fn absent_owner_with_successful_lookup_still_infers_legacy_owner() {
        let env = env_with_archive_reference().await;
        FileOps::new(&env.store, &env.tags)
            .rename("a", "b", false)
            .await
            .unwrap();
        assert_eq!(owner_values(&env.tags, ARCHIVE).await, vec![b"b".to_vec()]);
    }

    #[tokio::test]
    async fn failed_owner_read_leaves_owner_unchanged_and_skips_inference() {
        let env = env_with_archive_reference().await;
        FAIL_OWNER_READS.with(|fail| fail.set(true));
        let result = FileOps::new(&env.store, &env.tags)
            .rename("a", "b", false)
            .await;
        FAIL_OWNER_READS.with(|fail| fail.set(false));
        result.unwrap();
        assert_eq!(owner_values(&env.tags, ARCHIVE).await, [] as [Vec<u8>; 0]);
    }

    #[tokio::test]
    async fn copy_propagates_tag_copy_failure() {
        // Oracle (#21713): a failing tag store surfaces as Err,
        // never a clean Ok with partial tags.
        let env = env_with_archive_reference().await;
        FAIL_TAG_COPY.with(|fail| fail.set(true));
        let result = FileOps::new(&env.store, &env.tags).copy("a", "c").await;
        FAIL_TAG_COPY.with(|fail| fail.set(false));
        let err = result.expect_err("tag-copy failure must propagate");
        assert!(
            format!("{err:#}").contains("injected tag-copy failure"),
            "{err:#}"
        );
    }

    #[tokio::test]
    async fn undecodable_owner_is_not_absence_and_is_not_rewritten() {
        let env = env_with_archive_reference().await;
        env.tags
            .set_tag(
                &env.tags.global,
                ARCHIVE.as_bytes(),
                b"archive.owner",
                Some(&[0xff_u8, 0xfe][..]),
                b"",
            )
            .await
            .unwrap();
        FileOps::new(&env.store, &env.tags)
            .rename("a", "b", false)
            .await
            .unwrap();
        assert_eq!(
            owner_values(&env.tags, ARCHIVE).await,
            vec![vec![0xff_u8, 0xfe]]
        );
    }

    #[tokio::test]
    async fn delete_preserves_legacy_shaped_archive_owned_by_another_file() {
        let env = env_with_archive_reference().await;
        let archive = "a.archive.5";
        env.store
            .tags()
            .set("a", Hash::from([2; 32]))
            .await
            .unwrap();
        env.store
            .tags()
            .set(archive, Hash::from([3; 32]))
            .await
            .unwrap();
        env.tags
            .set_tag(
                &env.tags.global,
                archive.as_bytes(),
                b"archive.owner",
                Some(b"another-file"),
                b"",
            )
            .await
            .unwrap();

        let outcome = FileOps::new(&env.store, &env.tags)
            .delete("a")
            .await
            .unwrap();

        assert_eq!(outcome.archives_removed, 0);
        assert!(env.store.tags().get(archive).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn delete_keeps_removing_unattributed_legacy_archive_by_name() {
        let env = env_with_archive_reference().await;
        let archive = "a.archive.5";
        env.store
            .tags()
            .set("a", Hash::from([2; 32]))
            .await
            .unwrap();
        env.store
            .tags()
            .set(archive, Hash::from([3; 32]))
            .await
            .unwrap();

        let outcome = FileOps::new(&env.store, &env.tags)
            .delete("a")
            .await
            .unwrap();

        assert_eq!(outcome.archives_removed, 1);
        assert!(env.store.tags().get(archive).await.unwrap().is_none());
    }

    /// #4767 probe (b): a file whose name contains `.archive.` in a
    /// non-numeric position is an ordinary file. Deleting its apparent
    /// base spares it and its archives; deleting it collects exactly
    /// its own archives.
    #[tokio::test]
    async fn delete_of_base_spares_dot_archive_notes_and_its_archives() {
        let env = env_with_archive_reference().await;
        env.store
            .tags()
            .set("a.archive.notes", Hash::from([6; 32]))
            .await
            .unwrap();
        env.store
            .tags()
            .set("a.archive.notes.archive.1700000000", Hash::from([7; 32]))
            .await
            .unwrap();

        let outcome = FileOps::new(&env.store, &env.tags)
            .delete("a")
            .await
            .unwrap();
        assert_eq!(outcome.archives_removed, 0);
        assert!(
            env.store
                .tags()
                .get("a.archive.notes")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            env.store
                .tags()
                .get("a.archive.notes.archive.1700000000")
                .await
                .unwrap()
                .is_some()
        );

        let outcome = FileOps::new(&env.store, &env.tags)
            .delete("a.archive.notes")
            .await
            .unwrap();
        assert_eq!(outcome.archives_removed, 1);
        assert!(
            env.store
                .tags()
                .get("a.archive.notes")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            env.store
                .tags()
                .get("a.archive.notes.archive.1700000000")
                .await
                .unwrap()
                .is_none()
        );
    }

    /// #4767 probe (d): a legacy user file with an archive-shaped name
    /// (created before the writer reserved the namespace) can be
    /// renamed to a legal name -- rename validates only its target --
    /// so its owner can move it out of the reserved namespace without
    /// losing it.
    #[tokio::test]
    async fn rename_moves_legacy_archive_shaped_file_to_a_legal_name() {
        let env = env_with_archive_reference().await;
        env.store
            .tags()
            .set("x.archive.123", Hash::from([4; 32]))
            .await
            .unwrap();

        let outcome = FileOps::new(&env.store, &env.tags)
            .rename("x.archive.123", "x-recovered", false)
            .await
            .unwrap();

        assert_eq!(outcome.hash, Hash::from([4; 32]));
        assert!(
            env.store
                .tags()
                .get("x.archive.123")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            env.store
                .tags()
                .get("x-recovered")
                .await
                .unwrap()
                .unwrap()
                .hash,
            Hash::from([4; 32])
        );
    }

    /// #4767 record (e): `FileOps::delete` refuses an archive-shaped
    /// name outright. Dropping a single archive by naming it is not a
    /// FileOps operation; archives are removed through their owner.
    #[tokio::test]
    async fn delete_refuses_archive_shaped_name() {
        let env = env_with_archive_reference().await;
        let result = FileOps::new(&env.store, &env.tags)
            .delete("a.archive.123")
            .await;
        assert!(matches!(result, Err(FileOpError::ReservedArchiveName(_))));
    }

    /// Regression test for #13291: an all-digit suffix that overflows u64
    /// is an ordinary user file under the shared `archive_tag_timestamp`
    /// rule, so `delete` of the base name must not collect it.
    #[tokio::test]
    async fn delete_of_base_spares_overflow_suffix_user_file() {
        let env = env_with_archive_reference().await;
        let user_file = "a.archive.18446744073709551616";
        env.store
            .tags()
            .set("a", Hash::from([2; 32]))
            .await
            .unwrap();
        env.store
            .tags()
            .set(user_file, Hash::from([3; 32]))
            .await
            .unwrap();

        let outcome = FileOps::new(&env.store, &env.tags)
            .delete("a")
            .await
            .unwrap();

        assert_eq!(outcome.archives_removed, 0);
        assert!(env.store.tags().get(user_file).await.unwrap().is_some());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod copy_tag_failure_tests {
    use iroh::endpoint::{Endpoint, RelayMode, presets};
    use iroh_blobs::{Hash, api::Store, store::mem::MemStore};
    use iroh_docs::{AuthorId, protocol::Docs};
    use iroh_gossip::net::Gossip;

    use super::{FileOpError, FileOps};
    use id_store::tags::TagStore;

    #[tokio::test]
    async fn copy_returns_error_when_tag_store_rejects_copied_metadata() {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let store: Store = MemStore::new().into();
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = Docs::memory()
            .spawn(endpoint.clone(), store.clone(), gossip)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut tags =
            TagStore::init_in(&docs, "fileops-copy-failure-test", dir.path().join("meta"))
                .await
                .unwrap();
        store.tags().set("from", Hash::from([1; 32])).await.unwrap();
        tags.set_tag(&tags.global, b"from", b"label", Some(b"source"), b"")
            .await
            .unwrap();

        // An author absent from the Docs store makes the real TagStore write
        // fail deterministically while leaving reads of the seeded source tag
        // available. The concrete TagStore has no per-operation write-failure
        // hook, so this covers tag-copy failure; identity refresh and
        // archive.replace use the same `?` propagation in `FileOps::copy`.
        tags.author = AuthorId::from(&[0xff; 32]);
        let result = FileOps::new(&store, &tags).copy("from", "to").await;

        assert!(matches!(result, Err(FileOpError::Store(_))));
        assert!(store.tags().get("to").await.unwrap().is_some());
        endpoint.close().await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod archive_name_tests {
    use iroh_blobs::{Hash, store::mem::MemStore};

    use super::*;

    fn hash(byte: u8) -> Hash {
        Hash::from([byte; 32])
    }

    #[test]
    fn fileops_rejects_archive_shaped_names_but_allows_lookalikes() {
        for name in [
            "report.archive.0",
            "report.archive.1700000000",
            "report.archive.18446744073709551615",
            "report.archive.007",
        ] {
            assert!(matches!(
                FileOps::validate_name(name),
                Err(FileOpError::ReservedArchiveName(found)) if found == name
            ));
        }

        // A digit suffix past u64::MAX is not archive-shaped (#11790: one
        // rule for writer and reader), so it stays a valid user file name.
        for name in [
            "a.archive.notes",
            "a.archive.+1",
            "a.archive.١",
            "a.archive.18446744073709551616",
        ] {
            assert!(FileOps::validate_name(name).is_ok(), "{name:?}");
        }
    }

    /// Two replaces of one name within the same second must not share an
    /// archive tag (#1612): the second archive is bumped to the next free
    /// numeric suffix, and both replaced versions stay archived.
    #[tokio::test]
    async fn same_second_archives_never_overwrite() {
        let store: Store = MemStore::new().into();
        let ts = 1_700_000_000_u64;

        let first = claim_archive_name(&store, "doc", ts, hash(1))
            .await
            .unwrap();
        assert_eq!(first, format!("doc.archive.{ts}"));

        let second = claim_archive_name(&store, "doc", ts, hash(2))
            .await
            .unwrap();
        assert_eq!(second, format!("doc.archive.{}", ts + 1));

        // Both archives survive, each still pointing at its own version.
        assert_eq!(
            store.tags().get(&first).await.unwrap().unwrap().hash,
            hash(1)
        );
        assert_eq!(
            store.tags().get(&second).await.unwrap().unwrap().hash,
            hash(2)
        );

        // A third same-second replace bumps past both.
        let third = claim_archive_name(&store, "doc", ts, hash(3))
            .await
            .unwrap();
        assert_eq!(third, format!("doc.archive.{}", ts + 2));
    }

    /// Concurrent same-second claims must never share a name (#2462):
    /// when resolve and claim were separate steps, interleaved resolves
    /// could pick the same candidate and one archive silently overwrote
    /// another. Barrier-synchronised claims must all land on distinct
    /// tags, each still pointing at its own version.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_same_second_claims_never_collide() {
        use std::sync::Arc;

        use tokio::sync::Barrier;

        let store: Store = MemStore::new().into();
        let store = Arc::new(store);
        let ts = 1_700_000_000_u64;
        const CLAIMS: u8 = 8;
        let barrier = Arc::new(Barrier::new(usize::from(CLAIMS)));
        let mut handles = Vec::new();
        for i in 0..CLAIMS {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                let name = claim_archive_name(&store, "doc", ts, hash(i + 1))
                    .await
                    .unwrap();
                (name, hash(i + 1))
            }));
        }
        let mut claimed = Vec::new();
        for handle in handles {
            claimed.push(handle.await.unwrap());
        }
        let mut names: Vec<&str> = claimed.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), usize::from(CLAIMS), "archive claims collided");
        for (name, expected) in &claimed {
            assert_eq!(
                store.tags().get(name).await.unwrap().unwrap().hash,
                *expected,
                "archive {name} lost its version"
            );
        }
    }

    /// With no collision the archive name is exactly the historic shape.
    #[tokio::test]
    async fn uncontested_archive_name_is_unchanged() {
        let store: Store = MemStore::new().into();
        let name = claim_archive_name(&store, "doc", 42, hash(7))
            .await
            .unwrap();
        assert_eq!(name, "doc.archive.42");
        assert_eq!(
            store.tags().get(&name).await.unwrap().unwrap().hash,
            hash(7)
        );
    }
}
