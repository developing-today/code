# Research Supplement: Rust `std::fs::OpenOptions` & `File` Durability (`create_new`, `sync_data` vs `sync_all`)

- **Batch**: `21513-b140` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D184`-`D186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes file-creation atomicity, truncation rules, and crash-durability primitives in Rust's standard library from the official [Rust `std::fs::OpenOptions` documentation](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html) and [Rust `std::fs::File` documentation](https://doc.rust-lang.org/std/fs/struct.File.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `OpenOptions::create_new` & `truncate` Semantics

- **Atomic Exclusive Creation (`create_new(true)`)**: `OpenOptions::create_new(true)` (and the shorthand `File::create_new(path)`) creates a new file atomically and fails if any entry -- including a **dangling symlink** -- already exists at the target path (returning `ErrorKind::AlreadyExists` or another OS error). If the call succeeds, the returned `File` handle is guaranteed to be newly created, eliminating check-then-create TOCTOU races.
- **Write Prerequisite for `truncate(true)` and `create(true)`**: Opening with `truncate(true)` resets an existing file to length `0`, and `create(true)` creates the file if absent, but **the file must be opened with write access** (`write(true)` or `append(true)` where applicable) for creation/truncation to succeed.
- **Handle Sharing**: `File::try_clone` creates a new `File` instance sharing the same underlying OS file descriptor/handle, meaning reads, writes, and seeks on either handle affect the shared cursor simultaneously.

### 2.2 Durability: `File::sync_all` vs. `File::sync_data`

- **`File::sync_all(&self) -> io::Result<()>`**: Calls the platform `fsync` equivalent to flush both **file data and all OS-internal metadata** (such as timestamps and size changes) to persistent storage before returning.
- **`File::sync_data(&self) -> io::Result<()>`**: Calls the platform `fdatasync` equivalent to synchronize file contents while **potentially omitting non-essential metadata** to reduce disk I/O operations. Note that some platforms implement `sync_data` directly in terms of `sync_all`, and neither method flushes parent directory entries after a file creation or `rename` (durable atomic replacement requires syncing the parent directory separately on Unix).

## 3. Architecture & Operational Guardrails

| Hazard                                                               | Root Cause                                                                                                                | Guardrail                                                                                                                           |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| TOCTOU symlink overwrite or lock-file collision                      | Checking `path.exists()` before calling `File::create(path)`                                                              | Use `OpenOptions::new().write(true).create_new(true).open(path)` (or `File::create_new`) so existence check and creation are atomic |
| Newly written file vanishes or truncates to 0 bytes after power loss | Relying on `File::drop` or `BufWriter::flush` without calling `sync_all`/`sync_data` (and parent-dir sync after `rename`) | Write to a temp file, call `sync_all()` (or `sync_data()`), `rename` into place, and `sync_all()` the parent directory on Unix      |
| Silent `truncate(true)` failure                                      | Configuring `OpenOptions::new().read(true).truncate(true)` without `.write(true)`                                         | Always pair `.truncate(true)` with `.write(true)` and assert error handling on `open()`                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenOptions in `std::fs` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html)
- [File in `std::fs` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/fs/struct.File.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | TOCTOU symlink overwrite or lock-file collision | Checking `path.exists()` before calling `File::create(path)` | Use `OpenOptions::new().write(true).create_new(true).open(path)` (or `File::create_new`) so existence check and creation are atomic |
  | Newly written file vanishes or truncates to 0 bytes after power loss | Relying on `File::drop` or `BufWriter::flush` without calling `sync_all`/`sync_data` (and parent-dir sync after `rename`) | Write to a temp file, call `sync_all()` (or `sync_data()`), `rename` into place, and `sync_all()` the parent directory on Unix |
  | Silent `truncate(true)` failure | Configuring `OpenOptions::new().read(true).truncate(true)` without `.write(true)` | Always pair `.truncate(true)` with `.write(true)` and assert error handling on `open()` |
