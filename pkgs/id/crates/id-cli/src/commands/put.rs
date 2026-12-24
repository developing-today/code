//! Put command handlers - store blobs with optional naming.
//!
//! This module implements various ways to store content:
//!
//! - **Local files**: Store files from the filesystem
//! - **Stdin content**: Store data piped from stdin
//! - **Remote storage**: Push content to remote nodes
//! - **Hash-only storage**: Store without creating named tags
//!
//! # Storage Flow
//!
//! ```text
//! Input (file/stdin)
//!        │
//!        ▼
//! ┌──────────────┐
//! │ Add to local │
//! │    store     │
//! └──────────────┘
//!        │
//!        ├─── If local serve running ───┐
//!        │                               ▼
//!        │                    ┌───────────────────┐
//!        │                    │ Push blob to serve│
//!        │                    │ Create tag via    │
//!        │                    │ meta protocol     │
//!        │                    └───────────────────┘
//!        │
//!        └─── If remote node ───────────┐
//!                                        ▼
//!                             ┌───────────────────┐
//!                             │ Push blob to remote│
//!                             │ then name it via   │
//!                             │ meta protocol      │
//!                             └───────────────────┘
//! ```
//!
//! # Examples
//!
//! ```bash
//! # Store a file
//! id put file.txt
//!
//! # Store with custom name
//! id put file.txt:config
//!
//! # Store from stdin
//! echo "hello" | id put --content greeting
//!
//! # Store to remote
//! id put NODE_ID file.txt
//! ```

use anyhow::{Context, Result, bail};
use iroh::EndpointAddr;
use iroh_base::EndpointId;
use iroh_blobs::{
    ALPN as BLOBS_ALPN, BlobFormat, Hash,
    api::{
        Store, TempTag,
        blobs::{AddBytesOptions, AddPathOptions, ImportMode},
    },
    protocol::{ChunkRanges, ChunkRangesSeq, PushRequest},
};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use tokio::fs as afs;
use tokio::io::AsyncRead;

/// Add `data` to `store` as a raw blob; returns its hash and a guard that keeps
/// the blob protected until dropped (hold it until the blob has been named).
pub async fn add_raw(store: &Store, data: Vec<u8>) -> Result<(Hash, TempTag)> {
    // `.temp_tag()` protects the blob while the returned guard lives without
    // creating a persistent tag. Awaiting `add_bytes*` directly would leave an
    // `auto-<timestamp>` tag behind for every add, cluttering `id list`.
    let guard = store
        .add_bytes_with_opts(AddBytesOptions {
            data: data.into(),
            format: BlobFormat::Raw,
        })
        .temp_tag()
        .await?;
    Ok((guard.hash(), guard))
}

pub use id_sync::meta_client::push_and_name;

use crate::local::LocalNode;
use crate::{
    CLIENT_KEY_FILE, create_local_client_endpoint, get_serve_info, is_node_id,
    load_or_create_keypair, open_store, parse_put_spec, parse_stdin_items,
};
use id_store::store::{add_path_temp, add_reader_persistent, add_reader_temp, open_store_at};
use id_sync::fileops::FileOps;

/// Trim a name typed at the forgiving CLI surface before FileOps sees it.
///
/// FileOps stores names verbatim and refuses padding (#4102 / design #4766
/// Phase 3), so a stray leading or trailing space is treated as a typing slip
/// here rather than failing the command.
fn trim_surface_name(name: &str) -> &str {
    name.trim()
}

/// Store a file on disk under `name`: push to the local server if running,
/// otherwise import directly into the persistent local node.
async fn put_named_file(name: &str, path: &Path) -> Result<()> {
    let name = trim_surface_name(name);
    FileOps::validate_name(name)?;
    let meta = afs::metadata(path)
        .await
        .with_context(|| format!("failed to stat input file: {}", path.display()))?;
    anyhow::ensure!(
        !meta.is_dir(),
        "input path is a directory: {}",
        path.display()
    );

    if let Some(serve_info) = get_serve_info().await {
        let staging_dir = tempfile::tempdir().context("create staging directory")?;
        let store = open_store_at(staging_dir.path()).await?;
        let store_handle = store.as_store();
        let guard = add_path_temp(store_handle.blobs(), path, ImportMode::TryReference).await?;
        let hash = guard.hash();
        let (endpoint, endpoint_addr) = create_local_client_endpoint(&serve_info).await?;
        let result = push_and_name(&store_handle, &endpoint, endpoint_addr, name, hash).await;
        if result.is_ok() {
            eprintln!("stored: {name} -> {hash}");
        }
        drop(guard);
        endpoint.close().await;
        store.shutdown().await?;
        result
    } else {
        let node = LocalNode::open(false).await?;
        let blobs = node.blobs();
        let guard = add_path_temp(blobs.blobs(), path, ImportMode::Copy).await?;
        let hash = guard.hash();
        node.ops().put(name, hash).await?;
        drop(guard);
        eprintln!("stored: {name} -> {hash}");
        node.shutdown().await
    }
}

/// Stream any [`AsyncRead`] source under `name`: push via temporary on-disk
/// `FsStore` staging when `serve` is running, or import directly into the
/// persistent `LocalNode` otherwise.
async fn put_named_reader<R>(name: &str, reader: R) -> Result<()>
where
    R: AsyncRead + Send + Sync + Unpin + 'static,
{
    let name = trim_surface_name(name);
    FileOps::validate_name(name)?;
    if let Some(serve_info) = get_serve_info().await {
        let staging_dir = tempfile::tempdir().context("create staging directory")?;
        let store = open_store_at(staging_dir.path()).await?;
        let store_handle = store.as_store();
        let guard = add_reader_temp(store_handle.blobs(), reader).await?;
        let hash = guard.hash();
        let (endpoint, endpoint_addr) = create_local_client_endpoint(&serve_info).await?;
        let result = push_and_name(&store_handle, &endpoint, endpoint_addr, name, hash).await;
        if result.is_ok() {
            eprintln!("stored: {name} -> {hash}");
        }
        drop(guard);
        endpoint.close().await;
        store.shutdown().await?;
        result
    } else {
        let node = LocalNode::open(false).await?;
        let blobs = node.blobs();
        let guard = add_reader_temp(blobs.blobs(), reader).await?;
        let hash = guard.hash();
        node.ops().put(name, hash).await?;
        drop(guard);
        eprintln!("stored: {name} -> {hash}");
        node.shutdown().await
    }
}

/// Stores content by hash only, without creating a named tag.
///
/// Useful when you only need the content-addressed hash and don't
/// need a human-readable name to reference it.
///
/// # Arguments
///
/// * `source` - File path to store, or `"-"` to read from stdin
///
/// # Output
///
/// Prints the hash to stdout.
///
/// # Example
///
/// ```rust,ignore
/// cmd_put_hash("data.bin").await?;
/// // Prints: abc123...def456
/// ```
pub async fn cmd_put_hash(source: &str) -> Result<()> {
    if source != "-" {
        let meta = afs::metadata(source)
            .await
            .with_context(|| format!("failed to stat input file: {source}"))?;
        anyhow::ensure!(!meta.is_dir(), "input path is a directory: {source}");
    }

    if let Some(serve_info) = get_serve_info().await {
        // Stage in a temporary disk-backed FsStore so large streams never buffer in RAM.
        let staging_dir = tempfile::tempdir().context("create staging directory")?;
        let store = open_store_at(staging_dir.path()).await?;
        let store_handle = store.as_store();

        let guard = if source == "-" {
            add_reader_temp(store_handle.blobs(), tokio::io::stdin()).await?
        } else {
            add_path_temp(store_handle.blobs(), source, ImportMode::TryReference).await?
        };
        let hash = guard.hash();

        let (endpoint, endpoint_addr) = create_local_client_endpoint(&serve_info).await?;

        let blobs_conn =
            id_core::connectivity::connect(&endpoint, endpoint_addr.clone(), BLOBS_ALPN).await?;
        let push_request =
            PushRequest::new(hash, ChunkRangesSeq::from_ranges([ChunkRanges::all()]));
        store_handle
            .remote()
            .execute_push(blobs_conn.clone(), push_request)
            .await?;
        blobs_conn.close(0u32.into(), b"done");

        println!("{hash}");
        drop(guard);
        endpoint.close().await;
        store.shutdown().await?;
    } else {
        let store = open_store(false).await?;
        let store_handle = store.as_store();

        let hash = if source == "-" {
            add_reader_persistent(store_handle.blobs(), tokio::io::stdin()).await?
        } else {
            let abs = std::path::absolute(source)?;
            store_handle
                .blobs()
                .add_path_with_opts(AddPathOptions {
                    path: abs,
                    format: BlobFormat::Raw,
                    mode: ImportMode::Copy,
                })
                .await?
                .hash
        };

        println!("{hash}");
        store.shutdown().await?;
    }
    Ok(())
}

/// Stores a local file with an optional custom name.
///
/// If no custom name is provided, the filename is used as the tag name.
///
/// # Arguments
///
/// * `path` - Path to the file to store
/// * `custom_name` - Optional tag name (defaults to filename)
///
/// # Output
///
/// Prints `stored: <name> -> <hash>` to stderr.
pub async fn cmd_put_local_file(path: &str, custom_name: Option<String>) -> Result<()> {
    let path = PathBuf::from(path);
    let filename = custom_name.unwrap_or_else(|| {
        path.file_name()
            .map_or_else(|| "unnamed".to_owned(), |s| s.to_string_lossy().to_string())
    });
    put_named_file(&filename, &path).await
}

/// Stores content from stdin with a given name.
///
/// # Arguments
///
/// * `name` - The tag name for the stored content
///
/// # Output
///
/// Prints `stored: <name> -> <hash>` to stderr.
pub async fn cmd_put_local_stdin(name: &str) -> Result<()> {
    put_named_reader(name, tokio::io::stdin()).await
}

/// Stores a single file locally (used by multi-put).
///
/// # Arguments
///
/// * `path` - Path to the file
/// * `name` - Optional custom tag name
/// * `hash_only` - If true, store without creating a tag
pub async fn cmd_put_one(path: &str, name: Option<&str>, hash_only: bool) -> Result<()> {
    if hash_only {
        cmd_put_hash(path).await
    } else {
        cmd_put_local_file(path, name.map(ToOwned::to_owned)).await
    }
}

/// Stores a single file on a remote node.
///
/// Streams the file into a temporary disk-backed staging store, creates the tag
/// on the remote via the meta protocol, then pushes the blob content.
///
/// # Arguments
///
/// * `server_node_id` - The remote node's identity
/// * `path` - Path to the file
/// * `name` - Optional custom tag name
/// * `no_relay` - Disable relay servers
///
/// # Output
///
/// Prints `uploaded: <name> -> <hash>` to stdout.
pub async fn cmd_put_one_remote(
    server_node_id: EndpointId,
    path: &str,
    name: Option<&str>,
    no_relay: bool,
) -> Result<()> {
    let path_buf = PathBuf::from(path);
    let filename = if let Some(n) = name {
        n.to_owned()
    } else {
        path_buf
            .file_name()
            .context("invalid filename")?
            .to_string_lossy()
            .to_string()
    };
    let meta = afs::metadata(&path_buf)
        .await
        .with_context(|| format!("failed to stat input file: {}", path_buf.display()))?;
    anyhow::ensure!(
        !meta.is_dir(),
        "input path is a directory: {}",
        path_buf.display()
    );

    let staging_dir = tempfile::tempdir().context("create staging directory")?;
    let store = open_store_at(staging_dir.path()).await?;
    let store_handle = store.as_store();
    let guard = add_path_temp(store_handle.blobs(), &path_buf, ImportMode::TryReference).await?;
    let hash = guard.hash();

    let client_key = load_or_create_keypair(CLIENT_KEY_FILE).await?;
    let endpoint = id_core::connectivity::public_builder(
        id_core::connectivity::RelayPolicy::from_no_relay(no_relay),
    )
    .secret_key(client_key)
    .bind()
    .await?;

    let result = push_and_name(
        &store_handle,
        &endpoint,
        EndpointAddr::from(server_node_id),
        &filename,
        hash,
    )
    .await;
    if result.is_ok() {
        println!("uploaded: {filename} -> {hash}");
    }
    drop(guard);
    endpoint.close().await;
    store.shutdown().await?;
    result
}

/// Stores multiple files (local or remote).
///
/// This is the main entry point for the `put` command. It handles:
/// - Content mode (stdin as content)
/// - Remote targeting (first arg is `NODE_ID`)
/// - Multiple file specs
/// - Stdin path reading
///
/// # Arguments
///
/// * `files` - File specs (`path` or `path:name`)
/// * `content_mode` - Read content from stdin
/// * `from_stdin` - Read file paths from stdin
/// * `hash_only` - Store without creating tags
/// * `no_relay` - Disable relay servers
///
/// # Errors
///
/// Collects errors from individual puts and reports them all at the end.
/// Whether a lone `put` argument targets an existing file — either
/// directly (`path`) or through a `path:name` spec, whose literal string
/// never exists as a path. The stdin auto-detection in [`cmd_put_multi`]
/// relies on this: an existing file means the argument is a file put,
/// not a name to store stdin content under (#4152).
fn put_spec_targets_existing_file(spec: &str) -> bool {
    let (path, _) = parse_put_spec(spec);
    PathBuf::from(path).exists()
}

pub async fn cmd_put_multi(
    files: Vec<String>,
    content_mode: bool,
    from_stdin: bool,
    hash_only: bool,
    no_relay: bool,
) -> Result<()> {
    // Content mode: read stdin as content, store with given name
    if content_mode {
        if files.len() != 1 {
            bail!("--content requires exactly one name argument");
        }
        let name = &files[0];
        if hash_only {
            return cmd_put_hash("-").await;
        }
        return cmd_put_local_stdin(name).await;
    }

    let mut items = files;

    // Check if first arg is a remote node ID
    let remote_node: Option<EndpointId> = if !items.is_empty() && is_node_id(&items[0]) {
        let node_id: EndpointId = items[0].parse()?;
        items.remove(0);
        Some(node_id)
    } else {
        None
    };

    if from_stdin {
        items.extend(parse_stdin_items()?);
    }

    // Auto-detect stdin content: if exactly one arg (the name) and stdin is piped
    if items.len() == 1 && !std::io::stdin().is_terminal() && !from_stdin {
        // Check if the item looks like a file path that exists. A
        // `path:name` spec never exists as a literal path, so the check
        // goes through the spec's path part (#4152).
        if !put_spec_targets_existing_file(&items[0]) {
            // Doesn't exist as a file, treat as name and read content from stdin
            let name = &items[0];
            if hash_only {
                return cmd_put_hash("-").await;
            }
            return cmd_put_local_stdin(name).await;
        }
    }

    if items.is_empty() {
        bail!("no files provided");
    }

    let mut errors = Vec::new();
    for spec in &items {
        let (path, name) = parse_put_spec(spec);
        let result = if let Some(node_id) = remote_node {
            cmd_put_one_remote(node_id, path, name, no_relay).await
        } else {
            cmd_put_one(path, name, hash_only).await
        };
        if let Err(e) = result {
            errors.push(format!("{spec}: {e}"));
        }
    }

    if !errors.is_empty() {
        bail!("some puts failed:\n{}", errors.join("\n"));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn test_is_node_id_integration() {
        // Valid node ID
        assert!(is_node_id(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        // Invalid
        assert!(!is_node_id("not_a_node_id"));
    }

    #[test]
    fn cli_put_name_is_trimmed_before_fileops() {
        for input in [" report.txt", "report.txt ", "\treport.txt\n"] {
            assert_eq!(trim_surface_name(input), "report.txt");
        }
        assert_eq!(trim_surface_name("my report.txt"), "my report.txt");
    }

    #[test]
    fn test_parse_put_spec_integration() {
        // Simple path
        let (path, name) = parse_put_spec("file.txt");
        assert_eq!(path, "file.txt");
        assert_eq!(name, None);

        // Path with custom name
        let (path, name) = parse_put_spec("file.txt:custom");
        assert_eq!(path, "file.txt");
        assert_eq!(name, Some("custom"));
    }

    #[test]
    fn test_put_spec_targets_existing_file() {
        // Missing files are not file targets, with or without a name.
        assert!(!put_spec_targets_existing_file("no-such-file-4152.txt"));
        assert!(!put_spec_targets_existing_file(
            "no-such-file-4152.txt:custom"
        ));
        // An existing file is a file target plain and as `path:name` —
        // the regression in #4152 was the literal spec string being
        // checked, which a `path:name` spec can never satisfy.
        let file = std::env::temp_dir().join("id-put-spec-targets-existing-file-test.txt");
        std::fs::write(&file, b"x").unwrap();
        let plain = file.to_str().unwrap().to_string();
        assert!(put_spec_targets_existing_file(&plain));
        assert!(put_spec_targets_existing_file(&format!("{plain}:custom")));
        std::fs::remove_file(&file).ok();
    }

    #[tokio::test]
    async fn test_cmd_put_hash_nonexistent_file() {
        let result = cmd_put_hash("/nonexistent/path/file.txt").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_cmd_put_local_file_nonexistent() {
        let result = cmd_put_local_file("/nonexistent/path/file.txt", None).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_cmd_put_multi_empty_no_files() {
        let result = cmd_put_multi(vec![], false, false, false, false).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("no files provided")
        );
    }

    #[tokio::test]
    async fn test_cmd_put_multi_content_requires_one_name() {
        // Content mode with no args
        let result = cmd_put_multi(vec![], true, false, false, false).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("--content requires exactly one name argument")
        );

        // Content mode with multiple args
        let result = cmd_put_multi(vec!["a".into(), "b".into()], true, false, false, false).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("--content requires exactly one name argument")
        );
    }

    #[tokio::test]
    async fn test_cmd_put_one_nonexistent() {
        let result = cmd_put_one("/nonexistent/file.txt", None, false).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_streaming_disk_staging_and_persistent_reader_import() {
        // Oracle: streamed FsStore hashes match `iroh_blobs::Hash::new(&payload)`, and invalid names fail before staging.
        let dir = tempfile::tempdir().unwrap();
        let store = open_store_at(dir.path().join("staging")).await.unwrap();
        let payload = vec![b'S'; 150_000];
        let expected_hash = Hash::new(&payload);

        let src = dir.path().join("large.bin");
        std::fs::write(&src, &payload).unwrap();
        let path_tag = add_path_temp(store.as_store().blobs(), &src, ImportMode::TryReference)
            .await
            .unwrap();
        assert_eq!(path_tag.hash(), expected_hash);

        let persistent_hash = add_reader_persistent(
            store.as_store().blobs(),
            std::io::Cursor::new(payload.clone()),
        )
        .await
        .unwrap();
        assert_eq!(persistent_hash, expected_hash);

        // Invalid names reject before reading/staging any input.
        let invalid = put_named_file("../bad.bin", &src).await;
        assert!(invalid.is_err());

        drop(path_tag);
        store.shutdown().await.unwrap();
    }
}
