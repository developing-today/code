# Research Supplement: OpenTelemetry Collector `kafkametricsreceiver` (`kafka_metrics`)

- **Batch**: `21513-b476` (`code-producer-seat`, Track G: `G631-G633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, Kafka Metrics Receiver README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/kafkametricsreceiver/README.md
  - OpenTelemetry Collector Contrib Releases: https://github.com/open-telemetry/opentelemetry-collector-contrib/releases

## Overview

The Kafka Metrics Receiver (`kafka_metrics`, with `kafkametrics` retained as a deprecated alias; stability: `beta` for metrics) scrapes cluster telemetry from Apache Kafka brokers (versions 2.x, 3.x, and 4.x including KRaft mode) and emits OTLP metrics covering brokers, topics, partitions, and consumer groups.

## Configuration and Operational Model

1. **Scrapers and Filtering**:
   - `scrapers`: Selects which metric groups to collect (`brokers`, `topics`, `consumers`).
   - `topic_match` (default `^[^_].*$`) excludes internal Kafka topics starting with `_`; `group_match` (default `.*`) filters scraped consumer groups.
   - `collection_interval` defaults to `1m` with `initial_delay: 1s`; `cluster_alias` attaches `kafka.cluster.alias`, and `kafka.cluster.id` can be enabled via `resource_attributes` for automatic cluster-ID discovery.
2. **Authentication and Transport**:
   - Top-level `tls` configures mTLS (`ca_file`, `cert_file`, `key_file`).
   - `auth.sasl` supports `SCRAM-SHA-256`, `SCRAM-SHA-512`, `AWS_MSK_IAM_OAUTHBEARER` (with `aws_msk.region`), and `PLAIN`.
   - `auth.kerberos` supports password or keytab (`use_keytab`, `keytab_file`, `config_file`) plus `disable_fast_negotiation` for KDCs without PA-FX-FAST support.
3. **Retry Policy**:
   - `retry.max` (default `20`) and `retry.backoff` (default `250ms`, exponential with jitter capped at `max(5s, backoff)`) govern admin and offset-fetch calls; internal metadata refresh is separately capped at 3 retries.

## Relevance to `developing-today/code`

- **Consumer-Lag Observability**: Scraping `brokers`, `topics`, and `consumers` directly over the Kafka wire protocol avoids JMX sidecar overhead while exposing partition offsets and consumer-group lag in OTLP.
- **Cardinality Control**: Pairing `topic_match` and `group_match` regexes with explicit `collection_interval` prevents metric explosion on multi-tenant clusters with ephemeral consumer groups.
