# Authorization CDC Watch Streams & Edge SQLite/D1 Permission Projections

- **Slug**: `authz-cdc-watch-streams-edge-projection`
- **Category**: `topics-concepts`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [SpiceDB Materialize & Zanzibar Leopard Precomputed AuthZ](../software-tools/spicedb-materialize-leopard-precomputed-authz.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Overview

Projecting precomputed ReBAC permission sets from a central SpiceDB `Watch` / `WatchPermissionSets` stream ([AuthZed Materialize Overview](https://authzed.com/docs/materialize/getting-started/overview)) into edge-local **SQLite / Turso / Cloudflare D1** tables allows edge workers and local-first clients to execute filtered list queries in a single local SQL join without cross-region authorization fanout.

## Initial Takeaways & Open Questions

- **Watermarks & Fail-Closed Staleness**: Each projected edge replica must track the last applied revision/ZedToken and fall back to central evaluation (or fail closed) when a request demands a fresher token.
- **Next Deep-Research Questions**:
  1. Design a minimal Rust/TypeScript projector consuming SpiceDB's open-source `Watch` API into Turso/libSQL with idempotent checkpointing.
  2. Quantify projection storage overhead per 1M `(subject, permission, resource)` tuples in SQLite `WITHOUT ROWID` tables.
