# Research Supplement: OpenTelemetry Collector Contrib `awsxrayreceiver`

- Batch: `21513-b646` (`offset-producer-seat`)
- Track / Cells: Track G (`G853-G855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/awsxrayreceiver

## Overview

The `awsxrayreceiver` component in `opentelemetry-collector-contrib` accepts
trace segments (spans) in the AWS X-Ray Segment Document format emitted by
existing AWS X-Ray SDKs and translates them into OpenTelemetry traces. It also
provides an optional local TCP proxy server for centralized sampling rule
retrieval and sampling statistics reporting.

## Core Configuration Surface

1. **UDP Segment Listener**:
   - `endpoint` (default `localhost:2000`): UDP address and port receiving
     X-Ray segment documents from X-Ray SDKs.
   - `transport` (default `udp`): Must remain `udp` because X-Ray SDKs emit
     segment documents exclusively over UDP.
2. **Centralized Sampling Proxy (`proxy_server`)**:
   - `endpoint` (default `0.0.0.0:2000`): Local TCP listener that relays SDK
     requests to the AWS X-Ray backend for sampling rules and statistics.
   - `proxy_address`: Optional upstream HTTP proxy for backend forwarding.
   - `insecure` (default `false`) and `server_name_override`: TLS verification
     and `ServerName` controls (keep `insecure: false` outside testing).
3. **AWS Authentication and Region Resolution**:
   - `region`: Target AWS region; falls back to environment variables or
     ECS/EC2 instance metadata unless `local_mode: true` disables metadata
     lookups.
   - `role_arn`: Optional IAM role assumed via STS for temporary credentials;
     otherwise uses the AWS Go SDK default credential chain.
   - `aws_endpoint`: Optional custom AWS X-Ray backend endpoint override.

## Implementation Notes for Telemetry Specs

- Bind UDP and TCP proxy listeners explicitly to loopback or private
  interfaces in multi-tenant environments rather than leaving `0.0.0.0:2000`
  exposed.
- Preserve AWS X-Ray metadata such as CloudWatch Log Group references during
  segment-to-OTLP span translation.
