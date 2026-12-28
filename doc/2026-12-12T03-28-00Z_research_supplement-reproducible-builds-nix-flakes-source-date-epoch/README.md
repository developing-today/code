# Track H Supplement (H52-H54): Reproducible Builds, Nix Flakes & SOURCE_DATE_EPOCH

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Build, Packaging, Release & Distribution) -- `H52`, `H53`, `H54`
- **Created**: 2026-12-12T03:28:00Z

## 1. Scope & Motivation

Bit-for-bit reproducible builds allow any third party to rebuild a released ID binary
from source and independently verify that its cryptographic hash matches the published
artifact. Eliminating host-dependent non-determinism (wall-clock timestamps, build
paths, locale ordering, archive metadata) makes binary caches trustworthy and enables
rapid detection of compromised build environments.

## 2. The `SOURCE_DATE_EPOCH` Specification (`H52`)

| Property               | Specification Requirement                                                                                                                             |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Canonical Format**   | ASCII representation of a base-10 integer number of seconds since the Unix epoch (`1970-01-01T00:00:00Z`), excluding leap seconds                     |
| **Propagation Rule**   | Build processes **MUST NOT** unset `SOURCE_DATE_EPOCH` for child processes; downstream compilers, archivers, and doc generators inherit it            |
| **Timestamp Clamping** | Prefer clamping file mtimes newer than `SOURCE_DATE_EPOCH` (e.g., GNU `tar --clamp-mtime`) rather than blindly overwriting older preserved timestamps |
| **Tool Adoption**      | Consumed directly by build scripts (Python, shell), archive tools (`tar`, `zip`), and packaging ecosystems (Nix, Debian, Rust build scripts)          |

Primary references:

- Reproducible Builds `SOURCE_DATE_EPOCH` documentation: https://reproducible-builds.org/docs/source-date-epoch/
- Reproducible Builds `SOURCE_DATE_EPOCH` formal specification: https://reproducible-builds.org/specs/source-date-epoch/

## 3. Common Non-Determinism Sources in Rust & Nix Releases (`H53`)

- **Embedded Build Timestamps**: `build.rs` scripts or release packagers that call
  `SystemTime::now()` break reproducibility; read `SOURCE_DATE_EPOCH` (set to the last
  git commit timestamp) whenever a timestamp must be embedded.
- **Archive & Tarball Metadata**: Normalize file ownership (`--owner=0 --group=0
--numeric-owner`), sort order (`--sort=name`), and mtimes (`--mtime="@$SOURCE_DATE_EPOCH"
--clamp-mtime`) when packaging release tarballs.
- **Pinned Toolchains via Nix Flakes**: Lock exact compiler, linker, and C-library
  inputs in `flake.lock` and `Cargo.lock` so rebuilds execute against identical
  dependency graphs rather than floating host packages.

## 4. Release Pipeline Recommendations for ID (`H54`)

1. **Export `SOURCE_DATE_EPOCH` in CI & Nix**: Derive `SOURCE_DATE_EPOCH` from the
   target commit timestamp (`git log -1 --pretty=%ct`) and propagate it unchanged to all
   build and packaging steps.
2. **Normalize Path Remapping**: Combine `SOURCE_DATE_EPOCH` with Rust `--remap-path-prefix`
   and locked `Cargo.lock` (`--locked`) so local checkout paths never leak into debuginfo
   or panic strings.
3. **Run Differential Rebuild Checks**: Periodically rebuild release artifacts on two
   distinct build hosts (different paths, clock times, and locales) and assert identical
   SHA-256 digests before publishing release checksums.
   | Property | Specification Requirement |
   | --- | --- |
   | **Canonical Format** | ASCII representation of a base-10 integer number of seconds since the Unix epoch (`1970-01-01T00:00:00Z`), excluding leap seconds |
   | **Propagation Rule** | Build processes **MUST NOT** unset `SOURCE_DATE_EPOCH` for child processes; downstream compilers, archivers, and doc generators inherit it |
   | **Tool Adoption** | Consumed directly by build scripts (Python, shell), archive tools (`tar`, `zip`), and packaging ecosystems (Nix, Debian, Rust build scripts) |
   --numeric-owner`), sort order (`--sort=name`), and mtimes (`--mtime="@$SOURCE_DATE_EPOCH"
   --clamp-mtime`) when packaging release tarballs.
