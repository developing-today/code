# Structured Logging, Tracing Spans, and Secret Redaction Hygiene in Rust

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track G (`G46`, `G47`, `G48`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b37`
- **Date (UTC)**: `2026-12-11T23:59:00Z`

## 1. Purpose and Scope

Unstructured `println!` or flat `log::info!` strings lose causal context across concurrent async tasks and make it dangerously easy to leak secrets, bearer tokens, or private note contents into diagnostic logs. For `pkgs/id` (which runs both an interactive CLI and a long-lived async daemon), adopting structured `tracing` spans, OpenTelemetry-aligned field conventions, and type-level secret redaction ensures operators get actionable diagnostics without compromising privacy.

## 2. Primary Precedents and Mechanisms

### G46: Async-Aware Spans and Structured Fields (`tracing`)

- **Spans vs. Events**: Unlike point-in-time log lines, `tracing` models execution as nested, temporally bounded _spans_ with typed key-value fields (`%` for `Display`, `?` for `Debug`, or native primitives) and child _events_ ([`tracing` crate docs](https://docs.rs/tracing/latest/tracing/)).
- **Async Footgun Prevention**: Holding a synchronous `Span::enter()` guard across an `.await` point corrupts span parentage when tasks yield across Tokio worker threads. Async futures must instead use `Instrument::instrument(span)` or `#[tracing::instrument(skip_all, fields(...))]` ([`tokio-rs/tracing`](https://github.com/tokio-rs/tracing)).

### G47: Composable Subscribers, Dynamic Filtering, and OTel Alignment

- **Layered `tracing-subscriber`**: Separates instrumentation in library crates from formatting and export in binaries via `Registry::default().with(EnvFilter::from_default_env()).with(fmt_layer)`. Binaries can emit human-readable compact logs to TTYs and machine-parseable JSON lines when stderr is redirected or under `systemd` ([`tracing-subscriber` docs](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/)).
- **OpenTelemetry Logs Data Model**: Standardizes severity levels, timestamps, trace/span correlation IDs (`TraceId`, `SpanId`), resource attributes, and structured body/attribute maps so local JSON logs can be bridged to OTLP collectors without bespoke regex parsers ([OpenTelemetry Logs Data Model](https://opentelemetry.io/docs/specs/otel/logs/data-model/)).

### G48: Type-Safe Secret Redaction and `skip_all` Discipline

- **`secrecy` Wrapper Types**: Wrapping keys, tokens, and passwords in `SecretBox<T>` / `SecretString` guarantees that `Debug` and `Display` emit `[REDACTED]` rather than raw bytes and automatically zeroizes memory on drop ([`secrecy` crate docs](https://docs.rs/secrecy/latest/secrecy/)).
- **Default-Deny Instrumentation**: Using `#[tracing::instrument(skip_all, fields(doc_id = %id))]` instead of bare `#[tracing::instrument]` prevents newly added function parameters (such as request headers, file contents, or credentials) from being silently serialized into debug logs during future refactors.

## 3. Comparative Design Matrix

| Aspect                         | Flat `log` / `println!`              | `tracing` + `skip_all` + `secrecy`        |
| :----------------------------- | :----------------------------------- | :---------------------------------------- |
| Async task correlation         | Manual request IDs in format strings | Automatic via `.instrument(span)`         |
| Machine queryability           | Regex parsing of free text           | Typed JSON fields / OTel attributes       |
| Secret-leak resistance         | Relies on developer vigilance        | Enforced by `SecretBox` + `skip_all`      |
| Library vs. binary coupling    | Minimal                              | Libraries depend only on `tracing` facade |
| Runtime overhead when filtered | Format args avoided if disabled      | Fast-path callsite interest caching       |

## 4. Concrete Implications for `pkgs/id`

1. **Enforce `skip_all` on `#[tracing::instrument]`**: Require explicit allowlisted fields (IDs, byte counts, error variants, durations) on all instrumented functions so private note text and credentials cannot leak by default.
2. **Wrap sensitive config and auth values in `secrecy`**: Store API keys, session tokens, and encryption passphrases in `SecretString`/`SecretBox` so accidental `{:?}` formatting emits redacted placeholders.
3. **Dual TTY/JSON subscriber in `id-cli` / daemon**: Default to compact human-readable logs on interactive terminals and structured JSON lines when `--log-format json` or non-TTY daemon mode is active, controlled by `RUST_LOG` via `EnvFilter`.

## 5. Primary Sources (Verified HTTP 200)

1. Tokio `tracing` Crate Documentation: https://docs.rs/tracing/latest/tracing/
2. Tokio `tracing-subscriber` Crate Documentation: https://docs.rs/tracing-subscriber/latest/tracing_subscriber/
3. OpenTelemetry Specification, _Logs Data Model_: https://opentelemetry.io/docs/specs/otel/logs/data-model/
4. Rust `secrecy` Crate Documentation: https://docs.rs/secrecy/latest/secrecy/
5. Tokio `tracing` GitHub Repository: https://github.com/tokio-rs/tracing

- **Spans vs. Events**: Unlike point-in-time log lines, `tracing` models execution as nested, temporally bounded _spans_ with typed key-value fields (`%` for `Display`, `?` for `Debug`, or native primitives) and child _events_ ([`tracing` crate docs](https://docs.rs/tracing/latest/tracing/)).
  | Aspect | Flat `log` / `println!` | `tracing` + `skip_all` + `secrecy` |
  | :--- | :--- | :--- |
  | Async task correlation | Manual request IDs in format strings | Automatic via `.instrument(span)` |
  | Machine queryability | Regex parsing of free text | Typed JSON fields / OTel attributes |
  | Secret-leak resistance | Relies on developer vigilance | Enforced by `SecretBox` + `skip_all` |
  | Library vs. binary coupling | Minimal | Libraries depend only on `tracing` facade |
  | Runtime overhead when filtered | Format args avoided if disabled | Fast-path callsite interest caching |

3. OpenTelemetry Specification, _Logs Data Model_: https://opentelemetry.io/docs/specs/otel/logs/data-model/
