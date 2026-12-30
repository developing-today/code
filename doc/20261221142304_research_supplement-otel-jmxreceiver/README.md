# OpenTelemetry Collector `jmxreceiver` Research Supplement

- **Batch**: `21513-b494` (`code-producer-seat`)
- **Track / Cells**: Track G (`G655-G657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [OpenTelemetry Collector Contrib -- `jmxreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/jmxreceiver)

## 1. Architecture & Execution Model

The `jmxreceiver` component in `opentelemetry-collector-contrib` collects JMX MBean metrics from target JVMs (such as Kafka, Cassandra, Tomcat, ActiveMQ, or generic JVM runtimes) by spawning a child JRE subprocess running either the **OpenTelemetry JMX Metric Gatherer** (Groovy-based helper) or the **OpenTelemetry JMX Scraper** (YAML metric-mapping runner). The child Java process scrapes the configured JMX endpoint and exports collected metrics over OTLP to an implicitly created local OTLP receiver inside the Collector.

## 2. Core Configuration Parameters

- **`jar_path`** (default: `/opt/opentelemetry-java-contrib-jmx-metrics.jar`): Filesystem path to a released JMX Gatherer or JMX Scraper JAR (1.9+). The receiver verifies the JAR SHA-256 against built-in release hashes; custom JAR builds require embedding `MetricsGathererHash` or `ScraperHash` via Go `-ldflags` at Collector compile time.
- **`endpoint`** (required): Either a full JMX Service URL (`service:jmx:<protocol>:<sap>`) or `host:port` (coerced to `service:jmx:rmi:///jndi/rmi://<host>:<port>/jmxrmi`), mapped to `otel.jmx.service.url`.
- **`target_system`**: Selects built-in metric definitions (for example, `jvm`, `kafka`, `tomcat`), mapped to `otel.jmx.target.system`. Custom target systems can be registered at build time via `AdditionalTargetSystems`.
- **`collection_interval` / `initial_delay`**: Controls scrape cadence (e.g., `10s`) and startup delay (e.g., `1s`).
- **Authentication & OTLP forwarding**: Supports `username`, `password` (typically via `${env:...}`), `additional_jars`, `resource_attributes`, `log_level`, and optional `otlp.endpoint` overrides.

## 3. Deprecation Notice & Operational Rationale

The `jmxreceiver` component is **deprecated** in `opentelemetry-collector-contrib` for two architectural reasons:

1. **Container & runtime mismatch**: Official OpenTelemetry Collector container images do not bundle a JRE, causing broken out-of-the-box deployments and heavy image bloat if Java is added.
2. **Subprocess anti-pattern**: Managing a child JVM lifecycle inside the Go Collector introduces operational complexity, memory overhead, and failure-isolation hazards.

## 4. Recommended Migration Path

Run the **OpenTelemetry JMX Scraper / JMX Metric Gatherer** as a standalone Java process (or sidecar container) configured to push metrics over OTLP directly to the Collector's standard `otlp` receiver, keeping the Collector lightweight and free of JRE subprocess dependencies.

## 5. References

- OpenTelemetry Collector Contrib `jmxreceiver` package documentation: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/jmxreceiver
- OpenTelemetry Collector Contrib CHANGELOG: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md
