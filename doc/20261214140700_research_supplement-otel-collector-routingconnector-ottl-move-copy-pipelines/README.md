# Research Supplement: OpenTelemetry Collector `routingconnector` -- OTTL Routing, `move` vs `copy` & Error Modes

- **Batch**: `21513-b161` (`code-producer-seat`)
- **Track / Cells**: Track G (`G211`-`G213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Routing Connector (`routingconnector`) - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/routingconnector/README.md), covering how the connector routes logs, metrics, and traces between OpenTelemetry Collector pipelines using OpenTelemetry Transformation Language (OTTL) conditions, `move` vs `copy` actions, and error handling modes.

## 2. Routing Table & OTTL Context Inference (`G211`)

- **`table` entries**: Each entry in the required `table` list specifies:
  - `condition` (preferred over verbose `statement`) written as an OTTL boolean expression (for example, `log.attributes["region"] == "east"` or `resource.attributes["env"] == "prod"`).
  - `pipelines` (required): one or more downstream Collector pipelines to receive matched telemetry.
- **Automatic context inference**: Using context-qualified paths (`resource.attributes[...]`, `span.attributes[...]`, `log.severity_number`) allows `routingconnector` to infer the OTTL context automatically; `table.context` should generally be omitted (and the legacy `request` context is deprecated in favor of `otelcol.client.metadata` / `otelcol.grpc.metadata`).

## 3. `move` vs. `copy` Actions & `default_pipelines` (`G212`)

- **`action: move` (default)**: Matched telemetry is moved to the target `pipelines` and removed from evaluation by subsequent routes in `table`. This prevents accidental duplicate delivery across mutually exclusive tenant or region pipelines.
- **`action: copy`**: Matched telemetry is cloned to the target `pipelines` while remaining available for subsequent route evaluation. This enables multi-destination fan-out -- for example, copying all logs to an archive pipeline before moving error logs to an incident pipeline, or copying production traces to `traces/prod` while also routing high-latency spans to `traces/high-latency`.
- **`default_pipelines` (optional)**: Receives any remaining telemetry that did not match an earlier `move` route.

## 4. `error_mode` Behavior (`G213`)

- **Three modes**: `error_mode` controls how OTTL evaluation errors are handled:
  - `ignore` (default): Logs the error, treats the failing condition as a non-match, and routes unmatched payloads to `default_pipelines`.
  - `silent`: Behaves like `ignore` (routes to `default_pipelines`) without logging errors.
  - `propagate`: Returns the error upstream rather than falling through silently.

## 5. Actionable Engineering & Pipeline Design Takeaways

1. **Order `copy` fan-out rules before `move` rules**: Because `move` consumes matched items, any cross-cutting archive or audit pipeline must use `action: copy` ahead of exclusive `move` routes.
2. **Always configure `default_pipelines`**: Prevent unmatched telemetry or records hitting `error_mode: ignore` from being silently dropped.
3. **Prefer `table.condition` with context-qualified paths**: Avoid deprecated `request` context and explicit `table.context` overrides unless strictly required.

## 6. References

- [Routing Connector (`routingconnector`) README - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/routingconnector/README.md)
