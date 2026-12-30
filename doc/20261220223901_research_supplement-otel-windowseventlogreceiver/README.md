# Research Supplement: OpenTelemetry Collector `windowseventlogreceiver`

- **Batch / Track**: `21513-b463` / Track G (`G613-G615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Go Package Documentation (`windowseventlogreceiver`): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/windowseventlogreceiver

## 1. Architecture and Core Configuration

`windowseventlogreceiver` is an OpenTelemetry Collector Contrib log receiver built on the Stanza log agent (`stanzareceiver`). It subscribes to a Windows Event Log `channel` (local or via `remote` server credentials) and passes each log entry through an optional chain of Stanza parser and general-purpose operators:

- **Channel resilience (`ignore_channel_errors`)**: Defaults to `false`; when `true`, logs a warning rather than shutting down the Collector if a configured channel cannot be opened.
- **Batching and rate limits**: `max_reads` (default `100`) bounds records read into memory per batch; polling intervals can be bounded per cycle (ignored when event-driven scraping is enabled).
- **Event data formatting**: When `raw` is `false`, `event_data` can emit either a flat `map` (named elements as keys, anonymous elements as `param1`, `param2`, ...) or the legacy `array` of single-key maps.

## 2. Event-Driven Scraping, Bookmarks, and Retry Semantics

- **Event-driven scraping (`event_driven_scraping` / feature gate `stanza.windows.eventDrivenScraping`)**: Wakes on Windows API signals instead of fixed-interval polling, reducing latency and idle CPU wakeups.
- **Bookmark persistence**: Linking a Collector storage extension persists Windows Event Log bookmarks across restarts; without a storage extension, bookmarks remain in memory only.
- **Downstream retry (`retry_on_failure`)**: Disabled by default; when enabled, pauses reading and retries failing batches with exponential backoff (`initial_interval` default `1s`, `max_interval` default `30s`, discarding after `5m` unless max elapsed time is `0`).

## 3. SID Enrichment and Operator Pipelines

- Automatically resolves Windows Security Identifiers (SIDs) to user and group names via a static map for well-known SIDs (`SYSTEM`, `LOCAL_SERVICE`) plus a configurable LRU cache with TTL for domain-joined hosts, while preserving the original SID fields.
- Supports Stanza timestamp parsing, flexible severity mapping, and custom operator chains (`type`, `id`, `output`).

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No Collector pipeline configs, runtime code, or build files are modified.
