# Research Supplement: PostgreSQL `contrib/basic_archive` WAL Archive Module

- **Batch**: `21513-b231` | **Track**: `H` (`H304`-`H306`)
- **Primary Sources**:
  - [PostgreSQL Documentation: F.5. basic_archive](https://www.postgresql.org/docs/current/basic-archive.html)
  - [PostgreSQL Doxygen: basic_archive.c](https://doxygen.postgresql.org/basic__archive_8c_source.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. H304 -- Loadable Archive Module Architecture

Introduced in PostgreSQL 15, loadable archive modules (`archive_library`) replace per-segment shell spawning (`archive_command`) with an in-process shared library loaded directly by the PostgreSQL archiver background process. `contrib/basic_archive` is the reference implementation bundled with PostgreSQL.

- **Configuration Parameters**:
  - `archive_mode = 'on'` (or `'always'` on standbys).
  - `archive_library = 'basic_archive'` (mutually exclusive with a non-empty `archive_command`; setting both raises a `FATAL` error when the archiver loads the library).
  - `basic_archive.archive_directory = '/path/to/archive/directory'`: Target directory for archived WAL segments; the directory MUST already exist and be writable by the server OS user.
- **Process Scoping and Live Reload**: `archive_library` is loaded exclusively by the archiver process, not by regular client backends. Changing `archive_library` via `ALTER SYSTEM` + `pg_reload_conf()` (`SIGHUP`) triggers an automatic archiver process restart to load the new library without restarting the cluster. Regular sessions inspecting or setting `basic_archive.archive_directory` before loading the module see custom GUC placeholder behavior unless `LOAD 'basic_archive'` is run.

## 2. H305 -- Crash-Safe Copy, Durability, and Idempotency

`basic_archive` improves on naive `test ! -f ... && cp %p ...` shell commands by enforcing filesystem durability and safe retry semantics inside the archiver process:

- **Atomic Temp-File + `durable_rename`**: The module copies each completed WAL segment to a temporary file prefixed with `archtemp` inside `basic_archive.archive_directory`, fsyncs the temporary file, and atomically moves it into the final segment path via `durable_rename()`, preventing partially written WAL files from appearing at the final destination after power loss or crash.
- **Duplicate Segment Handling**: If a destination WAL file with the same name already exists, `basic_archive` compares its contents against the source segment. Identical content returns success (making retries after a crash-window rename idempotent), whereas mismatched content fails with an error to prevent silently overwriting a divergent timeline or corrupted archive.
- **Archiver Error Handling**: Module failures are caught cleanly by the archiver's error-handling path so transient I/O errors are logged and retried without crashing the entire PostgreSQL postmaster.

## 3. H306 -- Operational Caveats and Spec-Gen Contracts

- **Orphaned `archtemp` Cleanup**: An abrupt server crash during an active copy can leave orphaned `archtemp.*` files in `basic_archive.archive_directory`. PostgreSQL recommends removing leftover `archtemp` files before restarting after a crash (and exercising caution if removing them while archiving is active so in-flight copies are not disturbed).
- **Reference-Module Scope**: `basic_archive` targets local or mounted POSIX filesystems only; it does not provide compression, encryption, object-store uploads, or retention pruning, and is intended as a clean template for custom C archive libraries or as a lightweight local-directory archiver.
- **Spec-Gen Invariants**: Any PostgreSQL WAL-archiving configuration validator MUST enforce: (1) mutual exclusion between `archive_library` and `archive_command`, (2) pre-existence and writability of `basic_archive.archive_directory`, (3) crash-recovery idempotency (byte-identical destination succeeds; byte-divergent destination fails closed), and (4) `archtemp` staging cleanup policy in post-crash runbooks.
