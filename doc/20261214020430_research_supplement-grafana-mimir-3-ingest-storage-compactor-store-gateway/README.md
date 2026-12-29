# Research Supplement: Grafana Mimir 3.0 -- Ingest Storage Architecture, Compactor & Store-Gateway

- **Batch**: `21513-b137` (`code-producer-seat`)
- **Track / Cells**: Track G (`G178`-`G180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Grafana Mimir 3.0's Kafka-backed ingest storage architecture, per-tenant vertical and horizontal block compaction, and store-gateway bucket-index synchronization from the official [Grafana Mimir Ingest Storage Architecture](https://grafana.com/docs/mimir/latest/get-started/about-grafana-mimir-architecture/about-ingest-storage-architecture/), [Compactor Reference](https://grafana.com/docs/mimir/latest/references/architecture/components/compactor/), and [Store-Gateway Reference](https://grafana.com/docs/mimir/latest/references/architecture/components/store-gateway/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Ingest Storage Architecture (Mimir 3.0+)

- **Decoupled Write & Read Paths**: Starting in Grafana Mimir 3.0, ingest storage architecture replaces the classic stateful ingester replication path with a Kafka-compatible durable log. Distributors write incoming samples to Kafka, which handles write-path replication and durability; ingesters consume from partitions asynchronously to populate in-memory TSDB and on-disk WAL for queries.
- **Partition Assignment & Zone HA**: Each Kafka partition is consumed by one ingester per availability zone (each ingester consumes exactly one partition and tracks its offset in a dedicated consumer group). Ingesters derive their partition number from the numeric suffix of their instance ID matching `-([0-9]+)$` (e.g., `ingester-zone-a-0`).
- **Eventual vs. Strong Read Consistency**: By default, ingesters serve queries asynchronously without waiting for Kafka lag to drain so queries survive Kafka outages. When strong read consistency is enabled, the ingester waits (default up to **20 seconds**) until records written before the query-frontend received the query are consumed before serving or rejecting the request.

### 2.2 Compactor & Store-Gateway Block Lifecycle

- **Vertical & Horizontal Compaction**: The stateless **compactor** operates per tenant (concurrency bounded by `-compactor.compaction-concurrency`, one CPU core per compaction). **Vertical compaction** merges all overlapping 2-hour blocks uploaded by replicated ingesters for a tenant into a single deduplicated block; **horizontal compaction** then merges adjacent time-range blocks into larger blocks to shrink index and index-header memory footprints on store-gateways.
- **Bucket Index & Store-Gateway Sync**: The compactor maintains each tenant's **bucket index** and enforces retention deletions. Stateful **store-gateways** periodically download the bucket index (`-blocks-storage.bucket-store.sync-interval`), cache block **index headers** on local disk (reporting `/ready` as not-ready during initial startup sync), and fetch only the required index slices and chunks on demand at query time.

## 3. Architecture & Operational Guardrails

| Hazard                                       | Root Cause                                                                                | Guardrail                                                                                                                         |
| -------------------------------------------- | ----------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Ingester fails to map to its Kafka partition | Deploying ingesters with hostnames or `ring.instance-id` values not ending in `-<digits>` | Enforce StatefulSet pod naming or explicit `-([0-9]+)$` instance IDs per zone                                                     |
| Store-gateway cold-start readiness delays    | Ephemeral local disks forcing full index-header re-downloads on every restart             | Back store-gateways with persistent volumes so cached index headers survive restarts                                              |
| Query stalls during Kafka lag spikes         | Enabling strong read consistency globally without budgeting for the 20s wait window       | Reserve strong read consistency for workloads that strictly require read-after-write visibility and monitor ingester consumer lag |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [About Ingest Storage Architecture -- Grafana Mimir Documentation](https://grafana.com/docs/mimir/latest/get-started/about-grafana-mimir-architecture/about-ingest-storage-architecture/)
- [Grafana Mimir Compactor -- Grafana Mimir Documentation](https://grafana.com/docs/mimir/latest/references/architecture/components/compactor/)
- [Grafana Mimir Store-Gateway -- Grafana Mimir Documentation](https://grafana.com/docs/mimir/latest/references/architecture/components/store-gateway/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Ingester fails to map to its Kafka partition | Deploying ingesters with hostnames or `ring.instance-id` values not ending in `-<digits>` | Enforce StatefulSet pod naming or explicit `-([0-9]+)$` instance IDs per zone |
  | Store-gateway cold-start readiness delays | Ephemeral local disks forcing full index-header re-downloads on every restart | Back store-gateways with persistent volumes so cached index headers survive restarts |
  | Query stalls during Kafka lag spikes | Enabling strong read consistency globally without budgeting for the 20s wait window | Reserve strong read consistency for workloads that strictly require read-after-write visibility and monitor ingester consumer lag |
