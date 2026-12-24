# Starter Draft: Cosmopolitan `v5.1` (`cosmo_dlopen`) vs. `zig cc` Hermetic Cross-Builds for `Fleet` Operator Tools

- **Slug**: `cosmopolitan-51-cosmo-dlopen-vs-zig-cc-hermetic-binaries-for-fleet`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md`](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Compare Cosmopolitan Libc `v5.1.0` APE fat binaries (`cosmocc`, `tlscc`, upgraded `cosmo_dlopen()`) against `zig cc` + Nix per-target static builds for distributing cross-OS `Fleet` / homelab bootstrap and rescue utilities.

## Open Questions for `r2` Promotion

1. How does `v5.1.0`'s upgraded `cosmo_dlopen()` behave on NixOS, macOS ARM64, and Windows 11 when loading a host TLS or SQLite/GPU shared library?
2. Does APE `binfmt_misc` friction on Linux/NixOS outweigh the convenience of a single cross-OS binary for our operator workflows?
3. What is the real-world binary size and `cosmo_shard()` `malloc()` throughput delta vs. `zig cc` + `musl`/`mimalloc`?
