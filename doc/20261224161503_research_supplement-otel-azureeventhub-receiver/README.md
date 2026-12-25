# Research Supplement: OpenTelemetry Collector Contrib -- `azureeventhubreceiver`

- **Batch / Cells**: `21513-b639` (Track G: `G844-G846`)
- **Primary Sources**:
  - Go Package Reference, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureeventhubreceiver` -- https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureeventhubreceiver
  - OpenTelemetry Ecosystem Explorer, _Azure Event Hub Receiver_ -- https://explorer.opentelemetry.io/collector/components/contrib/azureeventhubreceiver?type=receiver&version=0.160.0
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Telemetry Pipeline Role

The `azureeventhubreceiver` consumes telemetry streams exported by Azure resources and services into an Azure Event Hub, transforms raw Azure log and metric records into OpenTelemetry signals, and emits them into Collector pipelines.

- **Logs**: Consumes Azure diagnostic/activity log records from Event Hub partitions.
- **Metrics**: Parses Azure Metric Records (`records` array) into OpenTelemetry `Gauge` metrics carrying data points for `Total`, `Minimum`, `Maximum`, `Average`, and `Count`.

## 2. Authentication and Event Hub Addressing

- **`EventHubConfig`** (added in `v0.144.0`): Identifies the target hub via `namespace` (fully qualified Event Hub namespace) and `name` when using Collector `auth` extensions instead of a raw connection string.
- **Connection strings**: When authenticating via connection string, supply values strictly via environment variable substitution (never commit plaintext keys).

## 3. Distributed Consumption and Checkpoint Persistence

The receiver supports two checkpointing and partition-ownership models:

1. **Distributed Mode (`blob_checkpoint_store`, added in `v0.149.0`)**:
   - Uses the Azure SDK Event Hubs Processor backed by Azure Blob Storage (`BlobCheckpointStoreConfig`: `container_name` required, plus `connection` when parent `auth` is unused or `storage_account_url` when parent `auth` is configured).
   - Automatically coordinates partition ownership across multiple Collector replicas via blob leases, persists checkpoints to Blob Storage, and rebalances partitions on scale-up/scale-down.
   - **Mutual exclusion**: `blob_checkpoint_store` is mutually exclusive with single-instance `partition`, `offset`, and `storage` settings.
   - **Prerequisites**: The target blob container MUST pre-exist before Collector startup, and all replicas MUST share the same consumer group and container name.
2. **Single-Instance / Storage-Extension Mode**:
   - Uses a Collector `storage` extension to persist offsets; without a configured storage extension, checkpoints live only in memory, causing restarts to resume from the latest offset (risking missed or reprocessed events).

## 4. Operational Checklist

- Pre-create the checkpoint blob container and align consumer group names across all Collector replicas before enabling `blob_checkpoint_store`.
- Validate mutual exclusion between `blob_checkpoint_store` and `partition`/`offset`/`storage` in CI config checks.
- Store Azure Event Hub and Blob Storage credentials in environment variables or managed-identity auth extensions rather than static YAML.
