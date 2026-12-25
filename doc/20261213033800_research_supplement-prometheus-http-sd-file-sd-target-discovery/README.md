# Research Supplement: Prometheus `http_sd_configs` vs `file_sd_configs` Target Discovery

- **Batch**: `21513-b92` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G118`-`G120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Prometheus generic target discovery contracts from [Configuration -- Prometheus](https://prometheus.io/docs/prometheus/latest/configuration/configuration/) and [Prometheus generic HTTP service discovery -- O11y](https://o11y.eu/blog/prometheus-http-service-discovery/). It contrasts `http_sd_configs` with `file_sd_configs` across wire format, update triggers, restart behavior, authentication, and `__meta_` label conventions.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `http_sd_configs` Wire Contract

HTTP Service Discovery lets any external inventory or CMDB expose Prometheus scrape targets over HTTP without sharing a local filesystem or running a sidecar:

- **Status & Content-Type**: Endpoints must return `HTTP 200` and `Content-Type: application/json` (strictly enforced so Prometheus does not attempt to decode arbitrary endpoints).
- **Full-Snapshot Payload**: Every response must be a valid JSON array of target groups (`[{"targets": ["<host>:<port>"], "labels": {"<k>": "<v>"}}]`) containing **all** active targets -- there is no incremental delta protocol. When no targets exist, return an empty JSON list `[]`.
- **No Cross-Restart Caching**: Prometheus does not cache HTTP SD target lists across restarts; if computing the target list is expensive, cache it inside the discovery server itself.
- **Transport Auth**: Supports TLS, OAuth 2, Basic Auth, Bearer tokens, and client certificates. The discovery URL itself is **not** treated as confidential, so avoid embedding auth tokens in query strings.

### 2.2 `http_sd_configs` vs `file_sd_configs`

Both mechanisms share the exact same target-group schema, making adapters straightforward to migrate from file-based sidecars to HTTP endpoints, with two key operational differences:

- **Format Support**: `file_sd_configs` accepts both YAML and JSON files; `http_sd_configs` accepts **JSON only**.
- **Update Trigger**: `file_sd_configs` watches target files with `inotify` (event-driven updates as soon as a file changes, alongside periodic fallback refreshes), whereas `http_sd_configs` polls at a configured `refresh_interval`.

### 2.3 Label Hygiene (`__meta_` Prefix)

Published third-party HTTP SD endpoints should emit discovery attributes with a `__meta_` prefix so operators explicitly select and rename labels via `relabel_configs` rather than polluting every scraped time series with unwanted cardinality.

## 3. Operational Guardrails

| Hazard                                         | Root Cause                                                                | Guardrail                                                                                                |
| ---------------------------------------------- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Silent target discovery rejection              | Endpoint omits `Content-Type: application/json` or returns non-200 status | Enforce `Content-Type: application/json`, `HTTP 200`, and valid JSON (`[]` when empty) in endpoint tests |
| Auth token exposure in logs/UI                 | Embedding auth tokens directly in the `http_sd_configs` URL               | Use `basic_auth`, `authorization` (Bearer), `oauth2`, or mTLS `tls_config` instead of URL parameters     |
| High-cardinality label explosion               | Discovery endpoint emits raw unprefixed metadata labels                   | Prefix emitted attributes with `__meta_` and allowlist final labels in `relabel_configs`                 |
| Cold-start scrape outage on Prometheus restart | Slow or uncached CMDB query times out during initial poll                 | Cache the rendered JSON snapshot in the SD service with bounded refresh intervals                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Configuration -- Prometheus](https://prometheus.io/docs/prometheus/latest/configuration/configuration/)
- [Prometheus generic HTTP service discovery -- O11y](https://o11y.eu/blog/prometheus-http-service-discovery/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent target discovery rejection | Endpoint omits `Content-Type: application/json` or returns non-200 status | Enforce `Content-Type: application/json`, `HTTP 200`, and valid JSON (`[]` when empty) in endpoint tests |
  | Auth token exposure in logs/UI | Embedding auth tokens directly in the `http_sd_configs` URL | Use `basic_auth`, `authorization` (Bearer), `oauth2`, or mTLS `tls_config` instead of URL parameters |
  | High-cardinality label explosion | Discovery endpoint emits raw unprefixed metadata labels | Prefix emitted attributes with `__meta_` and allowlist final labels in `relabel_configs` |
  | Cold-start scrape outage on Prometheus restart | Slow or uncached CMDB query times out during initial poll | Cache the rendered JSON snapshot in the SD service with bounded refresh intervals |
