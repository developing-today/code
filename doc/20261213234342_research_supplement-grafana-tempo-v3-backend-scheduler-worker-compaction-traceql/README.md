# Research Supplement: Grafana Tempo v3 -- `backend-scheduler`, `backend-worker` Compaction & TraceQL Metrics

- **Batch**: `21513-b132` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G172`-`G174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Grafana Tempo v3's architectural shift from legacy `ingester`/`compactor` targets to Kafka-backed `block-builder`/`live-store` and horizontally scalable `backend-scheduler`/`backend-worker` compaction, plus TraceQL metrics capabilities, from [Grafana Tempo: Compaction](https://grafana.com/docs/tempo/latest/reference-tempo-architecture/components/compaction/), [Grafana Tempo: Command Line Flags](https://grafana.com/docs/tempo/latest/set-up-for-tracing/setup-tempo/command-line-flags/), and [Grafana Tempo v3.1 Release Notes](https://grafana.com/docs/tempo/latest/release-notes/v3-1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Tempo v3 Component Model (`block-builder`, `live-store`, `backend-scheduler`, `backend-worker`)

- **Removal of Legacy Targets**: In Tempo 3.0, the legacy `ingester`, `compactor`, and `scalable-single-binary` targets were removed. Modern deployments compose `distributor`, `block-builder` (consumes from Kafka and writes blocks to object storage), `live-store` (serves recent Kafka data for real-time queries), `querier`, `query-frontend`, `metrics-generator`, `backend-scheduler`, and `backend-worker` (or `-target=all` for monolithic mode).
- **Scheduler/Worker Compaction, Retention & Redaction**: `backend-scheduler` coordinates three object-storage job types: **compaction** (merging small blocks to cut query scan fanout), **retention** (deleting expired blocks), and **redaction** (rewriting blocks to purge matching trace data, with rescan logic waiting for active compaction jobs before exposing rewritten blocks). Workers pull jobs over gRPC and report results via `UpdateJob`, while the scheduler updates the blocklist and periodically flushes its work cache to object storage for crash recovery.

### 2.2 Tenant-Ring Blocklist Sharding & TraceQL Metrics

- **Sharding Blocklist Polls**: By default, the worker ring is disabled and every `backend-worker` polls all tenants' blocklists. Enabling the ring shards tenant blocklist polling across workers, scaling object-storage polling horizontally.
- **TraceQL Metrics & Span Pruning (v3.1)**: Tempo v3.1 adds TraceQL metrics extrapolation (extrapolating head-sampled trace counts to reflect full traffic rates) with inline arithmetic (e.g., error-rate ratios in one query), alongside `metrics-generator` service-graph edge preservation under sampling and optional span pruning for `trace-by-id` v2 responses.

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                            | Guardrail                                                                                                                                            |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Upgrade failure from Tempo v2 to v3                              | Invoking removed `-target=ingester`, `-target=compactor`, or `-target=scalable-single-binary` targets | Migrate deployment manifests to `block-builder`, `live-store`, `backend-scheduler`, and `backend-worker` targets and validate with `--config.verify` |
| Excessive object-storage LIST/GET costs in multi-tenant clusters | Leaving the `backend-worker` tenant ring disabled so every worker polls every tenant's blocklist      | Enable the `backend-worker` ring to shard tenant blocklist polling and monitor blocklist length via the `Tempo - Backend Work` dashboard             |
| Premature compaction of freshly flushed vParquet5 blocks         | Dropping the `no-compact` marker during block copy/flush                                              | Keep Tempo updated (v3.1+ preserves `no-compact` on vParquet5 copies) and alert on failed/retried compaction jobs                                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Compaction (`backend-scheduler` & `backend-worker`) -- Grafana Tempo Documentation](https://grafana.com/docs/tempo/latest/reference-tempo-architecture/components/compaction/)
- [Command Line Flags & Targets -- Grafana Tempo Documentation](https://grafana.com/docs/tempo/latest/set-up-for-tracing/setup-tempo/command-line-flags/)
- [Version 3.1 Release Notes -- Grafana Tempo Documentation](https://grafana.com/docs/tempo/latest/release-notes/v3-1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Upgrade failure from Tempo v2 to v3 | Invoking removed `-target=ingester`, `-target=compactor`, or `-target=scalable-single-binary` targets | Migrate deployment manifests to `block-builder`, `live-store`, `backend-scheduler`, and `backend-worker` targets and validate with `--config.verify` |
  | Excessive object-storage LIST/GET costs in multi-tenant clusters | Leaving the `backend-worker` tenant ring disabled so every worker polls every tenant's blocklist | Enable the `backend-worker` ring to shard tenant blocklist polling and monitor blocklist length via the `Tempo - Backend Work` dashboard |
  | Premature compaction of freshly flushed vParquet5 blocks | Dropping the `no-compact` marker during block copy/flush | Keep Tempo updated (v3.1+ preserves `no-compact` on vParquet5 copies) and alert on failed/retried compaction jobs |
