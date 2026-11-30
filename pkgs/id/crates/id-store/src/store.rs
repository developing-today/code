//! Blob storage and keypair management.
//!
//! This module provides the storage layer for the ID system, handling both
//! content-addressed blob storage and Ed25519 keypair management for node
//! identity.
//!
//! # Storage Types
//!
//! Two storage modes are supported via [`StoreType`]:
//!
//! - **Persistent** ([`FsStore`]): redb-backed storage in `.iroh-store/`
//!   (iroh-blobs' file store). Data survives restarts. Only one process can
//!   access at a time.
//!
//! - **Ephemeral** ([`MemStore`]): In-memory storage that is discarded on
//!   shutdown. Useful for testing or temporary operations.
//!
//! # Keypair Management
//!
//! Node identity is based on Ed25519 keypairs. The [`load_or_create_keypair`]
//! function handles lazy initialization - it creates a new keypair if the file
//! doesn't exist, or loads an existing one.
//!
//! # Example
//!
//! ```rust,ignore
//! use id::{open_store, load_or_create_keypair, KEY_FILE};
//!
//! # async fn example() -> anyhow::Result<()> {
//! // Open persistent storage
//! let store = open_store(false).await?;
//!
//! // Load or create node identity
//! let keypair = load_or_create_keypair(KEY_FILE).await?;
//! println!("Node ID: {}", keypair.public());
//!
//! // Use the store...
//! let api = store.as_store();
//! let hash = api.blobs().add_bytes(b"Hello".to_vec()).await?;
//! api.tags().set("greeting", hash.hash).await?;
//!
//! // Clean shutdown
//! store.shutdown().await?;
//! # Ok(())
//! # }
//! ```

use anyhow::Result;
use iroh_base::SecretKey;
use iroh_blobs::{
    api::Store,
    store::{fs::FsStore, mem::MemStore},
};
use tokio::fs as afs;

/// Directory name for persistent blob storage.
///
/// Contains the iroh-blobs file store (a `redb` database plus data files) and the
/// iroh-docs store under `docs/`. Only one process can open it at a time.
pub const STORE_PATH: &str = ".iroh-store";

/// Loads an existing Ed25519 keypair from a file, or creates a new one.
///
/// This function provides lazy initialization for node identity:
/// - If the file exists, it reads and parses the 32-byte secret key
/// - If the file doesn't exist, it generates a new random keypair and saves it
///
/// The keypair file contains just the 32-byte secret key in raw binary format.
/// The public key (node ID) can be derived from this.
///
/// # Arguments
///
/// * `path` - Path to the keypair file
///
/// # Returns
///
/// The Ed25519 secret key, which can be used to derive the public key (node ID).
///
/// # Errors
///
/// - Returns an error if the file exists but has invalid length (not 32 bytes)
/// - Returns an error if the file cannot be read or written
///
/// # Example
///
/// ```rust,ignore
/// use id::load_or_create_keypair;
///
/// # async fn example() -> anyhow::Result<()> {
/// let key = load_or_create_keypair(".my-key").await?;
/// println!("Public key (node ID): {}", key.public());
/// # Ok(())
/// # }
/// ```
#[cfg(not(unix))]
pub async fn load_or_create_keypair(_path: &str) -> Result<SecretKey> {
    anyhow::bail!(
        "private key custody is only enforced on Unix (owner-only 0600 files); \
         refusing to load or create a key file on this platform"
    )
}

#[cfg(unix)]
pub async fn load_or_create_keypair(path: &str) -> Result<SecretKey> {
    match afs::read(path).await {
        Ok(bytes) => {
            let bytes: [u8; 32] = match bytes.try_into() {
                Ok(bytes) => bytes,
                Err(_) => {
                    // A visible but incomplete file may be the winner's key
                    // still being written; wait before treating it as corrupt.
                    read_key_after_creation_race(path).await?
                }
            };
            restrict_key_permissions(path).await?;
            Ok(SecretKey::from(bytes))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            match write_private_file(path, &key.to_bytes()).await {
                Ok(()) => Ok(key),
                // Another process won the first-run race. Keep its identity;
                // never replace a key that was created after our initial read.
                Err(e)
                    if e.downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) =>
                {
                    let bytes = read_key_after_creation_race(path).await?;
                    restrict_key_permissions(path).await?;
                    Ok(SecretKey::from(bytes))
                }
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e.into()),
    }
}

/// Wait briefly for the winning process to finish writing its newly-created
/// key file before validating its fixed-size contents.
async fn read_key_after_creation_race(path: &str) -> Result<[u8; 32]> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        let bytes = afs::read(path).await?;
        match <[u8; 32]>::try_from(bytes) {
            Ok(key) => return Ok(key),
            Err(bytes) if bytes.len() != 32 && tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            Err(bytes) => {
                anyhow::bail!("invalid key length: expected 32, got {}", bytes.len());
            }
        }
    }
}

/// Write `data` to a new file readable only by the owner (`0600` on Unix).
///
/// The mode is set atomically at temporary-file creation, so the key is never
/// briefly world-readable. A complete file is published atomically without
/// allowing concurrent first-run processes to overwrite each other's identity.
pub async fn write_private_file(path: &str, data: &[u8]) -> Result<()> {
    use std::io::Write as _;

    let path = std::path::PathBuf::from(path);
    let data = data.to_vec();
    tokio::task::spawn_blocking(move || {
        write_private_file_sync(&path, &data, |file, data| file.write_all(data))
    })
    .await??;
    Ok(())
}

/// Write a complete private temporary file, then publish it without replacing
/// a key another first-run process may have created in the meantime.
fn write_private_file_sync(
    path: &std::path::Path,
    data: &[u8],
    write: impl FnOnce(&mut std::fs::File, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt as _;

    static NEXT_TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    let (temp_path, mut file) = loop {
        let id = NEXT_TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temp_path =
            path.with_file_name(format!(".private-key.{}.{}.tmp", std::process::id(), id));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&temp_path) {
            Ok(file) => break (temp_path, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };

    let result = write(&mut file, data)
        .and_then(|()| file.sync_all())
        // A hard link publishes atomically and fails rather than replacing an
        // existing winner (unlike rename on Unix).
        .and_then(|()| std::fs::hard_link(&temp_path, path));
    drop(file);
    let cleanup = std::fs::remove_file(&temp_path);
    match result {
        Ok(()) => {
            if let Err(error) = cleanup {
                tracing::warn!(
                    "could not remove temporary private key file {:?}: {error}",
                    temp_path
                );
            }
            Ok(())
        }
        Err(error) => {
            let _ = cleanup;
            Err(error)
        }
    }
}

/// Tighten an existing key file that is group- or world-accessible.
///
/// Keys written by older versions used the process umask (typically `0644`).
/// Failure refuses the key: a key we cannot make owner-only is not used.
#[cfg(unix)]
async fn restrict_key_permissions(path: &str) -> Result<()> {
    restrict_key_permissions_with(path, |path, mode| std::fs::set_permissions(path, mode)).await
}

#[cfg(unix)]
async fn restrict_key_permissions_with(
    path: &str,
    set_permissions: impl FnOnce(&str, std::fs::Permissions) -> std::io::Result<()>,
) -> Result<()> {
    use anyhow::Context as _;
    use std::os::unix::fs::PermissionsExt as _;
    let meta = afs::metadata(path)
        .await
        .with_context(|| format!("could not read metadata of private key file {path}"))?;
    if meta.permissions().mode() & 0o077 != 0 {
        tracing::warn!("tightening permissions on private key file {path} to 0600");
        set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("could not tighten permissions on private key file {path}"))?;
    }
    Ok(())
}

/// Wrapper enum for persistent vs ephemeral blob stores.
///
/// This enum provides a unified interface over the two storage backends
/// supported by iroh-blobs. It allows the rest of the application to
/// work with either storage type transparently.
///
/// # Variants
///
/// * `Persistent` - File-system backed redb storage. Data survives restarts.
/// * `Ephemeral` - In-memory storage. Data is lost on shutdown.
///
/// # Example
///
/// ```rust,ignore
/// use id::{open_store, StoreType};
///
/// # async fn example() -> anyhow::Result<()> {
/// // Ephemeral for testing
/// let test_store = open_store(true).await?;
/// assert!(matches!(test_store, StoreType::Ephemeral(_)));
///
/// // Persistent for production
/// let prod_store = open_store(false).await?;
/// assert!(matches!(prod_store, StoreType::Persistent(_)));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub enum StoreType {
    /// File-system backed persistent storage using redb (iroh-blobs' `FsStore`).
    ///
    /// Data is stored in the `.iroh-store/` directory. Only one process
    /// can access the database at a time due to redb's file lock.
    Persistent(FsStore),

    /// In-memory ephemeral storage.
    ///
    /// Useful for testing, temporary operations, or when you don't need
    /// data to persist. All data is lost when the store is shutdown.
    Ephemeral(MemStore),
}

impl StoreType {
    /// Gets a [`Store`] handle from this storage type.
    ///
    /// The returned `Store` provides the main API for blob and tag operations.
    /// This handle is cheaply cloneable.
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// use id::open_store;
    ///
    /// # async fn example() -> anyhow::Result<()> {
    /// let store_type = open_store(true).await?;
    /// let store = store_type.as_store();
    ///
    /// // Now use the store API
    /// let blobs = store.blobs();
    /// let tags = store.tags();
    /// # Ok(())
    /// # }
    /// ```
    pub fn as_store(&self) -> Store {
        match self {
            Self::Persistent(s) => s.clone().into(),
            Self::Ephemeral(s) => s.clone().into(),
        }
    }

    /// Shuts down the store gracefully.
    ///
    /// For persistent stores, this ensures all data is flushed to disk
    /// and the database is properly closed. For ephemeral stores, this
    /// simply releases the memory.
    ///
    /// **Important**: Always call this before dropping the store to ensure
    /// data integrity, especially for persistent stores.
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// use id::open_store;
    ///
    /// # async fn example() -> anyhow::Result<()> {
    /// let store = open_store(false).await?;
    /// // ... use the store ...
    /// store.shutdown().await?; // Clean shutdown
    /// # Ok(())
    /// # }
    /// ```
    pub async fn shutdown(self) -> Result<()> {
        match self {
            Self::Persistent(s) => s.shutdown().await?,
            Self::Ephemeral(s) => s.shutdown().await?,
        }
        Ok(())
    }
}

/// Opens a blob store, either persistent or ephemeral.
///
/// This is the main entry point for creating storage. Persistent stores
/// use the `.iroh-store/` directory in the current working directory.
///
/// # Arguments
///
/// * `ephemeral` - If `true`, creates an in-memory store. If `false`,
///   opens/creates a persistent redb-backed store.
///
/// # Returns
///
/// A [`StoreType`] wrapper that can be used to access the blob store.
///
/// # Errors
///
/// For persistent stores, returns an error if:
/// - The database file is locked by another process
/// - The database is corrupted
/// - Disk I/O fails
///
/// # Example
///
/// ```rust,ignore
/// use id::open_store;
///
/// # async fn example() -> anyhow::Result<()> {
/// // For production use
/// let store = open_store(false).await?;
///
/// // For testing
/// let test_store = open_store(true).await?;
/// # Ok(())
/// # }
/// ```
pub async fn open_store(ephemeral: bool) -> Result<StoreType> {
    if ephemeral {
        Ok(StoreType::Ephemeral(MemStore::new()))
    } else {
        let store = FsStore::load(STORE_PATH).await?;
        Ok(StoreType::Persistent(store))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use futures_lite::StreamExt;
    use tempfile::TempDir;

    /// The persistent store is redb (iroh-blobs' `FsStore`), not a SQL engine. This
    /// greps the docs of this module and of `lib.rs` so the old claim cannot return.
    #[test]
    fn test_docs_do_not_call_the_persistent_store_sqlite() {
        for (name, source) in [
            ("store.rs", include_str!("store.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ] {
            let stale: Vec<&str> = source
                .lines()
                .filter(|line| line.trim_start().starts_with("//") && line.contains("SQLite"))
                .collect();
            assert!(stale.is_empty(), "{name} still says SQLite: {stale:?}");
        }
    }

    #[tokio::test]
    async fn test_ephemeral_store() {
        let store = open_store(true).await.unwrap();
        assert!(matches!(store, StoreType::Ephemeral(_)));
        store.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_ephemeral_store_add_blob() {
        let store_type = open_store(true).await.unwrap();
        let store = store_type.as_store();

        // Add a blob
        let data = b"hello world";
        let result = store.blobs().add_bytes(data.to_vec()).await.unwrap();

        // Verify we can read it back
        let read_data = store.blobs().get_bytes(result.hash).await.unwrap();
        assert_eq!(read_data.as_ref(), data);

        store_type.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_ephemeral_store_tags() {
        let store_type = open_store(true).await.unwrap();
        let store = store_type.as_store();

        // Add a blob
        let data = b"test content";
        let result = store.blobs().add_bytes(data.to_vec()).await.unwrap();

        // Set a tag
        store.tags().set("test-tag", result.hash).await.unwrap();

        // Read tag back
        let tag = store.tags().get("test-tag").await.unwrap();
        assert!(tag.is_some());
        assert_eq!(tag.unwrap().hash, result.hash);

        store_type.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_ephemeral_store_list_tags() {
        let store_type = open_store(true).await.unwrap();
        let store = store_type.as_store();

        // Add blobs and tags
        let data1 = b"content 1";
        let data2 = b"content 2";
        let result1 = store.blobs().add_bytes(data1.to_vec()).await.unwrap();
        let result2 = store.blobs().add_bytes(data2.to_vec()).await.unwrap();

        store.tags().set("tag1", result1.hash).await.unwrap();
        store.tags().set("tag2", result2.hash).await.unwrap();

        // List tags
        let mut list = store.tags().list().await.unwrap();
        let mut tags = Vec::new();
        while let Some(item) = list.next().await {
            let item = item.unwrap();
            let name = String::from_utf8_lossy(item.name.as_ref()).to_string();
            tags.push(name);
        }

        assert!(tags.contains(&"tag1".to_owned()));
        assert!(tags.contains(&"tag2".to_owned()));

        store_type.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_ephemeral_store_delete_tag() {
        let store_type = open_store(true).await.unwrap();
        let store = store_type.as_store();

        // Add a blob and tag
        let data = b"test";
        let result = store.blobs().add_bytes(data.to_vec()).await.unwrap();
        store.tags().set("to-delete", result.hash).await.unwrap();

        // Verify it exists
        assert!(store.tags().get("to-delete").await.unwrap().is_some());

        // Delete it
        store.tags().delete("to-delete").await.unwrap();

        // Verify it's gone
        assert!(store.tags().get("to-delete").await.unwrap().is_none());

        store_type.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_load_or_create_keypair_creates_new() {
        let tmp_dir = TempDir::new().unwrap();
        let key_path = tmp_dir.path().join("test-key");
        let key_path_str = key_path.to_str().unwrap();

        // Key shouldn't exist
        assert!(!key_path.exists());

        // Create it
        let key1 = load_or_create_keypair(key_path_str).await.unwrap();

        // File should now exist
        assert!(key_path.exists());

        // Loading again should return same key
        let key2 = load_or_create_keypair(key_path_str).await.unwrap();
        assert_eq!(key1.to_bytes(), key2.to_bytes());
    }

    #[tokio::test]
    async fn test_load_or_create_keypair_loads_existing() {
        let tmp_dir = TempDir::new().unwrap();
        let key_path = tmp_dir.path().join("existing-key");
        let key_path_str = key_path.to_str().unwrap();

        // Create a key manually
        let original_key = SecretKey::generate();
        std::fs::write(&key_path, original_key.to_bytes()).unwrap();

        // Load it
        let loaded_key = load_or_create_keypair(key_path_str).await.unwrap();

        assert_eq!(original_key.to_bytes(), loaded_key.to_bytes());
    }

    #[tokio::test]
    async fn test_load_or_create_keypair_invalid_length() {
        let tmp_dir = TempDir::new().unwrap();
        let key_path = tmp_dir.path().join("bad-key");
        let key_path_str = key_path.to_str().unwrap();

        // Write invalid key (wrong length)
        std::fs::write(&key_path, b"too short").unwrap();

        // Should fail
        let result = load_or_create_keypair(key_path_str).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid key length")
        );
        assert_eq!(std::fs::read(&key_path).unwrap(), b"too short");
    }

    #[test]
    fn test_private_key_write_failure_never_publishes_partial_file() {
        use std::io::Write as _;

        let tmp_dir = TempDir::new().unwrap();
        let key_path = tmp_dir.path().join("key");
        let error = write_private_file_sync(&key_path, &[1; 32], |file, data| {
            file.write_all(&data[..8])?;
            assert!(
                !key_path.exists(),
                "a partial temporary write must not be visible at the final path"
            );
            Err(std::io::Error::other("injected write failure"))
        })
        .unwrap_err();

        assert_eq!(error.to_string(), "injected write failure");
        assert!(!key_path.exists(), "partial key must never be published");
        assert_eq!(std::fs::read_dir(tmp_dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn test_load_or_create_keypair_waits_for_partial_existing_key() {
        let tmp_dir = TempDir::new().unwrap();
        let key_path = tmp_dir.path().join("partial-key");
        let key_path_str = key_path.to_str().unwrap();
        let winner_key = SecretKey::generate();
        let winner_bytes = winner_key.to_bytes();
        let initial_bytes = 8;

        // Model the window after create_new exposes the file but before the
        // winning process has finished writing the key.
        std::fs::write(&key_path, &winner_bytes[..initial_bytes]).unwrap();

        let writer_path = key_path.clone();
        let remaining_bytes = winner_bytes[initial_bytes..].to_vec();
        let (writer_ready, writer_started) = tokio::sync::oneshot::channel();
        let writer = tokio::spawn(async move {
            let write_at = tokio::time::Instant::now() + std::time::Duration::from_millis(200);
            writer_ready.send(()).unwrap();
            tokio::time::sleep_until(write_at).await;
            use tokio::io::AsyncWriteExt as _;
            let mut file = tokio::fs::OpenOptions::new()
                .append(true)
                .open(writer_path)
                .await
                .unwrap();
            file.write_all(&remaining_bytes).await.unwrap();
        });
        writer_started.await.unwrap();
        assert_eq!(
            std::fs::read(&key_path).unwrap(),
            &winner_bytes[..initial_bytes]
        );

        let started = tokio::time::Instant::now();
        let loaded_key = load_or_create_keypair(key_path_str).await.unwrap();
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(100),
            "loading should wait for the winning write to finish"
        );
        writer.await.unwrap();

        assert_eq!(loaded_key.to_bytes(), winner_bytes);
    }

    #[tokio::test]
    async fn test_store_type_as_store() {
        let ephemeral = open_store(true).await.unwrap();
        let _store = ephemeral.as_store(); // Should not panic
        ephemeral.shutdown().await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_new_key_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("key");
        load_or_create_keypair(path.to_str().unwrap())
            .await
            .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "private key must not be group/world readable");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_existing_world_readable_key_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("key");
        let key = SecretKey::generate();
        std::fs::write(&path, key.to_bytes()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        let loaded = load_or_create_keypair(path.to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(loaded.public(), key.public(), "the key itself is unchanged");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[cfg(not(unix))]
    #[tokio::test]
    async fn test_non_unix_key_custody_refuses_the_key() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("key");
        assert!(
            load_or_create_keypair(path.to_str().unwrap())
                .await
                .is_err()
        );
        assert!(
            !path.exists(),
            "no key file may be written without enforced custody"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_key_tightening_failure_refuses_the_key() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("key");
        let key = SecretKey::generate();
        std::fs::write(&path, key.to_bytes()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        let result = restrict_key_permissions_with(path.to_str().unwrap(), |_, _| {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        })
        .await;
        assert!(
            result.is_err(),
            "a key that cannot be made owner-only must be refused"
        );
    }

    #[tokio::test]
    async fn test_concurrent_key_creation_preserves_one_identity() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("key");
        let path = path.to_str().unwrap().to_owned();

        let (first, second) =
            tokio::join!(load_or_create_keypair(&path), load_or_create_keypair(&path),);
        let first = first.unwrap();
        let second = second.unwrap();
        assert_eq!(first.public(), second.public());
        let on_disk = load_or_create_keypair(&path).await.unwrap();
        assert_eq!(first.public(), on_disk.public());
    }
}

#[cfg(test)]
mod reopen_probe_17070 {
    use super::*;

    #[tokio::test]
    async fn tags_survive_reopen_probe() {
        let dir = tempfile::TempDir::new().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        let hash = {
            let store = open_store(false).await.unwrap();
            let s = store.as_store();
            let out = s.blobs().add_bytes(b"hello".to_vec()).await.unwrap();
            s.tags()
                .set(iroh_blobs::api::Tag::from("reopen-probe.txt"), out.hash)
                .await
                .unwrap();
            store.shutdown().await.unwrap();
            out.hash
        };
        let store = open_store(false).await.unwrap();
        let s = store.as_store();
        let got = s.tags().get("reopen-probe.txt").await.unwrap().map(|info| info.hash);
        assert_eq!(got, Some(hash), "tag lost across reopen");
        store.shutdown().await.unwrap();
    }

    /// Child-process body for the abrupt-exit probe. Driven by env:
    /// PROBE17070_MODE=create|create-fast|verify, PROBE17070_DIR=<dir>.
    /// `create` sets the tag, waits past the FsStore batch window (2s),
    /// then exits WITHOUT shutdown — the SIGTERM-kill equivalent.
    /// `create-fast` exits immediately after `tags().set()` returns.
    #[tokio::test]
    async fn probe17070_child() {
        let Ok(mode) = std::env::var("PROBE17070_MODE") else { return };
        let dir = std::env::var("PROBE17070_DIR").unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let store = open_store(false).await.unwrap();
        let s = store.as_store();
        match mode.as_str() {
            "create" | "create-fast" => {
                let out = s.blobs().add_bytes(b"hello".to_vec()).await.unwrap();
                s.tags()
                    .set(iroh_blobs::api::Tag::from("reopen-probe.txt"), out.hash)
                    .await
                    .unwrap();
                std::fs::write(std::path::Path::new(&dir).join("hash.txt"), out.hash.to_string())
                    .unwrap();
                if mode == "create" {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
                // Abrupt exit: no store.shutdown(), no destructors — like SIGTERM.
                std::process::exit(0);
            }
            "verify" => {
                let want = std::fs::read_to_string(std::path::Path::new(&dir).join("hash.txt"))
                    .unwrap();
                let got = s
                    .tags()
                    .get("reopen-probe.txt")
                    .await
                    .unwrap()
                    .map(|info| info.hash.to_string());
                assert_eq!(got.as_deref(), Some(want.trim()), "tag lost across abrupt exit");
                store.shutdown().await.unwrap();
            }
            _ => panic!("unknown mode"),
        }
    }

    #[test]
    fn tags_survive_abrupt_exit_probe() {
        run_abrupt_exit_case("create");
    }

    #[test]
    fn tags_survive_abrupt_exit_fast_probe() {
        run_abrupt_exit_case("create-fast");
    }

    fn run_abrupt_exit_case(mode: &str) {
        let dir = tempfile::TempDir::new().unwrap();
        let exe = std::env::current_exe().unwrap();
        let run_child = |m: &str| {
            std::process::Command::new(&exe)
                .args(["reopen_probe_17070::probe17070_child", "--nocapture"])
                .env("PROBE17070_MODE", m)
                .env("PROBE17070_DIR", dir.path())
                .status()
                .unwrap()
        };
        let st = run_child(mode);
        assert!(st.success(), "create child ({mode}) failed: {st}");
        assert!(
            dir.path().join("hash.txt").exists(),
            "create child ({mode}) produced no hash.txt — child test did not run"
        );
        let st = run_child("verify");
        assert!(st.success(), "verify child after {mode} failed: {st}");
    }
}
