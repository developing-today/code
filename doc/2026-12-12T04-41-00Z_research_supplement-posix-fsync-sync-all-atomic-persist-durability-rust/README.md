# Track B Supplement (B61-B63): Filesystem Durability in Rust (sync_all, sync_data & Atomic NamedTempFile::persist)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Storage, Blobs & Content Addressing) -- `B61`, `B62`, `B63`
- **Created**: 2026-12-12T04:41:00Z

## 1. Scope & Motivation

Overwriting a local manifest, index, or config file in place risks leaving a zero-byte
or half-written file if the process crashes or the host loses power mid-write. Even
using `tempfile::NamedTempFile::persist` for atomic rename is **not** durable across
power loss by itself unless the temporary file's contents and the containing directory
entry are explicitly flushed to storage.

## 2. Rust Durability & Atomic-Replace Primitives (`B61`)

| Primitive                                                          | Semantics                                                                                   | Important Caveats                                                                                                             |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **`File::sync_all()`**                                             | Synchronizes both file data and file metadata to storage (`fsync`)                          | Use when durability errors must be explicitly detected and handled                                                            |
| **`File::sync_data()`**                                            | Synchronizes file content without necessarily flushing non-essential metadata (`fdatasync`) | Reduces disk operations for append-only WAL writes; some platforms fall back to `sync_all`                                    |
| **`NamedTempFile::with_prefix_in(prefix, dir)` + `persist(path)`** | Creates a temp file in the target directory and atomically replaces `path` via rename       | Cannot persist across different filesystems; **neither file contents nor containing directory are synchronized** by `persist` |
| **`BufWriter` + `File`**                                           | `std::fs::File` does not buffer reads/writes; wrap in `BufWriter` for many small writes     | Always call `flush()` on `BufWriter` _before_ `sync_all()` so user-space buffers reach the kernel first                       |

Primary references:

- Rust Standard Library `std::fs::File` (`sync_all`, `sync_data`, buffering): https://doc.rust-lang.org/std/fs/struct.File.html
- `tempfile::NamedTempFile` (`with_prefix_in`, `persist` caveats): https://docs.rs/tempfile/*/tempfile/struct.NamedTempFile.html

## 3. The Four-Step Crash-Safe Atomic Write Sequence (`B62`)

1. **Create Temp File in the Same Directory**: Use `NamedTempFile::with_prefix_in(..., target_dir)`
   so the temp file resides on the same filesystem mount as `target_path` (avoiding
   cross-device `EXDEV` errors on rename).
2. **Write, Flush & `sync_all()` the Temp File**: Flush any `BufWriter` and invoke
   `tmp.as_file().sync_all()?` _before_ calling `persist` so the new inode's data
   blocks are on disk before the directory entry points to it.
3. **Atomically Replace via `persist(target_path)`**: Atomically swaps the directory
   entry so concurrent readers observe either the complete old file or the complete new
   file -- never a partial write.
4. **Sync the Parent Directory**: Open `target_dir` and call `dir.sync_all()?` (on Unix)
   so the rename itself survives a sudden power loss.

## 4. Storage Recommendations for ID (`B63`)

1. **Centralize a Single `atomic_write_durable(path, bytes)` Helper**: Use the four-step
   write-flush-sync-persist-dirsync sequence for every mutable ID manifest, lockfile
   metadata, and local state checkpoint.
2. **Use `sync_data()` on Pre-Allocated WAL Segments**: When appending to a fixed-size
   write-ahead log where file length does not change on every record, prefer
   `File::sync_data()` to avoid unnecessary metadata flushes on each commit.
3. **Never Ignore `close()` / `sync_all()` Errors**: Check and surface I/O errors
   explicitly rather than relying on `Drop`, which silently discards write/close errors.
   | Primitive | Semantics | Important Caveats |
   | --- | --- | --- |
   | **`File::sync_all()`** | Synchronizes both file data and file metadata to storage (`fsync`) | Use when durability errors must be explicitly detected and handled |
   | **`File::sync_data()`** | Synchronizes file content without necessarily flushing non-essential metadata (`fdatasync`) | Reduces disk operations for append-only WAL writes; some platforms fall back to `sync_all` |
   | **`NamedTempFile::with_prefix_in(prefix, dir)` + `persist(path)`** | Creates a temp file in the target directory and atomically replaces `path` via rename | Cannot persist across different filesystems; **neither file contents nor containing directory are synchronized** by `persist` |
   | **`BufWriter` + `File`** | `std::fs::File` does not buffer reads/writes; wrap in `BufWriter` for many small writes | Always call `flush()` on `BufWriter` _before_ `sync_all()` so user-space buffers reach the kernel first |
   `tmp.as_file().sync_all()?` _before_ calling `persist` so the new inode's data
