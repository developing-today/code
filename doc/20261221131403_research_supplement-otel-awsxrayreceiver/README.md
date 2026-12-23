# Research Supplement: OpenTelemetry Collector Contrib -- `awsxrayreceiver`

- **Track / Cells**: Track G (`G652-G654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `receiver/awsxrayreceiver`, tracking discussions <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/31076>, <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/37414>, and <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/44001>

## 1. Architecture & Purpose

`awsxrayreceiver` is a drop-in replacement for the standalone AWS X-Ray Daemon inside the OpenTelemetry Collector. It receives raw AWS X-Ray trace segments pushed by AWS X-Ray SDKs over **UDP** (default `0.0.0.0:2000`, `transport: udp`), translates X-Ray JSON segment/subsegment documents into OpenTelemetry `ptrace.Traces`, and forwards them down the Collector's traces pipeline.

- **Push-Only Design**: Like the AWS X-Ray Daemon, `awsxrayreceiver` strictly listens for pushed UDP datagrams from instrumented workloads rather than polling the AWS X-Ray GetTraceSummaries/BatchGetTraces API.
- **Built-In Sampling Proxy (`proxy_server`)**: Because X-Ray SDKs also query a local TCP endpoint (`GetSamplingRules`, `GetSamplingTargets`) for centralized sampling decisions, `awsxrayreceiver` embeds an optional `proxy_server` (configured with `region`, `role_arn`, `aws_endpoint`, `tls`, and `local_mode`) that signs and forwards sampling-rule requests to the AWS X-Ray service.

## 2. Translation Details & Operational Notes

- **Segment Framing**: Incoming UDP packets use the AWS X-Ray daemon protocol (`{"format": "json", "version": 1}\n<segment JSON>`).
- **Metadata Preservation**: Translates X-Ray trace IDs, parent IDs, HTTP/SQL/AWS SDK annotations, fault/error/throttle flags, and CloudWatch Log Group metadata into OTLP span and resource attributes for downstream exporters (such as `awsxray` exporter or OTLP backends).
- **Validation Sensitivity**: Strict parsing of segment/cause fields (e.g., required `id` fields in nested cause/exception structures) means malformed custom SDK segments are rejected at ingestion rather than silently emitting invalid spans.
