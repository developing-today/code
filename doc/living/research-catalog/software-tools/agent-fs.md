---
created: 2026-12-20
last-modified: 2026-12-21
revision: 2
---

# `agent-fs` (Shared Agent Filesystem: Turso AgentFS, Factory `vfs` & ID Graph VFS)

- **Status:** `Deep Research Complete`
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`llm-wiki.md`](llm-wiki.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`turso-libsql.md`](turso-libsql.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview & Motivation

`agent-fs` encompasses SQLite-backed, inspectable virtual filesystems built specifically for AI coding and autonomous agent workflows. Rather than letting agents mutate raw host filesystems (hard to snapshot, audit, or sandbox) or trapping state inside ephemeral chat transcripts, an agent filesystem stores files, tool-call timelines, and copy-on-write overlays inside a single portable database file while exposing standard POSIX semantics via FUSE or NFS.

## 2. Architecture: Turso AgentFS vs. Factory-AI `vfs` vs. ID Graph VFS

### Turso `AgentFS` (`tursodatabase/agentfs`)

- **Single-File SQLite State**: `agentfs init my-agent` creates `.agentfs/my-agent.db` storing the full virtual filesystem, key-value state, and a SQL-queryable tool-call timeline (`agentfs timeline my-agent`).
- **POSIX Mounting (`FUSE` / `NFS`)**: `agentfs mount my-agent ./mnt` mounts the SQLite database via FUSE on Linux or NFS on macOS so unmodified Unix tools (`git`, `grep`, `diff`, `ls`, `tail`) work transparently; `agentfs run /bin/bash` launches a sandboxed shell with the database mounted at `/agent`.
- **Portability & Snapshotting**: Snapshotting an agent's complete state is literally `cp agent.db snapshot.db` (or WAL checkpoint + copy); SDKs are available for TypeScript (`agentfs-sdk`) and Rust.

### Factory-AI `vfs` (Hard Fork of `tursodatabase/agentfs` at `0.6.4`)

- **Normalized POSIX Schema**: Separates namespace (`dentries`) from file storage (`inodes` + chunked/inline content) to support hard links, POSIX metadata, sparse files, and SQL-queryable history.
- **Copy-on-Write Overlay & Whiteouts**: Captures dirty/untracked files over a base git checkout, records deletions as whiteouts, and packs local-only commits plus raw git index bytes while keeping git-ignored build caches base-local.
- **Content-Addressed Portable Sessions**: `vfs pack` acquires an exclusive lock, refuses live sessions (exit code 3), compacts on a private staging copy, and emits a manifest with whole-file `dbSha256` + per-chunk digests for resumable, out-of-order streaming across machines.
- **Performance Engineering**: Closes the gap against native `git` using kernel entry/attr TTLs, `ENOSYS-FLUSH` / `ENOSYS-OPEN` protocol levers, **FUSE-over-`io_uring`**, and cross-inode write batching.

### Comparison Against `developing-today/code` (`id-graph-v1` & Atlas VFS)

| Dimension                   | Turso `AgentFS` / Factory `vfs`                                                 | `pkgs/id/` Graph VFS & Atlas VFS                                              |
| --------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| **Primary Data Model**      | POSIX `dentries` + `inodes` + tool-call log in one SQLite file                  | Typed content-addressed graph entities, edges, capabilities, and projections  |
| **Multi-Agent Concurrency** | Single-writer SQLite WAL + exclusive session locks (`pack` refuses live mounts) | Causal / CRDT / journal-replicated multi-writer graph with capability scoping |
| **Unix Tool Compatibility** | Native via FUSE (Linux) / NFS (macOS) / `virtio-fuse`                           | Requires a FUSE/9P or MCP projection adapter over Graph VFS                   |
| **Best Fit**                | Ephemeral, auditable per-agent coding sandboxes & portable session handoff      | Long-lived, multi-user, capability-governed shared knowledge & app state      |

## 3. Design Trade-Offs & Failure Modes

1. **FUSE Context-Switch Overhead**: Naive userspace FUSE handlers incur two kernel-to-userspace round-trips per `stat`/`open`/`read`, making `git status` or `cargo check` orders of magnitude slower unless kernel attr/entry caching, write batching, and FUSE-over-`io_uring` are enabled.
2. **Stale Mounts & Lock Recovery**: Crashed FUSE daemons leave wedged mountpoints (`Transport endpoint is not connected`); production wrappers must follow Factory `vfs`'s crash-consistent recovery ladder (advisory kernel locks + stale mount detachment on resume).
3. **SQLite Single-Writer Contention**: Concurrent multi-agent writes to the same SQLite file serialize on the WAL write lock; multi-agent shared spaces should isolate per-agent CoW overlay databases and merge explicitly (or back onto `id-graph-v1` / Turso MVCC).
4. **No Native Capability Attenuation**: POSIX `uid`/`gid` bits inside a SQLite VFS do not enforce fine-grained per-agent capability attenuation; security boundaries still require OS/container sandboxing or capability-checked host APIs.

## 4. Concrete Relevance to `developing-today/code`

- Resolves census goal `look-into-agent-fs-and-llm-wiki-further`.
- **Recommendation**: Do **not** replace the ID Graph VFS (`pkgs/id/`) or Atlas VFS (`doc/2026-11-24_design_atlas_vfs_workstream_h_9100.md`) with `agentfs` as the primary multi-user storage layer. Instead, evaluate `AgentFS` / `vfs` as an **ephemeral per-agent CoW execution sandbox** whose sealed, content-addressed `dbSha256` session packs can be attached as auditable artifacts in `id-graph-v1` or `mcpx` workflows.

## 5. Verification & Evidence Classification

- **Verified Facts**: `tursodatabase/agentfs` provides single-file SQLite agent state with CLI (`init`, `fs`, `timeline`, `mount`, `run`), FUSE (Linux) / NFS (macOS) mounts, and TS/Rust SDKs; `Factory-AI/vfs` forked `agentfs` at `0.6.4` adding CoW overlays, whiteouts, `dbSha256` chunked manifests, advisory-lock recovery, and FUSE-over-`io_uring`.
- **Caveats**: Factory-AI `vfs` explicitly marks itself **Beta** ("use caution with production data").

## 6. Primary Sources & Citations

- Turso `tursodatabase/agentfs` GitHub Repository: https://github.com/tursodatabase/agentfs
- Turso Blog, _AgentFS with FUSE: SQLite-backed agent state as a POSIX filesystem_ (Dec 8, 2025): https://turso.tech/blog/agentfs-fuse
- Factory-AI `vfs` GitHub Repository: https://github.com/Factory-AI/vfs

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 census exploration.
- r2 (2026-12-21): Upgraded to `Deep Research Complete` in Lane 4 Batch 007 covering Turso `AgentFS`, Factory-AI `vfs` (`io_uring` FUSE, CoW whiteouts, `dbSha256` packs), failure modes, and architectural boundary vs. `id-graph-v1` / Atlas VFS.
