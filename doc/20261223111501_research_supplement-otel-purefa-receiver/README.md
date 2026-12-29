# OpenTelemetry Collector `purefareceiver` (Pure Storage FlashArray Receiver)

- **Track**: Track G (`G769-G771`)
- **Batch**: `21513-b581` (`code-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib: _Promote `purefareceiver` to beta (#41662)_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/41897`)
  - OpenTelemetry Collector Contrib Issue #37754: _`[receiver/purefa]` Documented default endpoint doesn't match_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/37754`)
  - OpenTelemetry Collector Contrib v0.83.0 (`fa_array_name` label, #23889) and v0.73.0 (hosts scraper & required config docs, #14886): `https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.83.0`, `https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.73.0`

## 1. Component Role and Lifecycle Status

The `purefareceiver` component in `opentelemetry-collector-contrib` collects metrics from Pure Storage FlashArray storage systems and ingests them into the OpenTelemetry Collector metrics pipeline.

- **Pipeline Signal**: Metrics (shipped as part of `opentelemetry-collector-contrib`; promoted from alpha to **beta** stability in PR #41662).
- **Sibling Component**: Distinct from `purefbreceiver` (Pure Storage FlashBlade Receiver, which scrapes the Pure Storage FlashBlade OpenMetrics Exporter).

## 2. Configuration, Scraping Architecture, and Labeling

- **Required Endpoint Configuration**: `purefareceiver` requires an explicit `endpoint` configuration pointing to the target Pure Storage FlashArray / OpenMetrics scrape endpoint. As tracked in issue #37754, omitting `endpoint` can diverge from documented defaults unless validated explicitly at config load time.
- **Scraper Coverage**: Includes dedicated scrapers against the Pure Storage FlashArray API, including a **hosts** scraper (improved for visualization in v0.73.0 / #14886) alongside array-level telemetry.
- **Custom Identification Label (`fa_array_name`)**: Added in v0.83.0 (#23889, #21248, #22027), `purefareceiver` attaches the custom `fa_array_name` label to received metrics as a human-readable array identifier for downstream dashboards and alert routing.

## 3. Operational and Spec-Gen Invariants

- **Explicit Endpoint Validation**: Always specify `endpoint` explicitly in Collector YAML configurations and fail fast during config validation if `endpoint` is empty rather than relying on implicit defaults.
- **Label Cardinality and Naming**: Preserve `fa_array_name` consistently across multi-array deployments so array-level and host-level metrics join cleanly in Prometheus/OTLP backends.
- **Secret Hygiene**: Supply FlashArray API authentication tokens strictly via environment variable expansion or external secret stores rather than hardcoding credentials in Collector configuration files.
