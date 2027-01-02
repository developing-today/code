# Capability `wants` Protocol (Implemented Contract)

Canonical reference for the implemented guest-to-host capability declaration
(`wants`) and event protocol in `pkgs/id/crates/id-caps/src/world_caps.rs`,
`pkgs/id/crates/id-caps/src/world_caps/catalog.rs`, and
`pkgs/id/crates/id-caps/src/world_caps/client.rs`.

> Note on `ABI.md` alignment: `pkgs/id/examples/roc-world/ABI.md` (outside
> `id-caps`) is aligned with this contract on the nine `platform.roc` modules,
> `MAX_LOC_WATCHES = 4`, duplicate-key rejection, the `args` object-or-null
> rule, and the optional advisory `"reason"` field on refusal events. This
> document remains the canonical full provider catalog.

## 1. Document Schema (`parse_wants`)

A program returns a UTF-8 JSON object from `plaza_wants`:

```json
{
  "v": 1,
  "subscribe": ["time.tick:1000", "players"],
  "requests": [{ "id": "r0", "cap": "chat.say", "args": { "text": "hello" } }]
}
```

Parsing rules enforced by `id_caps::world_caps::parse_wants`:

- Document size is checked before JSON parsing: UTF-8 byte length must be at
  most `MAX_WANTS_BYTES` (`65536`).
- Duplicate JSON keys anywhere in the document are **rejected** at parse time
  (`id_core::json_unique::parse_json_without_duplicate_keys`), preventing
  last-wins collapsing of `v`, `subscribe`, `requests`, or request `args`.
- Top-level value must be a JSON object. Unknown top-level keys (outside `v`,
  `subscribe`, `requests`) and unknown per-request keys (outside `id`, `cap`,
  `args`) are silently ignored by the backwards-compatible `parse_wants` API.
  Development and CI validators can opt in to diagnostics without changing the
  parsed `Wants` value:

  ```rust
  let (wants, diagnostics) = parse_wants_with_diagnostics(text)?;
  for diagnostic in diagnostics {
      eprintln!("warning: {diagnostic}");
  }
  ```

  Each warning contains the original key and its exact JSON Pointer path, for
  example `unknown wants key "arg" at /requests/0/arg`. Pointer segments use
  RFC 6901 escaping (`~` → `~0`, `/` → `~1`). Keys inside request `args` are
  capability-specific and are not inspected. Validators that want strict
  behavior can fail when this diagnostic list is non-empty. The existing
  `cargo test -p id-caps` wants-protocol contract suite checks default
  compatibility, exact warning paths, valid documents with no warnings, and
  duplicate-key rejection before diagnostics.
- `v` (optional unsigned integer): if present, must equal `WANTS_VERSION = 1`
  (`version.as_u64() == Some(1)`; `null` and floats such as `1.0` are rejected).
- `subscribe` (optional array of strings; if present, must be a JSON array, not
  `null`): at most `MAX_WANTS_ENTRIES` entries (enforced on the raw array before
  deduplication, independently of `requests`); each spec must be
  `1..=MAX_NAME_BYTES` bytes (byte length only; unlike `request.id`, control
  characters are not rejected at parse time). Entries are parsed via
  `Subscription::parse` and deduplicated into a `BTreeSet<Subscription>` before
  interval-count limits are checked:
  - `"players"` → `Subscription::Players`.
  - `"time.tick:<ms>"` with `<ms>` parsed via Rust `u64::from_str` and `ms > 0`
    → `Subscription::Tick(ms)` (at most `MAX_TICK_INTERVALS` distinct
    `time.tick` intervals per document, enforced at parse time after
    deduplication). Leading zeros and a leading `+` (for example,
    `"time.tick:00500"` or `"time.tick:+500"`) parse to the same `u64`,
    deduplicate, and canonicalize via `Subscription::spec()` to
    `"time.tick:<ms>"`. Zero or non-numeric intervals parse as
    `Subscription::Unknown(spec)`; valid intervals below the world's
    `min_tick_ms` floor are refused at subscription-application time by
    `id-worlds` (`apply_subscriptions` via `subscription_refused_event` with
    `error: "bad_args"`), not rejected by `parse_wants`.
  - `"loc.watch"` (canonicalized via `Subscription::spec()` to
    `"loc.watch:5000"`, `MIN_LOC_WATCH_INTERVAL_MS = 5000`) or
    `"loc.watch:<ms>"` with `<ms>` parsed via `u64::from_str` and
    `ms >= MIN_LOC_WATCH_INTERVAL_MS` → `Subscription::LocWatch(ms)` (at most
    `MAX_LOC_WATCHES` distinct `loc.watch` subscriptions per document, enforced
    at parse time after deduplication; leading zeros and a leading `+`
    canonicalize identically to `time.tick`). A `loc.watch*` spec that fails
    `parse_loc_watch_interval_ms` (sub-floor interval, non-numeric interval, or
    foreign suffix) does not fail `parse_wants`; it parses as
    `Subscription::Unknown(spec)` and is refused once per spec at
    subscription-application time by `id-worlds` (`apply_subscriptions` via
    `subscription_refused_event` with `error: "bad_args"`).
  - Any other non-empty spec up to `MAX_NAME_BYTES` parses as
    `Subscription::Unknown(spec)` (with `sub.cap() == spec`) and is decided by
    `CapLedger::decide`.
- `requests` (optional array of objects; if present, must be a JSON array, not
  `null`): at most `MAX_WANTS_ENTRIES` entries, preserved in input order.
  - `id`: required string, `1..=MAX_NAME_BYTES` bytes, no control characters,
    unique within `requests`.
  - `cap`: required string, `1..=MAX_NAME_BYTES` bytes (byte length only;
    control characters are not rejected at parse time and unknown names are
    later decided by `CapLedger::decide`).
  - `args`: optional (defaults to `null` when omitted); if present, **must be a
    JSON object or `null`** (numbers, strings, arrays, and booleans are
    rejected so handlers cannot silently widen omitted-field defaults).
    Compact re-serialized `args` (`serde_json::to_vec(&args)`) must be at most
    `MAX_ARGS_BYTES` bytes (raw input whitespace does not count against this
    limit, though it still counts against `MAX_WANTS_BYTES`).

## 2. Enforced Limits

### 2.1 Document, Subscription, and Event Framing Limits

| Constant                    |   Value | Meaning                                                                    |
| --------------------------- | ------: | -------------------------------------------------------------------------- |
| `WANTS_VERSION`             |     `1` | Protocol version expected in optional `"v"`                                |
| `MAX_WANTS_BYTES`           | `65536` | Largest `wants` JSON document (64 KiB)                                     |
| `MAX_WANTS_ENTRIES`         |    `64` | Maximum `subscribe` entries and maximum `requests` entries per document    |
| `MAX_NAME_BYTES`            |    `64` | Maximum request `id`, subscription spec, or capability name length (bytes) |
| `MAX_ARGS_BYTES`            |  `8192` | Maximum serialized request `args` size (8 KiB)                             |
| `MAX_EVENT_BYTES`           | `65536` | Maximum host-to-guest event JSON size (64 KiB)                             |
| `MAX_PENDING_FORMS`         |    `64` | Maximum open forms an actor may hold for trusted device adapters           |
| `MAX_TICK_INTERVALS`        |     `4` | Maximum distinct `time.tick` intervals per document                        |
| `MAX_LOC_WATCHES`           |     `4` | Maximum concurrent `loc.watch` subscriptions per document                  |
| `MIN_LOC_WATCH_INTERVAL_MS` |  `5000` | Minimum `loc.watch` sampling interval (milliseconds)                       |

Additional protocol constants in `id_caps::world_caps`:

- `UNKNOWN_CAP_USAGE_KEY = "<unknown>"`: shared usage bucket in `CapLedger`
  so guest-controlled unknown capability names cannot grow usage maps without
  bound.
- `CLIENT_PROVIDER_NAMESPACE = "client."`: reserved prefix for
  `ProviderSide::Client` providers.

### 2.2 Provider-Specific Limits (`id_caps::world_caps`, `world_caps::client`, `http_request`, and `ws_connect`)

| Provider family      | Constant                               |        Value | Meaning                                                                                                                                                                                                                                                           |
| -------------------- | -------------------------------------- | -----------: | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat.history`       | `MAX_CHAT_HISTORY_LINES`               |         `64` | Maximum chat lines returned by one `chat.history` request                                                                                                                                                                                                         |
| `schedule.*`         | `MAX_PENDING_SCHEDULES`                |         `64` | Maximum pending schedules per world                                                                                                                                                                                                                               |
| `schedule.*`         | `MAX_SCHEDULE_ID_BYTES`                |         `64` | Maximum schedule id length (printable ASCII `0x20..=0x7e`)                                                                                                                                                                                                        |
| `schedule.*`         | `MAX_SCHEDULE_HORIZON_DAYS`            |         `30` | Maximum schedule horizon past host clock (days)                                                                                                                                                                                                                   |
| `schedule.*`         | `MAX_SCHEDULE_HORIZON_MS`              | `2592000000` | Maximum schedule horizon / recurrence interval (`30 * 86_400_000` ms)                                                                                                                                                                                             |
| `schedule.*`         | `MAX_SCHEDULE_FIRES_PER_WAKEUP`        |         `64` | Maximum due schedules delivered per actor wakeup                                                                                                                                                                                                                  |
| `schedule.*`         | `MAX_SCHEDULE_RECURRENCES`             |       `1024` | Maximum finite fire count for a recurring `schedule.at` (`2..=1024`)                                                                                                                                                                                              |
| `kv.*`               | `MAX_KV_KEY_BYTES`                     |        `256` | Maximum `kv` key length (printable ASCII `0x20..=0x7e`)                                                                                                                                                                                                           |
| `kv.*`               | `MAX_KV_VALUE_BYTES`                   |       `8192` | Maximum serialized `kv` value size (8 KiB)                                                                                                                                                                                                                        |
| `kv.*`               | `MAX_KV_ENTRIES`                       |       `1024` | Maximum `kv` entries per world                                                                                                                                                                                                                                    |
| `kv.*`               | `MAX_KV_TOTAL_BYTES`                   |      `65536` | Maximum total `kv` bytes (keys + serialized values) per world (64 KiB)                                                                                                                                                                                            |
| `blob.*`             | `MAX_BLOB_ID_BYTES`                    |         `64` | Canonical lowercase-hex blob hash length (32-byte BLAKE3 / `iroh-blobs` hash)                                                                                                                                                                                     |
| `blob.*`             | `MAX_BLOB_BYTES`                       |       `4096` | Maximum decoded `blob.put` content size (4 KiB)                                                                                                                                                                                                                   |
| `blob.*`             | `MAX_BLOB_ENCODED_BYTES`               |       `5464` | Maximum base64-encoded `blob.get` payload size (`4 * ((4096 + 2) / 3)`)                                                                                                                                                                                           |
| `blob.*`             | `MAX_BLOBS`                            |        `256` | Maximum stored blobs per world                                                                                                                                                                                                                                    |
| `blob.*`             | `MAX_BLOB_TOTAL_BYTES`                 |     `262144` | Maximum total decoded blob bytes per world (256 KiB)                                                                                                                                                                                                              |
| `http.fetch`         | `MAX_HTTP_FETCH_URL_BYTES`             |       `2048` | Maximum `http.fetch` URL length (bytes)                                                                                                                                                                                                                           |
| `http.fetch`         | `MAX_HTTP_FETCH_RESPONSE_BYTES`        |      `32768` | Maximum `http.fetch` response body size (32 KiB)                                                                                                                                                                                                                  |
| `http.fetch`         | `MAX_HTTP_FETCH_REDIRECTS`             |          `3` | Maximum redirect hops followed per `http.fetch`                                                                                                                                                                                                                   |
| `http.fetch`         | `MAX_HTTP_FETCH_TIMEOUT_MS`            |      `10000` | Total time budget across all hops for one `http.fetch` (ms)                                                                                                                                                                                                       |
| `http.fetch`         | `MAX_HTTP_FETCH_BURST`                 |         `10` | Maximum `http.fetch` attempts per world per rate window                                                                                                                                                                                                           |
| `http.fetch`         | `HTTP_FETCH_RATE_WINDOW_MS`            |      `60000` | `http.fetch` rate-limit window duration (ms)                                                                                                                                                                                                                      |
| `http.fetch`         | `MAX_HTTP_FETCH_SOURCES`               |         `64` | Maximum app-declared `http.fetch` sources (`http_fetch_url.rs`, `HttpFetchSource` with optional `capture_lifetime_ms`; expired captures return `http_fetch_capture_expired`)                                                                                      |
| `purity.fetch_allow` | `fetch_policy::MAX_REDIRECT_HOPS`      |          `5` | Maximum redirect hops for Level 5 declarative `[[purity.fetch_allow]]` rules (`fetch_policy.rs`; note divergence from `MAX_HTTP_FETCH_REDIRECTS = 3`, strips `CREDENTIAL_HEADERS`: `authorization`, `cookie`, `proxy-authorization`, `x-api-key`, `x-auth-token`) |
| `notify`             | `MAX_NOTIFY_BURST`                     |          `5` | Maximum `notify` attempts per world per rate window                                                                                                                                                                                                               |
| `notify`             | `NOTIFY_RATE_WINDOW_MS`                |      `60000` | `notify` rate-limit window duration (ms)                                                                                                                                                                                                                          |
| `records.read`       | `RESULT_EVENT_ENVELOPE_BYTES`          |       `1024` | Envelope bytes reserved from `MAX_EVENT_BYTES` for `records.read` results                                                                                                                                                                                         |
| `records.read`       | `MAX_RECORDS_RESULT_PAGE_BYTES`        |      `64512` | Maximum `records.read` result page size (`MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES`)                                                                                                                                                                         |
| Session records      | `MAX_RECORDS_PAGE_BYTES`               |     `786432` | Maximum session-protocol / host view records page size (768 KiB; not via `result_event`)                                                                                                                                                                          |
| Session records      | `MAX_SELECTED_RECORDS`                 |         `64` | Maximum record IDs named in one `selected_records` request                                                                                                                                                                                                        |
| Session records      | `MAX_SELECTED_RECORD_ID_BYTES`         |        `256` | Maximum UTF-8 record ID length in `selected_records` (bytes)                                                                                                                                                                                                      |
| `device.info`        | `DEVICE_MANIFEST_VERSION`              |          `1` | Supported `device.info` manifest version (`manifest.v`)                                                                                                                                                                                                           |
| `client.file.read`   | `MAX_CLIENT_FILE_READ_BYTES`           |      `32768` | Maximum single `client.file.read` response size (32 KiB)                                                                                                                                                                                                          |
| `client.notify`      | `MAX_CLIENT_NOTIFY_RESPONSE_BYTES`     |       `1024` | Maximum `client.notify` acknowledgment response size (1 KiB)                                                                                                                                                                                                      |
| `http.request`       | `MAX_HTTP_REQUEST_HEADERS`             |         `16` | Maximum request headers set by a program on one `http.request` (`http_request.rs`)                                                                                                                                                                                |
| `http.request`       | `MAX_HTTP_REQUEST_HEADER_VALUE_BYTES`  |       `1024` | Maximum single `http.request` header value length (bytes)                                                                                                                                                                                                         |
| `http.request`       | `MAX_HTTP_REQUEST_BODY_BYTES`          |       `4096` | Maximum `http.request` body length (`MAX_ARGS_BYTES / 2`, 4 KiB)                                                                                                                                                                                                  |
| `http.request`       | `MAX_HTTP_REQUEST_RESPONSE_BYTES`      |      `32768` | Maximum `http.request` response body size (`MAX_HTTP_FETCH_RESPONSE_BYTES`, 32 KiB)                                                                                                                                                                               |
| `http.request`       | `MAX_HTTP_RESPONSE_HEADERS`            |         `32` | Maximum allowlisted response headers returned to a program                                                                                                                                                                                                        |
| `http.request`       | `MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES` |       `2048` | Maximum single returned `http.request` response header value (bytes)                                                                                                                                                                                              |
| `http.request`       | `MAX_HOST_HEADER_BINDINGS`             |         `64` | Maximum operator-bound host credential header entries (`HostHeaderBinding`)                                                                                                                                                                                       |
| `http.request`       | `MAX_SECRET_NAME_BYTES`                |         `64` | Maximum secret name length on a `HostHeaderBinding` (bytes)                                                                                                                                                                                                       |
| `ws.connect`         | `MAX_WS_CONNECT_PROTOCOLS`             |          `8` | Maximum WebSocket subprotocol entries per `ws.connect` (`ws_connect.rs`)                                                                                                                                                                                          |
| `ws.connect`         | `MAX_WS_PROTOCOL_BYTES`                |         `64` | Maximum single WebSocket subprotocol token length (bytes)                                                                                                                                                                                                         |
| `ws.connect`         | `MAX_WS_CLIENT_MESSAGE_BYTES`          |    `1048576` | Maximum configurable WebSocket message size ceiling (1 MiB; default `65536`)                                                                                                                                                                                      |
| `ws.connect`         | `MIN_WS_IDLE_TIMEOUT_MS`               |       `1000` | Minimum configurable WebSocket idle timeout (ms)                                                                                                                                                                                                                  |
| `ws.connect`         | `MAX_WS_IDLE_TIMEOUT_MS`               |     `300000` | Maximum configurable WebSocket idle timeout (ms; default `DEFAULT_WS_IDLE_TIMEOUT_MS` `60000`)                                                                                                                                                                    |
| `ws.*` / `net.*`     | `MAX_OUTBOUND_SOCKETS_PER_WORLD`       |          `8` | Maximum concurrent outbound WebSocket / raw network sockets per world                                                                                                                                                                                             |
| `net.send`           | `MAX_NET_SEND_BYTES`                   |      `65536` | Maximum single `net.send` payload size (64 KiB)                                                                                                                                                                                                                   |
| `net.*`              | `MAX_NET_READ_CHUNK_BYTES`             |      `16384` | Maximum chunk size read from a raw socket per delivery event (16 KiB)                                                                                                                                                                                             |

Note: the world actor (`id-worlds`) also bounds its in-memory
`handled_requests` deduplication set at `4096` entries; when exceeded, ids not
present in the current `wants.requests` document are evicted (at-least-once
semantics).

## 3. Response Events and Error Codes

Request result (`id_caps::world_caps::result_event`):

- Success: `{"cap":"result","id":"<id>","ok":true,"value":<json>}`
- Failure: `{"cap":"result","id":"<id>","ok":false,"error":"<code>"}` with an
  optional advisory `"reason":"<text>"` string when the refusal provides one.
- Oversized response: if the serialized event (whether `Ok(value)` or
  `Err(error)` with a large `"reason"`) exceeds `MAX_EVENT_BYTES` (65,536
  bytes), it is replaced with
  `{"cap":"result","id":"<id>","ok":false,"error":"result_too_large"}`
  (omitting `"reason"`).

Subscription refusal (`id_caps::world_caps::subscription_refused_event`):

- `{"cap":"subscription","spec":"<spec>","ok":false,"error":"<code>"}` with
  an optional advisory `"reason":"<text>"` string (unlike `result_event`,
  `subscription_refused_event` does not apply a `MAX_EVENT_BYTES` fallback).

All 7 stable `CapErrorCode` wire values (never change meaning):

| Variant                        | Wire code          | Meaning                                            |
| ------------------------------ | ------------------ | -------------------------------------------------- |
| `CapErrorCode::Denied`         | `cap_denied`       | The world has not granted the capability           |
| `CapErrorCode::Unknown`        | `unknown_cap`      | The server has no such capability                  |
| `CapErrorCode::BadArgs`        | `bad_args`         | The request's arguments were not acceptable        |
| `CapErrorCode::Failed`         | `failed`           | The provider failed                                |
| `CapErrorCode::ActorDenied`    | `actor_denied`     | The triggering participant lacks scope for it      |
| `CapErrorCode::OutsideCeiling` | `outside_ceiling`  | The server or world capability ceiling excludes it |
| `CapErrorCode::ResultTooLarge` | `result_too_large` | Serialized result event exceeded `MAX_EVENT_BYTES` |

Custom advisory reasons are constructed via `denied_with`, `unknown_with`,
`bad_args_with`, `failed_with`, `actor_denied_with`, and
`outside_ceiling_with` (`result_too_large` has no `*_with` variant).
Standardized advisory `"reason"` constructors on `CapError` (`world_caps.rs`)
plus runtime dispatch (`id-worlds` stale pre-restart refusal):

| Constructor / Origin                                          | Wire `error`      | Advisory `"reason"`            |
| ------------------------------------------------------------- | ----------------- | ------------------------------ |
| `CapError::device_lacks_affordance()`                         | `unknown_cap`     | `device_lacks_affordance`      |
| `CapError::asr_unavailable()`                                 | `failed`          | `asr_unavailable`              |
| `CapError::consent_required()`                                | `cap_denied`      | `consent_required`             |
| `CapError::isolation_boundary_violation()`                    | `cap_denied`      | `isolation_boundary_violation` |
| `CapError::os_permission_denied()`                            | `cap_denied`      | `os_permission_denied`         |
| `CapError::precision_ceiling()`                               | `outside_ceiling` | `precision_ceiling`            |
| `CapError::no_fix()`                                          | `failed`          | `no_fix`                       |
| Stale pre-restart request (`id-worlds` `stale_wants_at_open`) | `actor_denied`    | `restarted`                    |

Provider-specific advisory `"reason"` values emitted via `CapError::bad_args_with` / `CapError::failed_with`:

- `id_caps::http_request` (`http.request`, #21545): `bad_args` reasons `method_not_allowed`, `malformed_args`, `malformed_url`, `body_not_allowed`, `body_too_large`, `too_many_headers`, `header_not_allowed`, `header_value_invalid`, `duplicate_header`; `failed` reason `response_too_large`.
- `id_caps::ws_connect` (`ws.connect`, `ws.send`, `net.connect`, `net.send`, #21547): `bad_args` reasons `malformed_args`, `malformed_url`, `too_many_protocols`, `protocol_invalid`, `duplicate_protocol`, `message_cap_out_of_range`, `idle_timeout_out_of_range`, `port_invalid`, `protocol_not_allowed`, `host_invalid`, `message_too_large`, `one_of_text_or_data`; `failed` reason `protocol_not_offered`.

Additional host-to-guest subscription events (`id_caps::world_caps`):

- `time.tick` delivery: `{"cap":"time.tick","interval":<ms>,"now":<ms>}`
- `loc.watch` reading (`loc_watch_reading_event`):
  `LocationReading::to_json()` with `"cap":"loc.watch"` added:
  `{"cap":"loc.watch","lat":<f64>,"lon":<f64>,"accuracy_m":<f64>,"fix_age_ms":<u64>,"source":"gnss|network|ip|caller_supplied"}`
- `loc.watch` consent revocation (`loc_watch_revocation_event`):
  `{"cap":"loc.watch","event":"revoked","reason":"consent_withdrawn"}`

Decision precedence enforced by `CapLedger::decide_for(cap, actor_permits)`
(`CapLedger::decide(cap)` delegates to `decide_for(cap, true)`; every call
increments `usage` via `saturating_add(1)`, and `set_allowed` drops any name
outside `is_known`, including `"*"`):

1. Unknown capability (`!is_known(cap)`) → `Deny(CapError::unknown())`
   (usage aggregated under `UNKNOWN_CAP_USAGE_KEY = "<unknown>"`).
2. Outside server/world ceiling (`!allowed.contains(cap)`) →
   `Deny(CapError::outside_ceiling())`.
3. Acting participant lacks scope (`!actor_permits`) →
   `Deny(CapError::actor_denied())`.
4. Explicitly granted (`granted.contains(cap)`) or wildcard-granted for a
   non-sensor cap (`granted.contains("*") && !is_sensor_cap(cap)`) → `Allow`.
5. Ungranted sensor cap (`is_sensor_cap(cap)`: `loc.*`, `speech.transcribe`,
   `speech.capture`, `layout.inspect.background`) →
   `Deny(CapError::consent_required())` (neither `*` nor `grant_on_use` ever
   mints a durable sensor grant).
6. `grant_on_use == true` → `AllowAndGrant` (durably inserts `cap` into
   `granted`).
7. Otherwise → `Deny(CapError::denied())`.

## 4. Production Catalog (`PRODUCTION_CATALOG_ENTRIES`: 110 entries)

Total: **97 runtime providers** (`85` Request, `11` Subscription, `1` Event) +
**13 `PlatformModule`s** (`110` production host entries + `2` client providers in
`CLIENT_CATALOG_ENTRIES` = **112** total). Note: the tables below group entries by
`ProviderKind` for readability; in `PRODUCTION_CATALOG_ENTRIES`
(`world_caps/catalog.rs`), the 13 `PlatformModule` entries appear at slice
indices `28..=40` between `speech.synthesize` and `layout.self`.

### 4.1 Runtime providers (97)

| Capability                  | Kind         | Default ceiling   |
| --------------------------- | ------------ | ----------------- |
| `time.now`                  | Request      | Included          |
| `time.tick`                 | Subscription | Included          |
| `random.u64`                | Request      | Included          |
| `players`                   | Subscription | Included          |
| `players.list`              | Request      | Included          |
| `chat.say`                  | Request      | Included          |
| `chat.history`              | Request      | Included          |
| `records.read`              | Request      | Included          |
| `kv.get`                    | Request      | Included          |
| `kv.set`                    | Request      | Included          |
| `kv.delete`                 | Request      | Included          |
| `blob.put`                  | Request      | Included          |
| `blob.get`                  | Request      | Included          |
| `blob.delete`               | Request      | Included          |
| `http.fetch`                | Request      | Excluded          |
| `notify`                    | Request      | Excluded          |
| `schedule.at`               | Request      | Included          |
| `schedule.cancel`           | Request      | Included          |
| `world.info`                | Request      | Included          |
| `device.info`               | Request      | Included          |
| `form.present`              | Request      | Included          |
| `form.result`               | Event        | Included          |
| `form.cancel`               | Request      | Included          |
| `loc.position`              | Request      | Excluded (sensor) |
| `loc.watch`                 | Subscription | Excluded (sensor) |
| `speech.transcribe`         | Request      | Excluded (sensor) |
| `speech.capture`            | Subscription | Excluded (sensor) |
| `speech.synthesize`         | Request      | Included          |
| `layout.self`               | Request      | Included          |
| `embed.slot`                | Request      | Included          |
| `layout.inspect.page`       | Request      | Excluded          |
| `layout.inspect.pages`      | Request      | Excluded          |
| `layout.inspect.background` | Request      | Excluded (sensor) |
| `net.connect`               | Request      | Excluded          |
| `net.send`                  | Request      | Excluded          |
| `net.close`                 | Request      | Excluded          |
| `http.request`              | Request      | Excluded          |
| `ws.connect`                | Request      | Excluded          |
| `ws.send`                   | Request      | Excluded          |
| `ws.close`                  | Request      | Excluded          |
| `exec.python`               | Request      | Excluded          |
| `ipc.call`                  | Request      | Excluded          |
| `ipc.subscribe`             | Subscription | Excluded          |
| `layout.integrate`          | Request      | Excluded          |
| `portal.send`               | Request      | Excluded          |
| `stream.post`               | Request      | Excluded          |
| `clipboard.read`            | Request      | Excluded          |
| `clipboard.write`           | Request      | Excluded          |
| `fs.sandbox.read`           | Request      | Excluded          |
| `fs.sandbox.write`          | Request      | Excluded          |
| `display.framebuffer`       | Request      | Excluded          |
| `input.gamepad`             | Request      | Excluded          |
| `input.keypad`              | Request      | Excluded          |
| `input.pointer`             | Request      | Excluded          |
| `input.keyboard`            | Request      | Excluded          |
| `audio.tone`                | Request      | Excluded          |
| `audio.beep`                | Request      | Excluded          |
| `storage.disk`              | Request      | Excluded          |
| `program.cartridge`         | Request      | Excluded          |
| `timer.delay`               | Request      | Excluded          |
| `timer.sound`               | Request      | Excluded          |
| `netplay.rollback`          | Request      | Excluded          |
| `display.text-stream`       | Request      | Excluded          |
| `display.tile-text`         | Request      | Excluded          |
| `input.controller`          | Request      | Excluded          |
| `input.keyboard-text`       | Request      | Excluded          |
| `program.bundle`            | Request      | Excluded          |
| `program.gba`               | Request      | Excluded          |
| `program.rom`               | Request      | Excluded          |
| `program.story`             | Request      | Excluded          |
| `program.world`             | Request      | Excluded          |
| `step.frame`                | Request      | Excluded          |
| `step.instruction`          | Request      | Excluded          |
| `step.turn`                 | Request      | Excluded          |
| `storage.memory-card`       | Request      | Excluded          |
| `storage.snapshot`          | Request      | Excluded          |
| `storage.sram`              | Request      | Excluded          |
| `audio.pcm`                 | Request      | Excluded          |
| `program.com`               | Request      | Excluded          |
| `program.mz-exe`            | Request      | Excluded          |
| `program.snes`              | Request      | Excluded          |
| `program.genesis`           | Request      | Excluded          |
| `program.psx`               | Request      | Excluded          |
| `program.z64`               | Request      | Excluded          |
| `graph.get`                 | Request      | Excluded          |
| `graph.query`               | Request      | Excluded          |
| `hints.suggest`             | Request      | Excluded          |
| `activity.recent`           | Request      | Excluded          |
| `search.atlas`              | Request      | Excluded          |
| `boards`                    | Subscription | Excluded          |
| `chat`                      | Subscription | Excluded          |
| `feed`                      | Subscription | Excluded          |
| `issues`                    | Subscription | Excluded          |
| `media`                     | Subscription | Excluded          |
| `notes`                     | Subscription | Excluded          |
| `terminal.sandboxed`        | Request      | Included          |
| `terminal.direct`           | Request      | Excluded          |

### 4.2 Platform modules (13)

| Module       | Kind           | Default ceiling |
| ------------ | -------------- | --------------- |
| `AudioOut`   | PlatformModule | Excluded        |
| `Key`        | PlatformModule | Included        |
| `Screen`     | PlatformModule | Included        |
| `RocJson`    | PlatformModule | Included        |
| `RocGrid`    | PlatformModule | Included        |
| `RocCap`     | PlatformModule | Included        |
| `RocText`    | PlatformModule | Included        |
| `Term`       | PlatformModule | Included        |
| `Ui`         | PlatformModule | Included        |
| `Line`       | PlatformModule | Included        |
| `LayoutPure` | PlatformModule | Included        |
| `Qr`         | PlatformModule | Included        |
| `Pdf`        | PlatformModule | Included        |

### 4.3 Client-Side and Feature-Gated Catalog Segments

`CLIENT_CATALOG_ENTRIES` (`pkgs/id/crates/id-caps/src/world_caps/client.rs`)
registers 2 `ProviderSide::Client` request providers under
`CLIENT_PROVIDER_NAMESPACE = "client."` (assembled into `CATALOG_ENTRIES` after
`PRODUCTION_CATALOG_ENTRIES` without altering the legacy host `CATALOG` view).
Both use `RequiredScope::Join` and `DefaultCeiling::Excluded`:

| Capability         | Kind    | Default ceiling | Response bound                              |
| ------------------ | ------- | --------------- | ------------------------------------------- |
| `client.file.read` | Request | Excluded        | `MAX_CLIENT_FILE_READ_BYTES` (`32768`)      |
| `client.notify`    | Request | Excluded        | `MAX_CLIENT_NOTIFY_RESPONSE_BYTES` (`1024`) |

When the Cargo feature `test-provider` is enabled, `EXTRA_CATALOG_ENTRIES`
appends a single test-only manifest after `CLIENT_CATALOG_ENTRIES`.

## 5. Admission locks

An admission lock narrows an existing world capability for one verb in one
domain (world, parcel, or room). The host checks the verb's scope before
checking its lock. A lock cannot grant a scope the caller does not have.

| Verb       | Required world scope |
| ---------- | -------------------- |
| `enter`    | `JOIN`               |
| `use`      | `INPUT`              |
| `speak`    | `CHAT`               |
| `build`    | `BUILDER`            |
| `delegate` | `DELEGATE`           |

### 5.1 Authoring and expression forms

`parse_lock_doc` accepts TOML containing a `[lock]` table with one
`[lock.<verb>]` sub-table per declared verb; unknown top-level TOML tables are
rejected with `lock.parse` (`#[serde(deny_unknown_fields)]`). Each expression
is a single-key object with a kebab-case key:

```toml
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
```

The equivalent JSON encoding of the expression is
`{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}`. This is the
serialized expression shape, not a second input format for `parse_lock_doc`.

| Key                | Operand                                                                                                                                                       |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `all-of`, `any-of` | Array of expressions; an empty `all-of` passes and an empty `any-of` fails.                                                                                   |
| `not`              | A single expression; no descendant may be a `scope` or `lock` atom.                                                                                           |
| `key`, `member`    | 64 hexadecimal characters for an agent key (`facts.agent` or account `facts.keys`) or writer-set ID (`facts.members`), respectively; hex is case-insensitive. |
| `role`, `tag`      | A world-held role or tag name.                                                                                                                                |
| `scope`            | A presented scope: `join`, `chat`, `input`, `delegate`, `history`, `builder`, or `moderator`.                                                                 |
| `lock`             | An object with `domain` and `verb` fields for another lock in the same world.                                                                                 |
| `const`            | Boolean literal.                                                                                                                                              |

| Limit                                             | Maximum |
| ------------------------------------------------- | ------: |
| `MAX_LOCK_DEPTH` (atom depth is 1)                |      12 |
| `MAX_LOCK_NODES` (per expression)                 |     128 |
| `MAX_INDIRECT_HOPS` (per reference path)          |       4 |
| `MAX_NAME_BYTES` (role, tag, or domain name)      |      64 |
| `MAX_LOCK_DOC_BYTES` (TOML input, before parsing) |   16384 |

Note: boolean capability expressions (`cap_expr.rs`, `CAP_EXPR_SCHEMA_VERSION = 1`) use separate structural bounds from `lock_expr`: `MAX_EXPR_DEPTH = 16`, `MAX_EXPR_NODES = 256`, and `MAX_OPTIONAL_CLAUSES = 64`.

New names cannot be empty, have surrounding whitespace, or contain control
characters. Previously persisted names still use length-only validation so
a world with older journal entries can reopen.

### 5.2 Save refusals and evaluation

| Stable refusal code           | Meaning                                              |
| ----------------------------- | ---------------------------------------------------- |
| `lock.parse`                  | Invalid TOML or lock-document schema.                |
| `lock.too_large`              | Authoring document exceeds the byte limit.           |
| `lock.unknown_verb`           | Unknown verb in a `[lock.<verb>]` table.             |
| `lock.too_deep`               | Expression exceeds the nesting limit.                |
| `lock.too_many_nodes`         | Expression exceeds the node count limit.             |
| `lock.bad_name`               | Invalid role, tag, or domain name.                   |
| `lock.bad_key`                | Agent key or writer-set ID is not 64 hex characters. |
| `lock.unknown_scope`          | Unrecognized scope name.                             |
| `lock.negated_presented_fact` | A `not` subtree contains a `scope` or `lock` atom.   |
| `lock.cycle`                  | Saving the lock would introduce a reference cycle.   |
| `lock.too_many_hops`          | Saving the lock would exceed the indirect-hop limit. |

Parsing and expression validation are separate from save-time reference
validation against other locks in the world. A missing reference is legal
to save but evaluates false until the target exists. An indirect branch
also evaluates false if following it would exceed the hop limit. An unknown
role, tag, or writer-set fact evaluates false. These are branch results;
another branch of an `any-of` can still pass. The ban on negating a
`scope` or `lock` subtree prevents the requester's missing scope or a
changing indirect target from becoming an admission rule.

## 6. Native Graph, Cross-App References, Activity & Auto-Hint Capabilities

Any Roc app may opt into authorized cross-app graph inspection, cached
auto-hints, cross-device activity logs, and Atlas Search via capability-gated
`wants.requests`. Every read is filtered by the caller's read-authority policy
(`GraphReadPolicy`) so unauthorized nodes, edges, backlinks, and snippets are
never disclosed.

### 6.1 Implemented native dispatch

| Capability  | Kind    | Host dispatch | Purpose |
| ----------- | ------- | ------------- | ------- |
| `graph.get` | Request | `id-worlds/src/world_native/graph_dispatch.rs` | Fetch an authorized graph node, file descriptor, or bounded edge neighborhood by exact ID/cursor for the admitted release and viewer. Checks `manifest.capability_release.requested` contains `"graph.get"` and verifies `QuerySensitivity::is_public` (or viewer-scoped grant) before delivering `OP_GRAPH_RESULT`. |

### 6.2 Registered read-authority-filtered extension capabilities

All four §6.2 capabilities (plus `graph.get` in §6.1) are registered in
`PRODUCTION_CATALOG_ENTRIES` (`world_caps/catalog.rs`) with
`DefaultCeiling::Excluded`, `PurityLevel::L4GraphContained`, and
`PurityClass::Impure(ImpurityKind::AmbientRead)`. They follow the standard
`wants` request/result envelope
(`{"v":1,"subscribe":[...],"requests":[{"id":"...","cap":"...","args":{...}}]}`),
subject to `MAX_ARGS_BYTES` (`8192`) and `MAX_EVENT_BYTES` (`65536`).
`WorldActor::execute` dispatches them via `dispatch_host_graph_request` when
an optional `graph_services` handle is installed on the actor; hosts without
that handle attached refuse with `unknown_cap` (or return an empty list with
`available: false` for optional indices like Atlas Search when the handle is
present with `atlas: None`).

| Capability        | Request `args` (JSON object) | Success `value` (JSON object) | Bounds & authority rules |
| ----------------- | ---------------------------- | ----------------------------- | ------------------------ |
| `graph.query`     | `{"ir":<GraphQueryIR>,"after"?:<cursor>,"limit"?:<u64>}` | `{"rows":[...],"next_cursor"?:<cursor>,"truncated":<bool>}` | Bounded `GraphQueryIR` / cross-app `JoinQuery` over authorized `FlagshipApp` graphs (`checklist`, `vault`/`obsidian`, `notebook`, `bookmarks`, `issue-board`/`jira`, `workspace-pages`/`notion`). Evaluates strictly under `GraphReadPolicy`. |
| `hints.suggest`   | `{"prefix":<str>,"kind"?:<"issue"\|"page"\|"note"\|"any">,"limit"?:<u64>}` | `{"hints":[{"ref":<str>,"label":<str>,"source":<"cache"\|"activity"\|"atlas"\|"graph"\|"board">,"detail"?:<str>}]}` | Ranked pop-up auto-hint items combining (1) cached accessed objects, (2) cross-device activity logs, (3) Atlas Search, and (4) authorized graph/board entries. Deduplicates by canonical `ref` and enforces read authority per item. |
| `activity.recent` | `{"limit"?:<u64>,"since_ms"?:<u64>,"app"?:<str>}` | `{"events":[{"ts_ms":<u64>,"app":<str>,"ref":<str>,"device"?:<str>,"summary":<str>}]}` | Read-authority-filtered recent cross-device activity entries sourced from server activity mirrors (`GRAPH_HISTORY` / local store). |
| `search.atlas`    | `{"query":<str>,"limit"?:<u64>,"unit"?:<str>}` | `{"hits":[{"ref":<str>,"title":<str>,"snippet":<str>,"source":<str>}],"available":<bool>}` | Queries the Atlas Search index (when available). If no Atlas Search backend is attached, returns `{"hits":[],"available":false}` rather than failing hard. |

### 6.3 Terminal capabilities (`terminal.sandboxed` and `terminal.direct`)

Two host request capabilities are registered in `PRODUCTION_CATALOG_ENTRIES`
(`world_caps/catalog.rs`) for world-integrated terminal access:

| Capability | Default ceiling | Purity | Request `args` | Success `value` (JSON object) |
| --- | --- | --- | --- | --- |
| `terminal.sandboxed` | `Included` | `L4GraphContained` / `Impure(ExternalIo)` | `{}` (empty JSON object or `null`) | `{"mode":"sandboxed","world":<world_id>,"scopes":["commands","view"],"escalation_required":false}` |
| `terminal.direct` | `Excluded` | `UnscopedImpure` / `Impure(CrossAppBridge)` | `{}` (empty JSON object or `null`) | `{"mode":"direct","world":<world_id>,"scopes":["commands","view","chat","forums","notifications","settings","graph"],"granted":true}` |

- **Argument validation**: Both capabilities declare `ArgumentSchema::JsonObject(NO_ARGUMENTS)` under `COMMON_REQUEST_BOUNDS`. Empty (`null`) or JSON object arguments are accepted; any non-object, non-null `args` value is refused with `CapError::bad_args_with("args_must_be_object")`.
- **Explicit non-wildcard grant enforcement for `terminal.direct`**: Because `terminal.direct` exposes cross-surface user controls (`chat`, `forums`, `notifications`, `settings`, `graph`), `WorldActor` enforces **both** ceiling admission (`server_caps` / `ledger.allowed().contains("terminal.direct")`) **and** an explicit non-wildcard grant (`ledger.granted().contains("terminal.direct")`). Neither a wildcard grant (`"*"`) nor `grant_on_use == true` may authorize or silently mint `terminal.direct`; any request lacking an explicit `"terminal.direct"` grant fails closed with `CapError::consent_required()` (`error: "cap_denied"`, `reason: "consent_required"`).

### 6.4 Cross-app reference syntax

Apps emitting graph triples (`subject<TAB>predicate<TAB>json`) or Markdown
bodies use a uniform double-bracket reference syntax:

- `[[issue:KEY]]` — project board issue in `issue-board` (`id.issue-board/v1:issue:<KEY>`, legacy alias `id.jira/v1:`).
- `[[page:ID]]` — workspace page in `workspace-pages` (`id.workspace-pages/v1:page:<ID>`, legacy alias `id.notion/v1:`).
- `[[note:ID]]` — note in `vault` (`id.vault/v1:note:<ID>`, legacy alias `id.obsidian/v1:`).
- `[[app:id]]` — general cross-app reference form resolved through host cache and `app_graph_sync`.

Vault/Zettel notes emit `links_to` triples containing the canonical reference
string (for example `"issue:ID-1"` or `"page:home"`), allowing
`id-store::app_graph_sync::cross_app_vault_issue_join` and
`cross_app_vault_page_join` to join notes with project board issues and
workspace pages under the caller's read policy.

### 6.5 App record subscriptions (`boards`, `chat`, `feed`, `issues`, `media`, `notes`)

Six app-surface subscription providers are registered in `catalog.rs` with
`ProviderKind::Subscription`, `DefaultCeiling::Excluded`,
`RECORD_SUBSCRIBE_BOUNDS` (`ResponseBytes(MAX_EVENT_BYTES)`), and
`PurityLevel::L4GraphContained` / `Impure(AmbientRead)`:

- `boards`, `feed`, `issues`, `media`, `notes` — `RequiredScope::Join`, `class: cap_class::CLASS_WORLD_RECORDS`.
- `chat` — `RequiredScope::ChatRead`, `class: cap_class::CLASS_CHAT_READ`.

## 7. Dynamic Capabilities & Scoped Delegation

### 7.1 No dynamic registration of uncataloged provider names

`id-caps` intentionally **does not** allow registering new capability provider
names at runtime. Uncataloged, wildcard (`"*"`), or dynamically computed names
fail closed across every safety gate:

- `world_caps/purity.rs`: resolves unknown/dynamic names to `PurityClass::Impure(ImpurityKind::Unknown)` and `PurityLevel::UnscopedImpure`.
- `factory_discreetness.rs`: treats dynamic `<unknown>` caps as non-discreet.
- `composition_purity.rs`: forces `grant_on_use = false` for composition and classifies unknown/dynamic names as impure.
- `PROVIDER_REGISTRY.get(name)` / `is_known(name)`: returns `None`/`false` for any name outside the static `PRODUCTION_CATALOG_ENTRIES` + `CLIENT_CATALOG_ENTRIES` catalog.

Static capabilities added in Rust, Roc, or JS/TS must be registered in
`world_caps/catalog.rs` (or `client.rs` for `ProviderSide::Client`) and pass
`python3 -I pkgs/id/scripts/check-static-caps.py`.

### 7.2 Scoped delegation and granting of existing rights

While new provider names cannot be minted dynamically, existing **cataloged**
and **object-level** rights support structured, attenuated delegation:

| Mechanism | Source | Purpose |
| --- | --- | --- |
| `CreationCap` / `CreationGrant` / `CreationLedger` | `pkgs/id/crates/id-caps/src/creation_cap.rs` | Scoped curator rights to create objects/links within a `Namespace` and allowed `ObjectKind`s with quota enforcement, `attenuate()`, and `Provenance`. |
| `AgentDelegation` (`Role`, `RoleBinding`, `Delegation`, `JoinGrant`, `EdgeScopes`) | `pkgs/id/crates/id-caps/src/agent_delegation.rs` | Delegated agent role bindings, time-bounded `Delegation::issue`/`renew`, `verify_join`, and `authorize_edge`. |
| `TaskDelegation` | `pkgs/id/crates/id-caps/src/task_delegation.rs` | Board/task assignment delegation with bounded authority. |
| `WorldScopes::allows_effect` | `pkgs/id/crates/id-caps/src/world_scopes.rs` | Per-actor scope enforcement checked before ledger decisions in `WorldActor::authorize_provider`. |
| `grant_on_use` | `pkgs/id/crates/id-worlds/src/world/mod.rs` & `actor/execution/requests.rs` | Opt-in flag (defaults to `false`). When enabled, mints durable `JournalEntry::CapsGranted` for already-cataloged non-sensor capabilities that are inside the world's ceiling. |


