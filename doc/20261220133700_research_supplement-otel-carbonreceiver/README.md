# Research Supplement: OpenTelemetry Collector Contrib -- `carbonreceiver`

- **Batch**: `21513-b445` (`offset-producer-seat`)
- **Cells**: `G589-G591` (Track G -- OpenTelemetry Collector Contrib Receivers)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [OpenTelemetry Collector Contrib: `carbonreceiver` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/carbonreceiver/README.md)

## 1. Protocol Support and Maturity

`carbonreceiver` ingests metrics formatted in Graphite Carbon's **plaintext protocol** and converts them into OpenTelemetry metrics (`Stability: beta` for metrics).

## 2. Configuration Surface

| Setting            | Requirement / Default             | Behavior                                                                                                                                             |
| ------------------ | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `endpoint`         | Required (default `0.0.0.0:2003`) | Network address and port the receiver binds to.                                                                                                      |
| `transport`        | Required (default `tcp`)          | Must be `tcp` or `udp`.                                                                                                                              |
| `tcp_idle_timeout` | Optional (default `30s`)          | Maximum idle wait for new data on a TCP connection (ignored when `transport` is `udp`).                                                              |
| `parser.type`      | Optional (default `plaintext`)    | Selects `plaintext` or `regex` metric-name parser.                                                                                                   |
| `parser.config`    | Optional                          | Parser-specific rules (for `regex`: named capture groups, `name_prefix`, `name_separator`, static `labels`, and metric `type` such as `cumulative`). |

## 3. Verification & Design Takeaways for Spec-Gen

- Config validators should enforce `transport in {"tcp", "udp"}`, `parser.type in {"plaintext", "regex"}`, and warn or ignore `tcp_idle_timeout` under UDP.
- Regex parser test fixtures should cover named capture groups (`(?P<key_...>)`), `name_prefix`, `name_separator`, and static label injection so Graphite dot-delimited hierarchies map deterministically into OTel metric names and attributes.
