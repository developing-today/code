# OpenTelemetry Collector Contrib: RabbitMQ Receiver (`rabbitmqreceiver`)

- **Batch / Cell**: `21513-b628` / Track G (`G829-G831`)
- **Primary Source**: [opentelemetry-collector-contrib `receiver/rabbitmqreceiver/documentation.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/documentation.md)
- **Component Type**: `rabbitmq` (metrics scraper receiver)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Architecture and Data Collection Model

`rabbitmqreceiver` is a metrics-scraping receiver in `opentelemetry-collector-contrib` that polls a RabbitMQ node via the **RabbitMQ Management Plugin** HTTP API (rather than consuming AMQP message payloads). It periodically scrapes broker, node, and queue statistics and emits them as OpenTelemetry metrics.

Note the architectural distinction: `rabbitmqreceiver` is strictly for broker/node telemetry via the Management Plugin, whereas AMQP data-plane export is handled separately by `rabbitmqexporter`.

## 2. Metric Coverage and Opt-In Node Telemetry

Per `metadata.yaml` and upstream enhancements (including issue `#38976`), `rabbitmqreceiver` exposes core node and queue metrics alongside opt-in system resource metrics (disabled by default and toggled under the receiver's `metrics:` configuration block):

| Category            | Representative Metrics                                                                                                                                         |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Memory              | `rabbitmq.node.mem_used`, `rabbitmq.node.mem_limit`, `rabbitmq.node.mem_alarm` (opt-in), `rabbitmq.node.mem_used_details.rate` (opt-in)                        |
| Disk                | `rabbitmq.node.disk_free`, `rabbitmq.node.disk_free_limit` (opt-in), `rabbitmq.node.disk_free_alarm` (opt-in), `rabbitmq.node.disk_free_details.rate` (opt-in) |
| File Descriptors    | `rabbitmq.node.fd_used`, `rabbitmq.node.fd_total` (opt-in), `rabbitmq.node.fd_used_details.rate` (opt-in)                                                      |
| Sockets & Processes | `rabbitmq.node.sockets_used`, `rabbitmq.node.sockets_total`, `rabbitmq.node.proc_used`, `rabbitmq.node.proc_total`, `rabbitmq.node.uptime` (opt-in)            |
| Cluster Context     | `cluster_name` resource/attribute support for multi-cluster disambiguation                                                                                     |

## 3. Deployment and Security Checklist

1. **Management Plugin Prerequisite**: Confirm `rabbitmq_management` is enabled on the target RabbitMQ node and reachable over HTTPS/TLS from the Collector.
2. **Least-Privilege Credentials**: Provision a dedicated read-only monitoring user (tagged `monitoring`) rather than an `administrator` account; reference credentials via environment variables rather than plaintext config files.
3. **Cardinality and Opt-In Tuning**: Enable only the opt-in node alarm and rate metrics needed for SLO alerting (`mem_alarm`, `disk_free_alarm`, `fd_total`, `sockets_total`) and set an explicit `collection_interval` appropriate for the number of queues on the broker.

## 4. References

- [OpenTelemetry Collector Contrib -- `rabbitmqreceiver/documentation.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/documentation.md)
- [OpenTelemetry Collector Contrib -- `rabbitmqreceiver/metadata.yaml`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/metadata.yaml)
