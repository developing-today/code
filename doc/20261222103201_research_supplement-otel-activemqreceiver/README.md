# OpenTelemetry Collector Contrib -- `activemqreceiver` (Apache ActiveMQ Classic Receiver)

- **Batch**: `21513-b535` (`offset-producer-seat`, Track G, cells `G709-G711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib `receiver/activemqreceiver` documentation (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/activemqreceiver`)

## 1. Overview and Collection Architecture

`activemqreceiver` is an OpenTelemetry Collector Contrib receiver that collects broker, queue, and topic metrics from **Apache ActiveMQ Classic** instances over JMX. Unlike pure-Go HTTP scrapers, `activemqreceiver` delegates JMX MBean collection to the **OpenTelemetry JMX Metric Gatherer** JAR (running as a managed child JVM process) or connects to a JMX endpoint and translates ActiveMQ MBeans (`org.apache.activemq:type=Broker,...`) into OpenTelemetry metrics.

Note: For **ActiveMQ Artemis**, operators typically use `jmxreceiver` with custom Groovy/YAML target scripts or Artemis's Prometheus/Micrometer plugin rather than `activemqreceiver`.

## 2. Core Configuration Parameters

| Field                               | Default                                           | Description                                                                               |
| ----------------------------------- | ------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `endpoint`                          | `localhost:1099`                                  | ActiveMQ JMX service URL or `host:port` RMI endpoint.                                     |
| `collection_interval`               | `10s`                                             | Interval at which MBeans are polled and emitted.                                          |
| `username` / `password`             | `""`                                              | Optional JMX authentication credentials (supply via `${env:...}`).                        |
| `jar_path`                          | `/opt/opentelemetry-java-contrib-jmx-metrics.jar` | Path to the OpenTelemetry JMX Metric Gatherer JAR on the Collector host.                  |
| `keystore_path` / `truststore_path` | `""`                                              | JKS/PKCS12 keystores for TLS-protected JMX RMI connections.                               |
| `additional_jars`                   | `[]`                                              | Extra JARs added to the JMX Gatherer classpath when custom SSL/SASL providers are needed. |

### Example Collector Configuration

```yaml
receivers:
  activemq:
    endpoint: activemq-broker.internal:1099
    collection_interval: 30s
    username: ${env:ACTIVEMQ_JMX_USER}
    password: ${env:ACTIVEMQ_JMX_PASSWORD}
    jar_path: /opt/opentelemetry-java-contrib-jmx-metrics.jar
```

## 3. Key Emitted Metrics

- **Broker Resource Saturation**:
  - `activemq.memory.usage` / `activemq.memory.limit`: Broker JVM memory pool percentage/bytes used for pending messages.
  - `activemq.disk.store_usage` / `activemq.disk.temp_usage`: Persistent KahaDB store and non-persistent temporary store utilization (approaching 100% triggers Producer Flow Control).
  - `activemq.connection.count`: Active client connections.
- **Destination (Queue / Topic) Throughput & Backlog**:
  - `activemq.message.current`: Messages currently queued/pending per destination.
  - `activemq.message.enqueued` / `activemq.message.dequeued`: Cumulative inbound and outbound message counters.
  - `activemq.message.expired`: Messages dropped due to TTL expiration.
  - `activemq.message.wait_time.avg`: Average time messages wait before dispatch.
  - `activemq.consumer.count` / `activemq.producer.count`: Active consumers and producers per queue/topic.

## 4. Operational Caveats

- **JVM Runtime Dependency**: Because `activemqreceiver` spawns the JMX Metric Gatherer JAR, the Collector container image must include a compatible JRE (`java` on `PATH`) and the gatherer JAR; minimal distroless Collector images without Java will fail at receiver startup.
- **Cardinality Control**: Brokers with thousands of ephemeral temporary queues (`ActiveMQ.Advisory.*` or dynamic reply-to queues) can spike metric cardinality; filter or drop advisory destinations downstream via `filterprocessor` if not needed.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify the OpenTelemetry Collector Contrib URL (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/activemqreceiver`), and confirm key configuration fields and metric names.
