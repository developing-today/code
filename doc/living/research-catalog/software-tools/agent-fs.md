# `agent-fs` (Shared Agent Filesystem)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** Pending Wave 5 Research Issue
- **Related Entries:** [`llm-wiki.md`](llm-wiki.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`agent-fs` refers to shared, inspectable filesystem abstractions designed for multi-agent workflows so agents can persist, share, query, and version artifacts without relying solely on ephemeral chat context.

## 2. Architecture / Mechanics / Specification

Pending dedicated research run. Key design questions to investigate: POSIX vs virtual object namespace, conflict semantics under concurrent agent writes, content-addressing, and capability scoping per agent identity.

## 3. State of the Art & Prior Art

To be benchmarked against FUSE/Plan 9 9P, content-addressed object stores (iroh-blobs, Git), Turso/SQLite-backed virtual filesystems, and existing MCP filesystem servers.

## 4. Related Entities for Recursive Discovery

- [`llm-wiki.md`](llm-wiki.md)
- Plan 9 / 9P protocol
- SQLite-backed VFS implementations

## Supplemental: Relevance to `developing-today/code`

- Surfaced from census goal `look-into-agent-fs-and-llm-wiki-further` (unknown-stale; reminder slots long past with no output).
- Compare directly against the existing ID Graph VFS (`pkgs/id/`) and Atlas VFS (`doc/2026-11-24_design_atlas_vfs_workstream_h_9100.md`) before introducing any new storage layer.
