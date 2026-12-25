# `irpc` — Unified In-Process & Remote QUIC RPC Framing in Iroh (`0.90`–`1.0`)

- **Slug**: `irpc-iroh-local-remote-rpc-framing`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [`iroh-blobs` v0.90–v0.105 & 16 KiB Bao Chunk Groups](../software-tools/iroh-blobs-0105-irpc-bao-chunk-groups.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)

## Overview

**`irpc`** is the lightweight Rust RPC abstraction introduced across `iroh-blobs` `v0.90+` (through `v0.105.0`) to unify zero-serialization in-process actor channels and remote QUIC/network RPC under one strongly typed Rust client interface. Sub-APIs (`tags`, `remote`, `downloader`) are implemented as zero-cost newtype wrappers around an `irpc` client.

## Open Questions for Deep Research (`r2`)

1. Inspect `irpc` wire framing (`postcard` / QUIC bi-streams) and streaming backpressure vs. `tarpc`, `tonic` (gRPC), and Cap'n Proto.
2. Evaluate using `irpc` as a lightweight local-or-remote service boundary for `Fleet` and `Super` Rust daemons.

## Primary Links

- [Iroh Blog — `iroh-blobs` v0.90 Upgrade Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
