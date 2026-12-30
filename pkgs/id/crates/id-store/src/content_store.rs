//! Immutable content core adapter and verified streaming ingest (slice
//! A9120-content-store, issue #10244; parent #9120; design
//! `part-a-addressing/versioned-design.md` section A-9120.1, statements
//! S4.19–S4.22).
//!
//! Core 1 is immutable bytes addressed by a [`ContentId`]. This module is
//! its store contract over the existing Iroh blob store, which stays the
//! storage boundary: objects are keyed by `iroh_blobs::Hash` exactly as
//! today, and a content ID reaches the store only through the
//! `raw-blake3-256` mapping from slice A9120-content-id. Nothing here
//! rewrites, re-hashes or moves stored data, and any blob Iroh already
//! holds reads back under its old hash unchanged.
//!
//! # Ingest
//!
//! [`ContentStore::ingest`] and [`ContentStore::ingest_stream`] take the
//! declared ID, the declared length and a byte stream. They:
//!
//! 1. reject, before reading anything, an ID whose profile has no Iroh
//!    form ([`ContentStoreError::Unstorable`]), a profile the configured
//!    policy does not admit, and a declared length over the store's
//!    limit;
//! 2. read the stream into a private staging buffer (spilling to a private
//!    `0600` temp file above 1 MiB) while hashing it, reading at most one
//!    byte past the declared length;
//! 3. commit only when the stream ended at exactly the declared length
//!    and its digest equals the declared one.
//!
//! A short stream is [`ContentStoreError::Truncated`], a long one
//! [`ContentStoreError::Overlong`], a wrong digest `digest_mismatch`, and
//! a read failure [`ContentStoreError::Io`]. In every one of those cases
//! the staging buffer/file is dropped and the backend is never called, so a
//! partial upload is staging state and never an accepted object.
//!
//! The digest is unkeyed BLAKE3-256 over the exact bytes, the definition
//! of `raw-blake3-256` and of `iroh_blobs::Hash::new`. As a second check
//! the backend reports the hash it stored under, and a commit whose hash
//! differs from the declared one is [`ContentStoreError::BackendMismatch`].
//!
//! # Reads
//!
//! [`ContentStore::get`] recomputes the digest of the bytes the backend
//! returns and reports [`ContentStoreError::Corrupt`] instead of
//! returning bytes that do not match the ID. [`ContentStore::read_range`]
//! streams verified byte slices directly from the backend.
//!
//! # Wiring
//!
//! The crate-root export of this module, and of `content_id` from
//! id-core, belongs to slice 9110-02. Until that lands this module names
//! the content-ID helpers as `super::content_id`, and the integration
//! test includes both by path.

use std::fmt;
use std::future::Future;
use std::io::{self, Read, Seek as _, Write as _};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use futures_lite::{Stream, StreamExt as _};
use id_core::id_shape::{ContentId, IdShapeError, ParsePolicy};
use iroh_blobs::Hash;
use iroh_blobs::api::blobs::EncodedItem;
use iroh_blobs::protocol::{ChunkRanges, ChunkRangesExt as _};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};

use super::content_id::{ContentIdError, IROH_PROFILE, to_iroh_hash};

/// Bytes read from the stream per call.
const CHUNK_BYTES: usize = 64 * 1024;

/// Maximum object size staged in RAM before spilling to a private temp file.
const IN_MEMORY_STAGE_CAP_BYTES: u64 = 1024 * 1024;

/// Default limit on one object, 1 GiB.
pub const DEFAULT_MAX_OBJECT_BYTES: u64 = 1 << 30;

/// Type alias for a verified byte-range stream yielded by [`BlobBackend::read_range`]
/// and [`ContentStore::read_range`].
pub type ByteRangeStream = Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send + 'static>>;

/// The storage adapter seam: a store of complete, immutable blobs keyed
/// by Iroh hash. The existing Iroh blob store implements it.
///
/// `has` is true only for a complete blob. `commit` and `commit_stream` store
/// exact bytes and return the hash the backend stored them under.
pub trait BlobBackend {
    /// Whether a complete blob with this hash is stored.
    fn has(&self, hash: Hash) -> impl Future<Output = Result<bool, anyhow::Error>> + Send;

    /// The stored bytes of a complete blob, or `None`.
    fn read(
        &self,
        hash: Hash,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, anyhow::Error>> + Send;

    /// Stores exact bytes as one complete blob.
    fn commit(&self, bytes: Vec<u8>) -> impl Future<Output = Result<Hash, anyhow::Error>> + Send;

    /// Streams exact bytes from `reader` into the backend without requiring
    /// callers to buffer the entire object in memory.
    fn commit_stream(
        &self,
        reader: Pin<Box<dyn AsyncRead + Send + Sync + Unpin>>,
    ) -> impl Future<Output = Result<Hash, anyhow::Error>> + Send
    where
        Self: Sync,
    {
        async move {
            let mut reader = reader;
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).await?;
            self.commit(bytes).await
        }
    }

    /// Streams the verified byte range `[start, end_exclusive)` of a stored
    /// complete blob, or `None` if absent.
    fn read_range(
        &self,
        hash: Hash,
        start: u64,
        end_exclusive: u64,
    ) -> impl Future<Output = Result<Option<ByteRangeStream>, anyhow::Error>> + Send
    where
        Self: Sync,
    {
        async move {
            let Some(bytes) = self.read(hash).await? else {
                return Ok(None);
            };
            let total = bytes.len() as u64;
            if start >= end_exclusive || start >= total {
                let empty: ByteRangeStream = Box::pin(futures_lite::stream::empty());
                return Ok(Some(empty));
            }
            let end = end_exclusive.min(total);
            let s = usize::try_from(start).unwrap_or(usize::MAX);
            let e = usize::try_from(end).unwrap_or(bytes.len());
            let slice = Bytes::copy_from_slice(&bytes[s..e]);
            let single: ByteRangeStream = Box::pin(futures_lite::stream::once(Ok(slice)));
            Ok(Some(single))
        }
    }
}

impl BlobBackend for iroh_blobs::api::blobs::Blobs {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        Ok(Self::has(self, hash).await?)
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        if !Self::has(self, hash).await? {
            return Ok(None);
        }
        Ok(Some(self.get_bytes(hash).await?.to_vec()))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        Ok(self.add_bytes(bytes).await?.hash)
    }

    async fn commit_stream(
        &self,
        reader: Pin<Box<dyn AsyncRead + Send + Sync + Unpin>>,
    ) -> Result<Hash, anyhow::Error> {
        let stream = futures_lite::stream::unfold(
            Some((reader, vec![0u8; CHUNK_BYTES])),
            |state| async move {
                let (mut reader, mut buf) = state?;
                loop {
                    match reader.read(&mut buf).await {
                        Ok(0) => return None,
                        Ok(n) => {
                            let chunk = Bytes::copy_from_slice(&buf[..n]);
                            return Some((Ok(chunk), Some((reader, buf))));
                        }
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(err) => return Some((Err(err), None)),
                    }
                }
            },
        );
        Ok(self.add_stream(stream).await.await?.hash)
    }

    async fn read_range(
        &self,
        hash: Hash,
        start: u64,
        end_exclusive: u64,
    ) -> Result<Option<ByteRangeStream>, anyhow::Error> {
        if !Self::has(self, hash).await? {
            return Ok(None);
        }
        if start >= end_exclusive {
            let empty: ByteRangeStream = Box::pin(futures_lite::stream::empty());
            return Ok(Some(empty));
        }
        let ranges = if start == 0 && end_exclusive == u64::MAX {
            ChunkRanges::all()
        } else {
            ChunkRanges::bytes(start..end_exclusive)
        };
        let bao_stream = self.export_bao(hash, ranges).stream();
        let stream: ByteRangeStream = Box::pin(futures_lite::stream::unfold(
            (bao_stream, false),
            move |(mut bao_stream, mut errored)| async move {
                if errored {
                    return None;
                }
                loop {
                    match bao_stream.next().await {
                        Some(EncodedItem::Leaf(leaf)) => {
                            let leaf_start = leaf.offset;
                            let leaf_end = leaf_start.saturating_add(leaf.data.len() as u64);
                            if leaf_end <= start || leaf_start >= end_exclusive {
                                continue;
                            }
                            let clip_start = usize::try_from(start.saturating_sub(leaf_start))
                                .unwrap_or(usize::MAX);
                            let clip_end = usize::try_from(
                                end_exclusive.min(leaf_end).saturating_sub(leaf_start),
                            )
                            .unwrap_or(leaf.data.len());
                            if clip_start >= clip_end {
                                continue;
                            }
                            let slice = leaf.data.slice(clip_start..clip_end);
                            return Some((Ok(slice), (bao_stream, errored)));
                        }
                        Some(EncodedItem::Parent(_) | EncodedItem::Size(_)) => continue,
                        Some(EncodedItem::Done) => return None,
                        Some(EncodedItem::Error(cause)) => {
                            errored = true;
                            return Some((
                                Err(io::Error::other(cause.to_string())),
                                (bao_stream, errored),
                            ));
                        }
                        None => {
                            errored = true;
                            return Some((
                                Err(io::Error::new(
                                    io::ErrorKind::UnexpectedEof,
                                    "bao stream ended before completion",
                                )),
                                (bao_stream, errored),
                            ));
                        }
                    }
                }
            },
        ));
        Ok(Some(stream))
    }
}

/// Why a store operation failed. No failing ingest commits anything.
#[derive(Debug)]
pub enum ContentStoreError {
    /// The ID is under a profile with no Iroh form; it cannot be stored
    /// or looked up here.
    Unstorable(ContentIdError),
    /// The ID or stream was rejected: unsupported profile under the
    /// policy, digest mismatch, or resource limit.
    Rejected(IdShapeError),
    /// The stream ended before the declared length.
    Truncated {
        /// Declared length.
        declared: u64,
        /// Bytes the stream delivered.
        received: u64,
    },
    /// The stream had more bytes than the declared length.
    Overlong {
        /// Declared length.
        declared: u64,
    },
    /// Reading the stream failed.
    Io(io::Error),
    /// The backend failed.
    Backend(anyhow::Error),
    /// The backend stored verified bytes under a different hash.
    BackendMismatch {
        /// The hash the verified bytes have.
        expected: Hash,
        /// The hash the backend reported.
        stored: Hash,
    },
    /// Bytes read back from the backend do not match their ID.
    Corrupt,
}

impl ContentStoreError {
    /// A stable failure class: `profile_mismatch`, `unsupported_profile`,
    /// `digest_mismatch`, `resource_limit`, `malformed`, `truncated`,
    /// `overlong`, `io`, `backend`, `backend_mismatch` or `corrupt`.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Unstorable(error) => error.class(),
            Self::Rejected(IdShapeError::UnsupportedProfile { .. }) => "unsupported_profile",
            Self::Rejected(IdShapeError::DigestMismatch) => "digest_mismatch",
            Self::Rejected(IdShapeError::ResourceLimit { .. }) => "resource_limit",
            Self::Rejected(_) => "malformed",
            Self::Truncated { .. } => "truncated",
            Self::Overlong { .. } => "overlong",
            Self::Io(_) => "io",
            Self::Backend(_) => "backend",
            Self::BackendMismatch { .. } => "backend_mismatch",
            Self::Corrupt => "corrupt",
        }
    }
}

impl fmt::Display for ContentStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unstorable(error) => write!(f, "content cannot be stored here: {error}"),
            Self::Rejected(error) => error.fmt(f),
            Self::Truncated { declared, received } => write!(
                f,
                "content stream ended after {received} of {declared} declared bytes"
            ),
            Self::Overlong { declared } => {
                write!(
                    f,
                    "content stream is longer than its declared {declared} bytes"
                )
            }
            Self::Io(error) => write!(f, "reading content failed: {error}"),
            Self::Backend(error) => write!(f, "content backend failed: {error}"),
            Self::BackendMismatch { expected, stored } => {
                write!(f, "content backend stored {expected} under {stored}")
            }
            Self::Corrupt => f.write_str("stored content does not match its ID"),
        }
    }
}

impl std::error::Error for ContentStoreError {}

/// A committed object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ingested {
    /// Its content ID.
    pub id: ContentId,
    /// Its length in bytes.
    pub bytes: u64,
    /// False when the backend already held it; the stream was still
    /// verified in full.
    pub newly_stored: bool,
}

/// Store limits and the profiles it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentStoreConfig {
    /// Profiles accepted on ingest and lookup. Only `raw-blake3-256` has
    /// an Iroh form, so a policy without it accepts nothing.
    pub policy: ParsePolicy,
    /// Largest object, in bytes.
    pub max_object_bytes: u64,
}

impl Default for ContentStoreConfig {
    fn default() -> Self {
        Self {
            policy: ParsePolicy::ALL,
            max_object_bytes: DEFAULT_MAX_OBJECT_BYTES,
        }
    }
}

/// Private RAII temporary staging file that deletes itself on drop.
struct TempStageFile {
    path: PathBuf,
}

impl TempStageFile {
    fn create() -> io::Result<(Self, std::fs::File)> {
        #[cfg(unix)]
        use std::os::unix::fs::OpenOptionsExt as _;

        static NEXT_STAGE_ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir();
        loop {
            let seq = NEXT_STAGE_ID.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(
                ".id-content-stage.{}.{}.tmp",
                std::process::id(),
                seq
            ));
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true).write(true).create_new(true);
            #[cfg(unix)]
            opts.mode(0o600);
            match opts.open(&path) {
                Ok(file) => return Ok((Self { path }, file)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
    }
}

impl Drop for TempStageFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

enum StagedContent {
    Memory(Vec<u8>),
    File(TempStageFile, tokio::fs::File),
}

/// The immutable content core over a blob backend.
#[derive(Debug, Clone)]
pub struct ContentStore<B> {
    backend: B,
    config: ContentStoreConfig,
}

impl<B: BlobBackend + Sync> ContentStore<B> {
    /// A content store over `backend`.
    pub const fn new(backend: B, config: ContentStoreConfig) -> Self {
        Self { backend, config }
    }

    /// The backend.
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// The configuration.
    pub const fn config(&self) -> ContentStoreConfig {
        self.config
    }

    /// The Iroh hash for `id`, after the profile and policy checks.
    fn key(&self, id: &ContentId) -> Result<Hash, ContentStoreError> {
        let hash = to_iroh_hash(id).map_err(ContentStoreError::Unstorable)?;
        if !self.config.policy.admits(IROH_PROFILE) {
            return Err(ContentStoreError::Rejected(
                IdShapeError::UnsupportedProfile {
                    profile: IROH_PROFILE.token().to_owned(),
                },
            ));
        }
        Ok(hash)
    }

    /// Whether the object is stored.
    ///
    /// # Errors
    ///
    /// An ID under another profile, a profile the policy does not admit,
    /// or a backend failure.
    pub async fn contains(&self, id: &ContentId) -> Result<bool, ContentStoreError> {
        let hash = self.key(id)?;
        self.backend
            .has(hash)
            .await
            .map_err(ContentStoreError::Backend)
    }

    /// The stored bytes, verified against `id`, or `None`.
    ///
    /// # Errors
    ///
    /// As [`ContentStore::contains`], and [`ContentStoreError::Corrupt`]
    /// when the bytes read back do not match the ID.
    pub async fn get(&self, id: &ContentId) -> Result<Option<Vec<u8>>, ContentStoreError> {
        let hash = self.key(id)?;
        let Some(bytes) = self
            .backend
            .read(hash)
            .await
            .map_err(ContentStoreError::Backend)?
        else {
            return Ok(None);
        };
        if blake3::hash(&bytes).as_bytes() == id.digest() {
            Ok(Some(bytes))
        } else {
            Err(ContentStoreError::Corrupt)
        }
    }

    /// Opens a verified byte-range stream over `[start, end_exclusive)` of
    /// `id`, or `None` when absent.
    pub async fn read_range(
        &self,
        id: &ContentId,
        start: u64,
        end_exclusive: u64,
    ) -> Result<Option<ByteRangeStream>, ContentStoreError> {
        let hash = self.key(id)?;
        self.backend
            .read_range(hash, start, end_exclusive)
            .await
            .map_err(ContentStoreError::Backend)
    }

    /// Verifies `content` against the declared ID and length while
    /// reading it, spilling objects over 1 MiB to a private temporary file,
    /// and commits only on a complete match.
    ///
    /// # Errors
    ///
    /// See the module documentation. On any error nothing is committed.
    pub async fn ingest<R: Read>(
        &self,
        declared: &ContentId,
        declared_len: u64,
        content: R,
    ) -> Result<Ingested, ContentStoreError> {
        let expected = self.key(declared)?;
        if declared_len > self.config.max_object_bytes {
            return Err(ContentStoreError::Rejected(IdShapeError::ResourceLimit {
                limit: "content bytes per object",
                actual: usize::try_from(declared_len).unwrap_or(usize::MAX),
            }));
        }
        let staged = stage_sync(declared, declared_len, content)?;
        self.commit_staged(declared, expected, declared_len, staged)
            .await
    }

    /// Verifies an async `content` stream against `declared` and `declared_len`,
    /// spilling objects over 1 MiB to a private temporary file so memory stays
    /// bounded even for multi-GiB uploads, and commits only on exact match.
    pub async fn ingest_stream<R: AsyncRead + Unpin>(
        &self,
        declared: &ContentId,
        declared_len: u64,
        content: R,
    ) -> Result<Ingested, ContentStoreError> {
        let expected = self.key(declared)?;
        if declared_len > self.config.max_object_bytes {
            return Err(ContentStoreError::Rejected(IdShapeError::ResourceLimit {
                limit: "content bytes per object",
                actual: usize::try_from(declared_len).unwrap_or(usize::MAX),
            }));
        }
        let staged = stage_async(declared, declared_len, content).await?;
        self.commit_staged(declared, expected, declared_len, staged)
            .await
    }

    async fn commit_staged(
        &self,
        declared: &ContentId,
        expected: Hash,
        declared_len: u64,
        staged: StagedContent,
    ) -> Result<Ingested, ContentStoreError> {
        let newly_stored = !self
            .backend
            .has(expected)
            .await
            .map_err(ContentStoreError::Backend)?;
        if newly_stored {
            let stored = match staged {
                StagedContent::Memory(bytes) => self
                    .backend
                    .commit(bytes)
                    .await
                    .map_err(ContentStoreError::Backend)?,
                StagedContent::File(guard, file) => {
                    let stored = self
                        .backend
                        .commit_stream(Box::pin(file))
                        .await
                        .map_err(ContentStoreError::Backend)?;
                    drop(guard);
                    stored
                }
            };
            if stored != expected {
                return Err(ContentStoreError::BackendMismatch { expected, stored });
            }
        }
        Ok(Ingested {
            id: *declared,
            bytes: declared_len,
            newly_stored,
        })
    }
}

fn validate_staged_stream(
    declared: &ContentId,
    declared_len: u64,
    received: u64,
    hasher: blake3::Hasher,
) -> Result<(), ContentStoreError> {
    if received < declared_len {
        return Err(ContentStoreError::Truncated {
            declared: declared_len,
            received,
        });
    }
    if received > declared_len {
        return Err(ContentStoreError::Overlong {
            declared: declared_len,
        });
    }
    if hasher.finalize().as_bytes() == declared.digest() {
        Ok(())
    } else {
        Err(ContentStoreError::Rejected(IdShapeError::DigestMismatch))
    }
}

/// Reads at most `declared_len + 1` bytes from a synchronous `Read` into memory
/// (up to 1 MiB) or a private `0600` temp file while hashing them.
fn stage_sync<R: Read>(
    declared: &ContentId,
    declared_len: u64,
    content: R,
) -> Result<StagedContent, ContentStoreError> {
    let mut limited = content.take(declared_len.saturating_add(1));
    let mut hasher = blake3::Hasher::new();
    let mut chunk = vec![0u8; CHUNK_BYTES];
    let mut received: u64 = 0;

    if declared_len <= IN_MEMORY_STAGE_CAP_BYTES {
        let mut staged = Vec::new();
        loop {
            let read = match limited.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ContentStoreError::Io(error)),
            };
            received = received.saturating_add(read as u64);
            hasher.update(&chunk[..read]);
            staged.extend_from_slice(&chunk[..read]);
        }
        validate_staged_stream(declared, declared_len, received, hasher)?;
        Ok(StagedContent::Memory(staged))
    } else {
        let (guard, mut file) = TempStageFile::create().map_err(ContentStoreError::Io)?;
        loop {
            let read = match limited.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ContentStoreError::Io(error)),
            };
            received = received.saturating_add(read as u64);
            hasher.update(&chunk[..read]);
            file.write_all(&chunk[..read])
                .map_err(ContentStoreError::Io)?;
        }
        file.flush().map_err(ContentStoreError::Io)?;
        validate_staged_stream(declared, declared_len, received, hasher)?;
        file.rewind().map_err(ContentStoreError::Io)?;
        Ok(StagedContent::File(guard, tokio::fs::File::from_std(file)))
    }
}

/// Reads at most `declared_len + 1` bytes from an `AsyncRead` into memory
/// (up to 1 MiB) or a private `0600` temp file while hashing them.
async fn stage_async<R: AsyncRead + Unpin>(
    declared: &ContentId,
    declared_len: u64,
    content: R,
) -> Result<StagedContent, ContentStoreError> {
    let mut limited = content.take(declared_len.saturating_add(1));
    let mut hasher = blake3::Hasher::new();
    let mut chunk = vec![0u8; CHUNK_BYTES];
    let mut received: u64 = 0;

    if declared_len <= IN_MEMORY_STAGE_CAP_BYTES {
        let mut staged = Vec::new();
        loop {
            let read = match limited.read(&mut chunk).await {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ContentStoreError::Io(error)),
            };
            received = received.saturating_add(read as u64);
            hasher.update(&chunk[..read]);
            staged.extend_from_slice(&chunk[..read]);
        }
        validate_staged_stream(declared, declared_len, received, hasher)?;
        Ok(StagedContent::Memory(staged))
    } else {
        let (guard, std_file) = TempStageFile::create().map_err(ContentStoreError::Io)?;
        let mut file = tokio::fs::File::from_std(std_file);
        loop {
            let read = match limited.read(&mut chunk).await {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ContentStoreError::Io(error)),
            };
            received = received.saturating_add(read as u64);
            hasher.update(&chunk[..read]);
            file.write_all(&chunk[..read])
                .await
                .map_err(ContentStoreError::Io)?;
        }
        file.flush().await.map_err(ContentStoreError::Io)?;
        validate_staged_stream(declared, declared_len, received, hasher)?;
        file.seek(io::SeekFrom::Start(0))
            .await
            .map_err(ContentStoreError::Io)?;
        Ok(StagedContent::File(guard, file))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::content_id::raw_content_id;
    use super::*;
    use iroh_blobs::store::fs::FsStore;

    #[tokio::test]
    async fn ingest_stream_spills_over_memory_cap_and_reads_ranges_from_fs_store() {
        // Oracle: streamed disk-spill ingest matches `raw_content_id(&payload)`, `&payload[1_000_000..1_050_000]`, and refuses `digest_mismatch`.
        let dir = tempfile::tempdir().unwrap();
        let fs = FsStore::load(dir.path().join("blobs")).await.unwrap();
        let store = ContentStore::new(fs.blobs().clone(), ContentStoreConfig::default());

        // > 1 MiB (IN_MEMORY_STAGE_CAP_BYTES) forces disk spill staging + commit_stream.
        let payload: Vec<u8> = (0..1_200_000usize)
            .map(|i| ((i.wrapping_mul(53)) ^ (i >> 6)) as u8)
            .collect();
        let cid = raw_content_id(&payload);

        let ingested = store
            .ingest_stream(&cid, payload.len() as u64, io::Cursor::new(payload.clone()))
            .await
            .unwrap();
        assert!(ingested.newly_stored);
        assert_eq!(ingested.bytes, payload.len() as u64);

        // Verified range read across 16 KiB Bao chunk boundaries.
        let mut range_stream = store
            .read_range(&cid, 1_000_000, 1_050_000)
            .await
            .unwrap()
            .unwrap();
        let mut out = Vec::new();
        while let Some(chunk) = range_stream.next().await {
            out.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(out, payload[1_000_000..1_050_000]);

        // Digest mismatch over large spilled stream refuses without committing.
        let mut bad = payload.clone();
        bad[900_000] ^= 0xff;
        let bad_cid = raw_content_id(&bad);
        let err = store
            .ingest_stream(&bad_cid, payload.len() as u64, io::Cursor::new(payload))
            .await
            .unwrap_err();
        assert_eq!(err.class(), "digest_mismatch");
        assert!(!store.contains(&bad_cid).await.unwrap());

        fs.shutdown().await.unwrap();
    }
}
