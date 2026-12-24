# Starter Draft: Durable Objects SQLite + R2 Data Catalog Iceberg Tiering for Launchpad & Fleet

- **Slug**: `do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Cloudflare Durable Objects SQLite (GA) & R2 Data Catalog / R2 SQL (Apache Iceberg, 2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)

## Open Questions to Verify in Next Pass

1. **Hibernating WebSocket Sync Room Prototype**: Benchmark a SQLite-backed Durable Object with WebSocket Hibernation for `id` / ROC Arcade lobby sync and verify duration billing stays near the ~\$12.50/mo hibernated profile.
2. **DuckDB -> R2 Data Catalog Iceberg Read Test**: Verify querying a Cloudflare R2 Data Catalog Iceberg table directly from local DuckDB via the Iceberg REST catalog endpoint with zero egress charges.
