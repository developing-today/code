# OpenTelemetry Collector Contrib: azureblobreceiver (Azure Blob Receiver)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b566` (`offset-producer-seat`)
- **Cells**: `G751`, `G752`, `G753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The **Azure Blob Receiver** (`azureblobreceiver`) in `opentelemetry-collector-contrib` ingests **logs** and **traces** stored as blobs in Azure Blob Storage and emits them into OpenTelemetry Collector pipelines. Each blob is expected to contain a single telemetry payload.

## Go Package & Core Configuration

- **Go Module**: `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureblobreceiver`
- **Authentication (`auth`)**:
  - `connection_string` (default): Uses an Azure Storage connection string.
  - `service_principal`: Uses `ServicePrincipalConfig` (`tenant_id`, `client_id`, `client_secret`) with `cloud` selecting `AzureCloud` (default) or `AzureUSGovernment`.
  - `default`: Uses Azure `azidentity` default credential chain.
- **Event-Driven Ingestion (`EventHubConfig`)**: Listens on an Azure Event Hub endpoint (`endpoint`) triggered by `Blob Create` events so newly written telemetry blobs are fetched and decoded incrementally.

## Per-Signal Container & Encoding Configuration

Both `LogsConfig` and `TracesConfig` expose parallel settings:

- **`logs.container_name`** (default `"logs"`) and **`traces.container_name`** (default `"traces"`): Name of the Azure Blob container holding payloads for each signal.
- **`logs.encoding`** (default `"otlp_json"`) and **`traces.encoding`** (default `"otlp_json"`):
  - Built-in decoders: `otlp_json` (OTLP/JSON) and `otlp_proto` (OTLP/Protobuf).
  - Extensible decoders: Any registered encoding extension component ID implementing `plog.Unmarshaler` (for logs) or `ptrace.Unmarshaler` (for traces), enabling custom or Azure-native diagnostic log formats.

## Operational Notes

- Pair `azureblobreceiver` with `azureencodingextension` when ingesting Azure Monitor diagnostic logs archived to Blob Storage rather than OTLP-encoded payloads.
- Always store `client_secret` and connection strings via secret references or environment variables rather than inline plaintext configuration files.

## Primary Sources

- [pkg.go.dev: opentelemetry-collector-contrib/receiver/azureblobreceiver](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/azureblobreceiver)
- [OpenTelemetry Ecosystem Explorer: Azure Blob Receiver](https://explorer.opentelemetry.io/collector/components/contrib/azureblobreceiver)
