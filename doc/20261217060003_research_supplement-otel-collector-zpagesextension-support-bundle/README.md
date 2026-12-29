# OpenTelemetry Collector zpagesextension: Live Diagnostics & Support Bundles

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track G (`G376`-`G378`), Batch `21513-b285`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector/blob/main/extension/zpagesextension/README.md

## 1. Component Identity & Core Behavior

`zpagesextension` (`extension/zpagesextension`, shipped in `core`, `contrib`, and `k8s` distributions) exposes an HTTP endpoint (`endpoint`, default `localhost:55679`) serving live in-process diagnostic pages (zPages) for instrumented Collector components (all core receivers and exporters provide zPage instrumentation). This allows operators to inspect live trace/component behavior directly on the Collector without depending on an external observability backend.

### Mandatory `TracerProvider` Prerequisite

`zpagesextension` requires a `TracerProvider` supporting SDK `RegisterSpanProcessor` and `UnregisterSpanProcessor`. Setting `service::telemetry::traces::level` to `none` installs a No-Op `TracerProvider` that lacks these methods, making `zpagesextension` **incompatible** with `traces::level: none`.

## 2. Support Bundle Endpoint (Alpha)

Enabling the `support_bundle:` block under `extensions.zpages` exposes an alpha zip-archive diagnostic endpoint (for example `http://localhost:55679/debug/v1/supportbundle`):

| Setting / Behavior                | Details                                                                                                                                                         |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `archive_name`                    | Default `<command>-support-bundle` (e.g., `otelcol-contrib-support-bundle`, fallback `otel-support-bundle`); allowed characters: letters, digits, `.`, `_`, `-` |
| `gatherers.pprof.enabled`         | Default `true`; collects Go heap and goroutine profiles                                                                                                         |
| `gatherers.feature_gates.enabled` | Default `true`; collects the state of each Collector feature gate                                                                                               |
| Concurrency limit                 | Builds **one bundle at a time**; concurrent requests receive HTTP `429`                                                                                         |
| Gatherer selection errors         | Querying only disabled or unknown gatherers returns HTTP `400`; partial gatherer failures still return files from succeeding gatherers                          |

Each `v1` support bundle includes structured metadata covering `format` (`v1`), `bundle_id`, `capture` start/end timestamps, `collector` build info, Go `runtime` details (`GOMAXPROCS`, OS/arch, hostname), `resource` attributes, `gatherers` (`requested`, `ran`, `skipped` with reasons `disabled_in_config`, `unknown`, `unavailable`, or `failed`), and `files` (gatherer, timestamp, size, SHA-256 hash).

## 3. Security & Operational Takeaways

- **Localhost binding or TLS + auth**: Support bundles and zPages can expose sensitive host/runtime details and consume CPU/memory per request without built-in DoS rate limiting (the `429` guard only prevents concurrent builds). Keep the default `localhost:55679` binding or protect with TLS and an auth extension; never expose directly to the public Internet.
- **Pipeline config validation**: Spec validators enabling `zpages` must verify that `service.telemetry.traces.level` is not set to `none`.
