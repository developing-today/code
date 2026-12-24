# Research Supplement: OpenTelemetry Collector Contrib -- `azureblobreceiver`

- **Batch / Cells**: `21513-b637` (Track G: `G841-G843`)
- **Primary Sources**:
  - Go Package Reference, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureblobreceiver` -- https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureblobreceiver
  - OpenTelemetry Ecosystem Explorer, _Azure Blob Receiver_ -- https://explorer.opentelemetry.io/collector/components/contrib/azureblobreceiver
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Supported Signals

The `azureblobreceiver` ingests **logs** and **traces** stored as blobs in Azure Blob Storage into OpenTelemetry Collector pipelines. Each blob is expected to contain a single telemetry payload.

## 2. Modes of Operation and Lifecycle Semantics

1. **Event-Driven Mode (`event_hub`)**:
   - Subscribes to an Azure Event Hub endpoint (`EventHubConfig.endpoint`) receiving Azure Storage `Blob Create` events.
   - Upon event arrival, fetches the referenced blob, decodes its payload into `plog.Logs` or `ptrace.Traces`, forwards it to the pipeline, and **deletes the blob after processing**.
2. **Polling Mode**:
   - Periodically lists all blobs in the configured `logs` and `traces` containers, processes each blob, and **deletes each blob after processing**.

Because processed blobs are deleted automatically, dedicated staging/export containers should be used rather than shared archival buckets.

## 3. Authentication and Cloud Configuration

- **`auth`** (default: `connection_string`):
  - `connection_string`: Authenticates using an Azure Storage connection string (keep secret via environment variable reference, never hardcoded).
  - `service_principal` (`ServicePrincipalConfig`): Uses `tenant_id`, `client_id`, and `client_secret` (added in `v0.101.0`).
  - `default`: Uses Azure DefaultAzureCredential chain (e.g., Managed Identity or workload identity).
- **`cloud`** (default: `AzureCloud`): Selects the Azure cloud environment when using `service_principal` authentication (`AzureCloud` or `AzureUSGovernment`).

## 4. Container and Encoding Configuration

Per-signal sub-blocks (`LogsConfig`, `TracesConfig`):

- **`logs.container_name`** (default: `"logs"`), **`traces.container_name`** (default: `"traces"`).
- **`logs.encoding`** / **`traces.encoding`** (default: `"otlp_json"`):
  - Built-in decoders: `otlp_json` and `otlp_proto`.
  - Extensible: accepts the component ID of any configured Collector encoding extension implementing `plog.Unmarshaler` (for logs) or `ptrace.Unmarshaler` (for traces).

## 5. Operational Checklist

- **Credential isolation**: Reference storage connection strings and `service_principal.client_secret` by environment variable name only.
- **Blob deletion safety**: Isolate ingestion containers from long-term audit storage since `azureblobreceiver` deletes blobs once processed.
- **Backpressure & retry**: Pair the receiver with a memory limiter and persistent sending queue downstream so transient exporter outages do not cause unrecovered blob deletion.
