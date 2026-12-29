# OpenTelemetry Collector `skywalkingreceiver` Research Supplement

- **Batch**: `21513-b497` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G658-G660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [OpenTelemetry Collector Contrib -- `skywalkingreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/skywalkingreceiver)

## 1. Overview & Protocol Listeners

The `skywalkingreceiver` component in `opentelemetry-collector-contrib` ingests trace and metric telemetry emitted in Apache SkyWalking format (supporting Apache SkyWalking Java Agent 8.9.0+) and translates it into OpenTelemetry pipelines (`traces` and `metrics`).

By default, no protocol listener is enabled; operators must explicitly configure at least one protocol under `protocols`:

- **`grpc`**: Default endpoint `localhost:11800` (configured via `configgrpc.ServerConfig`).
- **`http`**: Default endpoint `localhost:12800` (configured via `confighttp.ServerConfig`).

## 2. Semantic Convention Migration Feature Gate

`skywalkingreceiver` (together with the SkyWalking encoding extension) exposes the `--feature-gates translator.skywalking.useStableSemconv` flag to opt into OpenTelemetry stable semantic conventions (v1.38.0), remapping legacy span/metric attribute names:

| Legacy Attribute   | Stable Semconv Attribute    |
| ------------------ | --------------------------- |
| `http.url`         | `url.full`                  |
| `http.status_code` | `http.response.status_code` |
| `db.system`        | `db.system.name`            |
| `db.name`          | `db.namespace`              |
| `net.peer.name`    | `server.address`            |

## 3. Operational Considerations

1. **Explicit bind-address hygiene**: Because default endpoints bind `localhost` (`11800` / `12800`), containerized deployments that receive remote agent traffic must bind an explicit interface (e.g., `0.0.0.0:11800`) paired with TLS/network policy controls.
2. **Metrics maturity**: Metrics ingestion in `skywalkingreceiver` is marked `development` stability; verify downstream dashboard queries before rolling out `translator.skywalking.useStableSemconv` in production.

## 4. References

- OpenTelemetry Collector Contrib `skywalkingreceiver`: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/skywalkingreceiver
- OpenTelemetry Collector Explorer: https://explorer.opentelemetry.io/collector/components/contrib/skywalkingreceiver
