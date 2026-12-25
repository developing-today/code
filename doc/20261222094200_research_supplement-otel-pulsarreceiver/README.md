# OpenTelemetry Collector Contrib -- `pulsarreceiver` (Apache Pulsar Receiver)

- **Batch**: `21513-b533` (`offset-producer-seat`, Track G, cells `G706-G708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib `receiver/pulsarreceiver` documentation (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/pulsarreceiver`)

## 1. Overview and Role in Telemetry Pipelines

`pulsarreceiver` is an OpenTelemetry Collector Contrib receiver that consumes serialized telemetry signals -- **traces**, **metrics**, and **logs** -- from Apache Pulsar topics and forwards them into Collector pipelines. Paired with `pulsarexporter`, it allows organizations to decouple edge collectors from backend ingestion pipelines using Pulsar's tiered storage, multi-tenant namespaces, and partitioned topic fan-out.

## 2. Core Configuration Parameters

| Field                           | Default                                                      | Description                                                                                                    |
| ------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `endpoint`                      | `pulsar://localhost:6650`                                    | Pulsar broker service URL (`pulsar://` or `pulsar+ssl://`).                                                    |
| `topic`                         | Signal-dependent (`otlp_spans`, `otlp_metrics`, `otlp_logs`) | Pulsar topic (or persistent/non-persistent FQN such as `persistent://public/default/otlp_spans`).              |
| `consumer_name`                 | `otel-collector`                                             | Logical consumer identifier visible in Pulsar broker topic stats.                                              |
| `subscription`                  | `otel-collector`                                             | Pulsar subscription name; multiple collector replicas sharing a `Shared` subscription load-balance partitions. |
| `encoding`                      | `otlp_proto`                                                 | Payload unmarshaler (`otlp_proto`, `otlp_json`, `jaeger_proto`, `jaeger_json`, `raw` / `text` for logs).       |
| `auth`                          | (none)                                                       | Authentication block supporting `tls`, `token`, `athenz`, or `oauth2` client credentials.                      |
| `tls_allow_insecure_connection` | `false`                                                      | Permits skipping TLS certificate verification (development only).                                              |
| `tls_trust_certs_file_path`     | `""`                                                         | Path to CA trust bundle for `pulsar+ssl://` brokers.                                                           |

### Example Collector Configuration

```yaml
receivers:
  pulsar/traces:
    endpoint: pulsar+ssl://pulsar.internal:6651
    topic: persistent://telemetry/prod/otlp_spans
    consumer_name: otel-ingest-01
    subscription: otel-ingest-traces
    encoding: otlp_proto
    tls_trust_certs_file_path: /etc/ssl/certs/pulsar-ca.pem
    auth:
      token:
        token: ${env:PULSAR_JWT_TOKEN}
```

## 3. Decoding, Acknowledgments, and Backpressure

1. **Unmarshaling Errors**: If a message payload cannot be decoded under the configured `encoding`, `pulsarreceiver` logs the error and avoids blocking the consumer loop indefinitely; operators should verify producer (`pulsarexporter`) and consumer (`pulsarreceiver`) encodings match identically.
2. **Pipeline Delivery & Ack Timing**: Messages are acknowledged to the Pulsar broker (`Ack`) only after the downstream `ConsumeTraces` / `ConsumeMetrics` / `ConsumeLogs` call succeeds. Transient downstream failures trigger redelivery according to the Pulsar subscription's `negativeAckRedeliveryDelay` / `ackTimeout`.
3. **Horizontal Scaling**: Deploying multiple Collector pods with the same `subscription` name distributes topic partitions and messages across replicas; keep `memory_limiter` and `batch` processors enabled downstream to bound in-flight heap usage during backlog replay.

## 4. Operational Pitfalls

- **Mixed Signal Topics**: Never multiplex traces, metrics, and logs onto the same Pulsar topic under a single receiver instance; configure separate receiver instances (`pulsar/traces`, `pulsar/metrics`, `pulsar/logs`) with dedicated topics and subscriptions.
- **Secret Hygiene**: Always supply Pulsar JWT tokens or OAuth2 client secrets via environment variable substitution (`${env:PULSAR_JWT_TOKEN}`) or mounted secret files rather than inline YAML literals.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify the OpenTelemetry Collector Contrib URL (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/pulsarreceiver`), and confirm configuration field names (`endpoint`, `topic`, `subscription`, `encoding`, `auth`).
