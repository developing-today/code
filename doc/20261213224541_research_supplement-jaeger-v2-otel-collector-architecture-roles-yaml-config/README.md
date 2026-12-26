# Research Supplement: Jaeger v2 -- OpenTelemetry Collector Architecture, Roles & YAML Configuration

- **Batch**: `21513-b130` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G169`-`G171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Jaeger v2's OpenTelemetry Collector-based architecture, unified binary roles, storage/buffering topologies, and YAML configuration model from [Jaeger v2: Architecture](https://www.jaegertracing.io/docs/2.dev/architecture/), [Jaeger v2: Configuration](https://www.jaegertracing.io/docs/2.dev/deployment/configuration/), and [Jaeger Downloads & Deprecations](https://www.jaegertracing.io/download/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unified `jaeger` Binary & Role Decomposition

- **OpenTelemetry Collector Foundation**: Released in November 2024 (with Jaeger v1 reaching end-of-life on December 31, 2025), Jaeger v2 is built directly on the OpenTelemetry Collector framework. A single `jaeger` binary replaces the deprecated v1 `jaeger-collector`, `jaeger-query`, `jaeger-ingester`, and `jaeger-agent` binaries, and can be customized via the OpenTelemetry Collector Builder (`ocb`).
- **Deployment Roles**: Through YAML configuration, the binary runs as `collector` (receives spans, writes to storage), `query` (serves trace APIs and UI), `ingester` (consumes spans from Kafka into storage), or `all-in-one` (collector + query in one process). Splitting `collector` and `query` lets operators scale read and write paths independently with separate access policies. For host/sidecar forwarding, Jaeger recommends running the standard OpenTelemetry Collector rather than a dedicated Jaeger agent.

### 2.2 Storage Topologies & YAML-Only Configuration

- **Direct-to-Storage vs Kafka Buffering**: Direct-to-storage deployments rely on storage absorbing peak traffic (smoothed only by collector in-memory queues), whereas Kafka-buffered deployments decouple collectors from storage via `ingester` consumers. In-memory `all-in-one` loses data on restart, and Badger is limited to a single non-horizontally-scalable instance.
- **No v1-Style Implicit Env Vars**: Jaeger v2 is configured strictly via OpenTelemetry Collector YAML (`receivers`, `processors`, `connectors`, `exporters`, `extensions`) plus `--set` CLI overrides. It does **not** honor legacy Jaeger v1 environment variables; dynamic values must be explicitly referenced inside YAML via `${env:VAR:-default}` syntax (for example, `"${env:JAEGER_LISTEN_HOST:-localhost}:4317"`), aside from standard OTel Go SDK variables like `OTEL_EXPORTER_OTLP_ENDPOINT`.

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                              | Guardrail                                                                                                            |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Silent config regressions when migrating from Jaeger v1 to v2 | Relying on legacy Jaeger v1 environment variables that v2 ignores                       | Translate all v1 flags/env vars into an explicit OTel-style YAML config using `${env:NAME:-default}` interpolation   |
| Trace loss on container restart or traffic spikes             | Running `all-in-one` with in-memory storage or direct-to-storage under bursty workloads | Use an external storage backend with split `collector`/`query` roles, adding Kafka + `ingester` for burst absorption |
| Unbounded index growth on Elasticsearch backends              | Elasticsearch does not enforce native trace TTL                                         | Schedule `jaeger-es-index-cleaner` (or ILM policies) alongside Jaeger v2                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Architecture -- Jaeger v2 Documentation](https://www.jaegertracing.io/docs/2.dev/architecture/)
- [Configuration -- Jaeger v2 Documentation](https://www.jaegertracing.io/docs/2.dev/deployment/configuration/)
- [Download & Component Lifecycle -- Jaeger](https://www.jaegertracing.io/download/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent config regressions when migrating from Jaeger v1 to v2 | Relying on legacy Jaeger v1 environment variables that v2 ignores | Translate all v1 flags/env vars into an explicit OTel-style YAML config using `${env:NAME:-default}` interpolation |
  | Trace loss on container restart or traffic spikes | Running `all-in-one` with in-memory storage or direct-to-storage under bursty workloads | Use an external storage backend with split `collector`/`query` roles, adding Kafka + `ingester` for burst absorption |
  | Unbounded index growth on Elasticsearch backends | Elasticsearch does not enforce native trace TTL | Schedule `jaeger-es-index-cleaner` (or ILM policies) alongside Jaeger v2 |
