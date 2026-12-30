# OpenTelemetry Collector Contrib: TCP Check Receiver (`tcpcheckreceiver`)

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track G (`G796-G798`)
- **Batch**: `21513-b602` (`offset-producer-seat`)

## 1. Component Overview

The OpenTelemetry Collector Contrib `tcpcheckreceiver` (canonical component type `tcp_check`; deprecated alias `tcpcheck` still accepted with a deprecation warning; stability: `alpha` for `metrics`) performs periodic synthetic TCP connectivity probes against a configured list of remote TCP endpoints and emits connection health/error metrics.

## 2. Configuration Surface & Operational Scope

1. **Scraper Controller & Target Configuration**:
   - Embeds `scraperhelper.ControllerConfig`, exposing `collection_interval` (default `60s`, accepting `ns`, `us`, `ms`, `s`, `m`, `h`).
   - `targets` (`[]*confignet.TCPAddrConfig`): List of target entries where `endpoint` (e.g., `example.com:443`, `localhost:10901`) is required and per-target `dialer.timeout` (e.g., `15s`) can bound TCP connection attempts.
2. **Metrics & Cumulative Error Semantics**:
   - Emits connection statistics and `tcpcheck.error` (updated in collector-contrib to report as a cumulative metric value).
3. **Current Protocol Boundary**:
   - Validates raw TCP dial connectivity only; unlike full blackbox synthetic probers, it does not perform application-layer send/expect banner exchanges (e.g., Redis `PING`/`PONG`, SMTP greetings) or non-HTTP TLS certificate expiry inspection.

## 3. Primary References

- OpenTelemetry Collector Contrib `tcpcheckreceiver` Go package docs: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/tcpcheckreceiver
- OpenTelemetry Collector Contrib Changelog: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md
- Synthetic Monitoring Receiver Proposal (Issue #45990): https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/45990
