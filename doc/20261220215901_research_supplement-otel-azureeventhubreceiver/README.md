# Research Supplement: OpenTelemetry Collector `azureeventhubreceiver`

- **Batch / Track**: `21513-b461` / Track G (`G610-G612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Go Package Documentation (`azureeventhubreceiver`): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureeventhubreceiver
  - OpenTelemetry Collector Component Explorer: https://explorer.opentelemetry.io/collector/components/contrib/azureeventhubreceiver?type=receiver&version=0.160.0

## 1. Component Role and Signal Mapping

`azureeventhubreceiver` is an OpenTelemetry Collector Contrib receiver (`receiver/azure_event_hub`) that consumes telemetry streams emitted to Azure Event Hubs over AMQP:

- **Logs (`azure` format)**: Extracts Azure diagnostic log records from AMQP message payloads, parses them, and maps fields from the Azure common log format into OpenTelemetry log attributes.
- **Metrics**: Parses Azure Metric Records arrays (`records`) into OpenTelemetry `Gauge` metrics with data points representing `Total`, `Minimum`, `Maximum`, `Average`, and `Count`.
- **Time format configuration**: Supports per-signal `TimeFormat` slices (`logs`, `metrics`, `traces`) for parsing custom timestamp layouts.

## 2. Authentication and Distributed Consumption

- **Event Hub identity (`EventHubConfig`)**: Accepts `name` and fully qualified `namespace` (for example `<namespace>.servicebus.windows.net`) when authenticating via an Azure auth extension (`azure_auth`) rather than a raw connection string.
- **Distributed Blob Checkpoint Store (`BlobCheckpointStoreConfig`)**: When `blob_checkpoint_store` is configured (`connection` or `storage_account_url` plus required `container_name`), the receiver switches to the Azure SDK Processor to:
  - Coordinate partition ownership across multiple collector replicas via Azure Blob Storage leases.
  - Persist consumer checkpoints to Azure Blob Storage.
  - Automatically rebalance partitions as collector instances join or leave.
- **Mutual exclusion**: `blob_checkpoint_store` is mutually exclusive with single-instance `partition`, `offset`, and `storage` extension settings.

## 3. Buffering and Checkpoint Persistence Trade-offs

- **SDK Prefetch buffer**: The Azure SDK asynchronously prefetches events into a local cache (default `300` when configured as `0`; negative values disable prefetch) so `ReceiveEvents` returns locally without blocking on network round trips.
- **Restart semantics without persistence**: If neither `blob_checkpoint_store` nor a Collector storage extension is configured, checkpoint state lives only in memory; restarts resume from the latest offset and risk message gaps or duplicate reprocessing.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No Collector pipeline configs, runtime code, or build files are modified.
