# Research Supplement: Rust `std::fs::File` -- Advisory Locking (`lock`, `lock_shared`, `try_lock`) & Filesystem Fallbacks

- **Batch**: `21513-b131` (`code-producer-seat`)
- **Track / Cells**: Track D (`D172`-`D174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes cross-platform advisory file locking using `std::fs::File` (`lock`, `lock_shared`, `try_lock`, `try_lock_shared`), unsupported-filesystem error detection, and NFS/platform shim patterns from [Cargo `src/cargo/util/flock.rs` (Rust Compiler / Cargo Source)](https://doc.rust-lang.org/beta/nightly-rustc/src/cargo/util/flock.rs.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Standard `File` Lock Methods & `TryLockError`

- **Blocking vs Non-Blocking API**: `std::fs::File` provides native exclusive and shared advisory locks: `file.lock() -> io::Result<()>`, `file.lock_shared() -> io::Result<()>`, `file.try_lock() -> Result<(), TryLockError>`, and `file.try_lock_shared() -> Result<(), TryLockError>`.
- **Centralized Shim Pattern**: In production tools such as Cargo, direct calls to `std::fs::File` lock methods are restricted via `clippy::disallowed_methods` to a single platform-abstraction shim (`flock.rs`) so that platform caveats (such as Solaris requiring an `fcntl` shim rather than `flock`) and contention diagnostics are handled uniformly.

### 2.2 Detecting Unsupported Filesystems & NFS Mounts

- **Cross-Platform "Unsupported" Error Mapping**: Network or virtual filesystems may reject advisory locks with OS-specific error codes rather than a uniform `io::ErrorKind::Unsupported`:
  - **Unix**: `libc::ENOTSUP`, `libc::EOPNOTSUPP`, and `libc::ENOSYS` (in addition to `ErrorKind::Unsupported`).
  - **Windows**: `ERROR_INVALID_FUNCTION` (in addition to `ErrorKind::Unsupported`).
- **Linux NFS Detection**: On Linux (`!musl`), tools can proactively detect NFS mounts via `libc::statfs` checking `buf.f_type as u32 == libc::NFS_SUPER_MAGIC as u32` to log clear warnings or degrade gracefully when lock daemons are unavailable.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                               | Guardrail                                                                                                               |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Hard crashes on NFS, FUSE, or read-only container mounts | Treating `ENOTSUP`/`EOPNOTSUPP`/`ENOSYS` or Windows `ERROR_INVALID_FUNCTION` as fatal lock contention    | Classify unsupported-lock OS errors explicitly and decide per workload whether to fail closed or degrade with a warning |
| Scattered inconsistent lock handling across a workspace  | Calling `File::lock()` directly in multiple modules without unified retry/contention logging             | Wrap `std::fs::File` lock methods behind a single workspace shim and enforce it via `clippy::disallowed_methods`        |
| Assuming advisory locks block uncooperative processes    | OS file locks (`flock`/`LockFileEx`) are advisory on Unix and do not prevent non-locking readers/writers | Combine lockfiles with atomic write-temp-and-rename (`persist`) for crash-safe state files                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`cargo/util/flock.rs` -- Rust / Cargo Official Source Documentation](https://doc.rust-lang.org/beta/nightly-rustc/src/cargo/util/flock.rs.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Hard crashes on NFS, FUSE, or read-only container mounts | Treating `ENOTSUP`/`EOPNOTSUPP`/`ENOSYS` or Windows `ERROR_INVALID_FUNCTION` as fatal lock contention | Classify unsupported-lock OS errors explicitly and decide per workload whether to fail closed or degrade with a warning |
  | Scattered inconsistent lock handling across a workspace | Calling `File::lock()` directly in multiple modules without unified retry/contention logging | Wrap `std::fs::File` lock methods behind a single workspace shim and enforce it via `clippy::disallowed_methods` |
  | Assuming advisory locks block uncooperative processes | OS file locks (`flock`/`LockFileEx`) are advisory on Unix and do not prevent non-locking readers/writers | Combine lockfiles with atomic write-temp-and-rename (`persist`) for crash-safe state files |
