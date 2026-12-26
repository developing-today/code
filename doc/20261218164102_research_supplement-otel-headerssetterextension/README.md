# Research Supplement: OpenTelemetry Collector `headerssetterextension`

- **Batch**: `21513-b355` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G469`-`G471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Headers Setter Extension (`headerssetterextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/extension/headerssetterextension

## 1. Purpose: Dynamic Per-Request Outbound Header Injection (G469)

The `headerssetterextension` implements the OpenTelemetry Collector `auth.Client` extension interface (`configauth`) to inject static or dynamically propagated HTTP/gRPC metadata headers on outbound exporter requests (e.g., `otlp`, `otlphttp`, `prometheusremotewrite`).

Its primary use case is **multi-tenant header propagation** (such as `X-Scope-OrgID` for Grafana Mimir/Loki/Tempo or `Authorization` tokens) where the header value varies per incoming request rather than being fixed globally on the exporter:

- **End-to-End Propagation Chain**:
  1. Receiver enables `include_metadata: true` (populating incoming HTTP headers / gRPC metadata into `client.Info.Metadata` in `context.Context`).
  2. Any intermediate `batch` processor configured for multi-tenant isolation must partition batches by metadata key (`metadata_keys: [X-Scope-OrgID]`) so requests from different tenants are never merged into a single context.
  3. Exporter references `auth.authenticator: headers_setter`, which reads the configured header source for each outbound RPC and sets it on the outgoing HTTP/gRPC request.

## 2. Configuration Schema and Source Precedence (G470)

Each entry under `extensions.headers_setter.headers` supports:

- **`action`** (`string`, default `"upsert"`): `"insert"` (set only if absent), `"update"` (overwrite only if already present), `"upsert"` (insert or overwrite), or `"delete"` (remove header).
- **`key`** (`string`, required): Outbound HTTP header / gRPC metadata key name.
- **`value`** (`string`, optional): Static literal value to inject (mutually exclusive with `from_context` and `from_attribute`).
- **`from_context`** (`string`, optional): Reads value(s) from incoming `client.Metadata` key in `context.Context` (requires `include_metadata: true` on the receiver).
- **`from_attribute`** (`string`, optional): Reads value from a Collector context/batch attribute where supported.
- **`default_value`** (`string`, optional): Fallback value used if `from_context` / `from_attribute` is missing from the request context.

## 3. Multi-Tenant Pitfalls and Spec-Gen Invariants (G471)

- **Batch Processor Context Loss**: Standard `batchprocessor` without `metadata_keys` strips or drops per-request `client.Metadata` when merging batches; without `metadata_keys`, `from_context` will either miss the header (falling back to `default_value`) or fail tenant routing.
- **Mutual Exclusivity Validation**: Specifying both `value` and `from_context` on the same header rule (or omitting `key`) MUST fail Collector config validation at startup.
- **Config & Runtime Test Targets**:
  1. Verify `action: upsert` with `value: "tenant-a"` injects `X-Scope-OrgID: tenant-a` on outbound OTLP/HTTP and OTLP/gRPC requests.
  2. Verify `from_context: X-Scope-OrgID` forwards the incoming header value when `include_metadata: true` is set, and falls back to `default_value` when absent.
  3. Verify `action: insert` does not overwrite an existing header on the outgoing request, while `action: delete` strips it.
  4. Verify config specifying both `value` and `from_context` in one header rule fails validation cleanly.
- **Primary Source**: OpenTelemetry Collector Contrib, _Headers Setter Extension (`headerssetterextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/extension/headerssetterextension
