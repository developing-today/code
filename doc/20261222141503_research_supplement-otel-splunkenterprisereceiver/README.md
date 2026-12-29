# Research Supplement: OpenTelemetry Collector Contrib -- `splunkenterprisereceiver`

- **Batch**: `21513-b539` (`code-producer-seat`)
- **Track / Cells**: Track G (`G715-G717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `splunkenterprisereceiver` README: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/splunkenterprisereceiver/README.md>
  - Component Metadata (`metadata.yaml`): <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/splunkenterprisereceiver/metadata.yaml>
  - OpenTelemetry Component Explorer: <https://explorer.opentelemetry.io/collector/components/contrib/splunkenterprisereceiver?type=receiver&version=0.160.0>

## 1. Purpose and Role

The `splunkenterprisereceiver` in `opentelemetry-collector-contrib` is a metrics receiver designed for operators maintaining Splunk Enterprise deployments. Rather than ingesting application telemetry pushed via HEC (handled by `splunkhecreceiver`), `splunkenterprisereceiver` polls Splunk Enterprise management REST APIs (`splunkd`, typically port `8089`) to collect operational health, license, indexing, and search telemetry as OpenTelemetry metrics.

## 2. Architecture and Scraping Model

- **Component Class**: `receiver` (`type: splunk_enterprise` in Collector pipelines) built on the Collector's `scraperhelper` scheduling framework.
- **Polling Cadence**: Executes periodic HTTP(S) queries against configured Splunk Enterprise endpoints at `collection_interval` (configurable per receiver instance) and translates Splunk XML/JSON REST responses into OTel `pmetric.Metrics`.
- **Target Topology**: Supports monitoring standalone instances as well as distributed Splunk roles (indexers, search heads, license managers, and cluster managers) by configuring dedicated endpoints and credentials per role.

## 3. Configuration and Security Controls

Key configuration areas when deploying `splunkenterprisereceiver` in production:

- **Endpoint and TLS (`confighttp`)**: Point `endpoint` at the Splunk management interface (`https://<host>:8089`). Because Splunk ships with self-signed management certificates by default, configure a trusted CA bundle (`tls.ca_file`) instead of leaving `tls.insecure_skip_verify: true` in production.
- **Authentication**: Use a dedicated least-privilege Splunk monitoring account or token via an OpenTelemetry Collector auth extension (such as `basicauth` or bearer token auth) restricted to read-only introspection and REST endpoints; never embed raw credentials in committed YAML configs (inject via environment variables or secret stores).
- **Timeout and Backpressure**: Set explicit `timeout` values shorter than `collection_interval` so slow search-head or indexer REST responses do not overlap scrape cycles.
- **Metric Filtering**: Use `metadata.yaml`-driven metric toggles (`metrics.<name>.enabled`) to disable high-cardinality or unused metric families before export.

## 4. Operational Validation Checklist

1. Verify network reachability and TLS trust chain to Splunk management port `8089` from the Collector host/pod.
2. Confirm the monitoring principal has read access to required `/services/...` introspection endpoints without admin write capabilities.
3. Pair the receiver with `batch` and `memory_limiter` processors in the Collector `metrics` pipeline to bound export burstiness across large indexer fleets.

## 5. Primary References

- OpenTelemetry Collector Contrib, `receiver/splunkenterprisereceiver/README.md`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/splunkenterprisereceiver/README.md>
- OpenTelemetry Collector Contrib, `receiver/splunkenterprisereceiver/metadata.yaml`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/splunkenterprisereceiver/metadata.yaml>
- OpenTelemetry Explorer, _Splunk Enterprise Receiver_: <https://explorer.opentelemetry.io/collector/components/contrib/splunkenterprisereceiver?type=receiver&version=0.160.0>
