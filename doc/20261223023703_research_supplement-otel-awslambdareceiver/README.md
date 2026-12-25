# OpenTelemetry Collector Contrib: awslambdareceiver (AWS Lambda Receiver)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b564` (`offset-producer-seat`)
- **Cells**: `G748`, `G749`, `G750`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The **AWS Lambda Receiver** (`awslambdareceiver`) in `opentelemetry-collector-contrib` enables an OpenTelemetry Collector deployed inside AWS Lambda to ingest AWS-native telemetry events (such as CloudWatch Logs or S3-delivered logs and metrics) and emit them through standard OpenTelemetry pipelines.

## Component Status & Distribution

- **Go Module**: `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/awslambdareceiver`
- **Stability**: `alpha` for `logs` and `metrics` signals (per Go package documentation).
- **Distribution**: Included in `otelcol-contrib` (`builder-config.yaml` and `versions.yaml`).

## Architecture & Configuration Pattern

- **Encoding Extension Delegation**: `awslambdareceiver` decouples AWS event reception from payload parsing by referencing an encoding extension (such as `awslogs_encoding` from `extension/encoding/awslogsencoding`) in the receiver configuration:
  - `receivers.awslambda.encoding` selects the configured encoding extension ID.
  - `service.extensions` registers the encoding extension alongside the collector's `logs` or `metrics` pipelines.
- **Lambda Deployment Pattern**: Operators deploy the collector as an AWS Lambda function wired to AWS event sources (e.g., S3 notifications or CloudWatch log subscriptions), forwarding decoded telemetry to downstream OTLP exporters (`otlphttp`, etc.).
- **Multi-Format Routing & Streaming Evolution**: Upstream development tracks multi-format S3 log routing (Issue #46458) so a single Lambda deployment is no longer restricted to one encoding extension per deployment, as well as dedicated AWS Lambda log unmarshaling (`START`, `END`, `REPORT` CloudWatch log records; Issue #44743) and streaming ingestion support.

## Primary Sources

- [pkg.go.dev: opentelemetry-collector-contrib/receiver/awslambdareceiver](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/awslambdareceiver)
- [GitHub Issue #44743: awslogsencodingextension support for AWS Lambda logs unmarshaling](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/44743)
- [GitHub Issue #46458: Multi-Format Log Support in awslambdareceiver](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/46458)
