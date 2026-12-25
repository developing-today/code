# Capability `wants` Protocol (Implemented Contract)

Canonical reference for the implemented guest-to-host capability declaration
(`wants`) and event protocol in `pkgs/id/crates/id-caps/src/world_caps.rs` and
`pkgs/id/crates/id-caps/src/world_caps/catalog.rs`.

> Note on `ABI.md` alignment: `pkgs/id/examples/roc-world/ABI.md` (outside
> `id-caps`) is now aligned with this contract on the nine `platform.roc`
> modules, `MAX_LOC_WATCHES = 4`, duplicate-key rejection, the `args`
> object-or-null rule, and the optional advisory `"reason"` field on refusal
> events. This document remains the canonical full provider catalog.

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

- `v` (optional integer): if present, must equal `WANTS_VERSION = 1`.
- Duplicate JSON keys anywhere in the document are **rejected** at parse time
  (`id_core::json_unique::parse_json_without_duplicate_keys`), preventing
  last-wins collapsing of `v`, `subscribe`, `requests`, or request `args`.
- Top-level value must be a JSON object.
- `subscribe` (optional array of strings): at most `MAX_WANTS_ENTRIES` entries;
  each spec must be `1..=MAX_NAME_BYTES` bytes. Entries are parsed via
  `Subscription::parse` and deduplicated into a `BTreeSet<Subscription>`:
  - `"players"` → `Subscription::Players`
  - `"time.tick:<ms>"` with `ms: u64` and `ms > 0` → `Subscription::Tick(ms)`
    (zero or non-numeric intervals parse as `Subscription::Unknown`; valid
    intervals below the world's `min_tick_ms` floor are refused at runtime by
    `apply_subscriptions` with `bad_args` rather than failing `parse_wants`).
  - `"loc.watch"` (canonicalized to `MIN_LOC_WATCH_INTERVAL_MS = 5000`) or
    `"loc.watch:<ms>"` with `ms >= MIN_LOC_WATCH_INTERVAL_MS` →
    `Subscription::LocWatch(ms)`. A `loc.watch*` spec that fails
    `parse_loc_watch_interval_ms` (sub-floor interval, non-numeric interval, or
    foreign suffix) does not fail `parse_wants`; it parses as
    `Subscription::Unknown(spec)` and is refused once per spec at runtime by
    `id-worlds` (`apply_subscriptions`) with `error: "bad_args"`.
  - Any other string parses as `Subscription::Unknown(spec)` (with
    `sub.cap() == spec`).
  each spec must be `1..=MAX_NAME_BYTES` bytes.
- `requests` (optional array of objects): at most `MAX_WANTS_ENTRIES` entries.
  - `id`: required string, `1..=MAX_NAME_BYTES` bytes, no control characters,
    unique within `requests`.
  - `cap`: required string, `1..=MAX_NAME_BYTES` bytes.
  - `args`: optional; if present, **must be a JSON object or `null`**
    (numbers, strings, arrays, and booleans are rejected so handlers cannot
    silently widen omitted-field defaults). Serialized `args` must be at most
    `MAX_ARGS_BYTES` bytes.
- `subscribe` entries are parsed via `Subscription::parse` and deduplicated
  into a `BTreeSet<Subscription>` before interval-count limits are checked:
  - `"players"` parses as `Subscription::Players`.
  - `"time.tick:<ms>"` (`ms > 0`) parses as `Subscription::Tick(ms)`; at most
    `MAX_TICK_INTERVALS` distinct `time.tick` intervals are allowed per
    document. Intervals below the world's `min_tick_ms` floor are refused at
    subscription-application time (`subscription_refused_event` with
    `bad_args`), not rejected by `parse_wants`.
  - `"loc.watch"` (defaulting to `MIN_LOC_WATCH_INTERVAL_MS = 5000`) and
    `"loc.watch:<ms>"` (`ms >= MIN_LOC_WATCH_INTERVAL_MS`) parse as
    `Subscription::LocWatch(ms)`; at most `MAX_LOC_WATCHES` distinct
    `loc.watch` subscriptions are allowed per document. A `loc.watch` spec
    with a non-numeric interval, foreign shape, or interval below
    `MIN_LOC_WATCH_INTERVAL_MS` parses as `Subscription::Unknown(spec)` and is
    refused once per spec at subscription-application time with
    `subscription_refused_event` (`bad_args`).
  - Any other non-empty spec up to `MAX_NAME_BYTES` parses as
    `Subscription::Unknown(spec)` and is decided by `CapLedger::decide`.
- At most `MAX_TICK_INTERVALS` distinct `Subscription::Tick` intervals per
  document (enforced at parse time after deduplication).
- At most `MAX_LOC_WATCHES` distinct `Subscription::LocWatch` intervals per
  document (enforced at parse time after deduplication; each valid
  `Subscription::LocWatch` interval is at least `MIN_LOC_WATCH_INTERVAL_MS`).
- At most `MAX_TICK_INTERVALS` distinct `time.tick` subscriptions per document.
- At most `MAX_LOC_WATCHES` concurrent `loc.watch` subscriptions per document,
  each enforcing `MIN_LOC_WATCH_INTERVAL_MS`.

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

### 2.1 Per-Capability Enforced Limits (`world_caps`)

Defined in `pkgs/id/crates/id-caps/src/world_caps.rs` for individual world
capabilities:

| Constant | Value | Meaning |
| --- | ---: | --- |
| `MAX_CHAT_HISTORY_LINES` | `64` | Maximum lines returned by one `chat.history` request |
| `MAX_PENDING_SCHEDULES` | `64` | Maximum pending schedules held by one world at once |
| `MAX_SCHEDULE_ID_BYTES` | `64` | Maximum `schedule` id length in bytes (printable ASCII) |
| `MAX_SCHEDULE_HORIZON_DAYS` | `30` | Maximum schedule horizon past host clock (days) |
| `MAX_SCHEDULE_HORIZON_MS` | `2592000000` | Maximum schedule horizon past host clock (`30` days in ms) |
| `MAX_SCHEDULE_FIRES_PER_WAKEUP` | `64` | Maximum due schedules delivered in a single wakeup |
| `MAX_SCHEDULE_RECURRENCES` | `1024` | Maximum fires permitted for one recurring schedule |
| `MAX_KV_KEY_BYTES` | `256` | Maximum `kv` key length in bytes (printable ASCII) |
| `MAX_KV_VALUE_BYTES` | `8192` | Maximum serialized `kv` value size in bytes (8 KiB) |
| `MAX_KV_ENTRIES` | `1024` | Maximum entries in one world's `kv` store |
| `MAX_KV_TOTAL_BYTES` | `65536` | Maximum total `kv` store size per world in bytes (64 KiB) |
| `MAX_BLOB_ID_BYTES` | `64` | Blob id length in bytes (32-byte `iroh-blobs` hash as lowercase hex) |
| `MAX_BLOB_BYTES` | `4096` | Maximum single blob content size in bytes (4 KiB) |
| `MAX_BLOB_ENCODED_BYTES` | `5464` | Maximum base64-encoded blob length in characters (`blob.get` cap) |
| `MAX_BLOBS` | `256` | Maximum blobs held by one world at once |
| `MAX_BLOB_TOTAL_BYTES` | `262144` | Maximum total blob content per world in bytes (256 KiB) |
| `MAX_HTTP_FETCH_URL_BYTES` | `2048` | Maximum `http.fetch` URL length in bytes |
| `MAX_HTTP_FETCH_RESPONSE_BYTES` | `32768` | Maximum `http.fetch` response body size in bytes (32 KiB) |
| `MAX_HTTP_FETCH_REDIRECTS` | `3` | Maximum redirect hops followed by one `http.fetch` |
| `MAX_HTTP_FETCH_TIMEOUT_MS` | `10000` | Total time budget across all hops for one `http.fetch` (ms) |
| `MAX_HTTP_FETCH_BURST` | `10` | Maximum `http.fetch` attempts per world per rate window |
| `HTTP_FETCH_RATE_WINDOW_MS` | `60000` | `http.fetch` rate-limit window duration (ms) |
| `MAX_NOTIFY_BURST` | `5` | Maximum `notify` attempts per world per rate window |
| `NOTIFY_RATE_WINDOW_MS` | `60000` | `notify` rate-limit window duration (ms) |
| `MAX_RECORDS_PAGE_BYTES` | `786432` | Maximum records page size over session protocol / host view (768 KiB) |
| `MAX_SELECTED_RECORDS` | `64` | Maximum record IDs named in one `selected_records` request |
| `MAX_SELECTED_RECORD_ID_BYTES` | `256` | Maximum UTF-8 record ID length in bytes for `selected_records` |
| `RESULT_EVENT_ENVELOPE_BYTES` | `1024` | Bytes of `MAX_EVENT_BYTES` reserved for the `records.read` result envelope |
| `MAX_RECORDS_RESULT_PAGE_BYTES` | `64512` | Maximum `records.read` cap result page bytes (`MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES`) |

## 3. Response Events and Error Codes

Request result (`id_caps::world_caps::result_event`):

- Success: `{"cap":"result","id":"<id>","ok":true,"value":<json>}`
- Failure: `{"cap":"result","id":"<id>","ok":false,"error":"<code>"}` with an
  optional advisory `"reason":"<text>"` string when the refusal provides one.
- Oversized response: if the serialized event exceeds `MAX_EVENT_BYTES`
  (65,536 bytes), it is replaced with
  `{"cap":"result","id":"<id>","ok":false,"error":"result_too_large"}`.

Subscription refusal (`id_caps::world_caps::subscription_refused_event`):

- `{"cap":"subscription","spec":"<spec>","ok":false,"error":"<code>"}` with
  an optional advisory `"reason":"<text>"` string.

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
Standardized advisory `"reason"` constructors on `CapError` (plus the world
actor's stale-intent refusal):
| Constructor / Origin | Wire `error` | Advisory `reason` |
| `CapError::device_lacks_affordance()` | `unknown_cap` | `device_lacks_affordance` |
| `CapError::asr_unavailable()` | `failed` | `asr_unavailable` |
| `CapError::consent_required()` | `cap_denied` | `consent_required` |
| `CapError::isolation_boundary_violation()` | `cap_denied` | `isolation_boundary_violation` |
| `CapError::os_permission_denied()` | `cap_denied` | `os_permission_denied` |
| `CapError::precision_ceiling()` | `outside_ceiling` | `precision_ceiling` |
| `CapError::no_fix()` | `failed` | `no_fix` |
| Stale pre-restart request (`id-worlds` actor) | `actor_denied` | `restarted` |
Additional host-to-guest subscription events:
- `time.tick` delivery: `{"cap":"time.tick","interval":<ms>,"now":<ms>}`
- `loc.watch` reading (`id_caps::world_caps::loc_watch_reading_event`):
  `LocationReading::to_json()` with `"cap":"loc.watch"` added.
- `loc.watch` consent revocation (`id_caps::world_caps::loc_watch_revocation_event`):
Decision precedence enforced by `CapLedger::decide_for(cap, actor_permits)`:
1. Unknown capability (`!is_known(cap)`) -> `Deny(CapError::unknown())`
   (usage aggregated under `UNKNOWN_CAP_USAGE_KEY = "<unknown>"`).
2. Outside server/world ceiling (`!allowed.contains(cap)`) ->
   `Deny(CapError::outside_ceiling())`.
3. Acting participant lacks scope (`!actor_permits`) ->
   `Deny(CapError::actor_denied())`.
4. Explicitly granted (`granted.contains(cap)`) or wildcard-granted for a
   non-sensor cap (`granted.contains("*") && !is_sensor_cap(cap)`) -> `Allow`.
5. Ungranted sensor cap (`is_sensor_cap(cap)`: `loc.*`, `speech.transcribe`,
   `speech.capture`, `layout.inspect.background`) ->
   `Deny(CapError::consent_required())` (neither `*` nor `grant_on_use` ever
   mints a durable sensor grant).
6. `grant_on_use == true` -> `AllowAndGrant` (inserts `cap` into `granted`).
7. Otherwise -> `Deny(CapError::denied())`.

## 4. Production Catalog (`PRODUCTION_CATALOG_ENTRIES`: 63 entries)

Total: **50 runtime providers** (requests, subscriptions, events) +
**13 `PlatformModule`s**. Note: the tables below group entries by
`ProviderKind` for readability; in `PRODUCTION_CATALOG_ENTRIES`
(`world_caps/catalog.rs`), the 13 `PlatformModule` entries appear at slice
indices `28..=40` between `speech.synthesize` and `layout.self`.
**13 `PlatformModule`s**.

### 4.1 Runtime providers (50)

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

### 4.3 Client-side catalog segment

`CLIENT_CATALOG_ENTRIES` (`world_caps/client.rs`) registers 2 `ProviderSide::Client`
request providers under `CLIENT_PROVIDER_NAMESPACE = "client."` (assembled into
`CATALOG_ENTRIES` after `PRODUCTION_CATALOG_ENTRIES` without altering the legacy
host `CATALOG` view), both with `DefaultCeiling::Excluded`:
- `client.file.read` (`Request`, `DefaultCeiling::Excluded`, `ProviderSide::Client`)
- `client.notify` (`Request`, `DefaultCeiling::Excluded`, `ProviderSide::Client`)
When the Cargo feature `test-provider` is enabled, `EXTRA_CATALOG_ENTRIES`
appends a single test-only manifest after `CLIENT_CATALOG_ENTRIES`.
### 4.3 Client-side and feature-gated catalog segments
`CLIENT_CATALOG_ENTRIES` (`pkgs/id/crates/id-caps/src/world_caps/client.rs`)
registers client-side providers assembled into `CATALOG_ENTRIES` after
`PRODUCTION_CATALOG_ENTRIES` without altering the legacy host `CATALOG` view.
All entries use `ProviderSide::Client` (`CLIENT_PROVIDER_NAMESPACE = "client."`),
`RequiredScope::Join`, and `DefaultCeiling::Excluded`:
| Capability | Kind | Default ceiling | Response bound |
| --- | --- | --- | ---: |
| `client.file.read` | Request | Excluded | `MAX_CLIENT_FILE_READ_BYTES` (`32768`) |
| `client.notify` | Request | Excluded | `MAX_CLIENT_NOTIFY_RESPONSE_BYTES` (`1024`) |
### 4.3 Client-side catalog segment (`CLIENT_CATALOG_ENTRIES`: 2 entries)
Canonical advisory `"reason"` strings defined in `CapError` (`world_caps.rs`)
and runtime dispatch (`id-worlds`):
| Advisory `"reason"` | Paired wire `error` | Constructor / source |
| --- | --- | --- |
| `device_lacks_affordance` | `unknown_cap` | `CapError::device_lacks_affordance()` |
| `asr_unavailable` | `failed` | `CapError::asr_unavailable()` |
| `consent_required` | `cap_denied` | `CapError::consent_required()` |
| `isolation_boundary_violation` | `cap_denied` | `CapError::isolation_boundary_violation()` |
| `os_permission_denied` | `cap_denied` | `CapError::os_permission_denied()` |
| `precision_ceiling` | `outside_ceiling` | `CapError::precision_ceiling()` |
| `no_fix` | `failed` | `CapError::no_fix()` |
| `restarted` | `actor_denied` | `id-worlds` (`stale_wants_at_open` pre-restart request refusal) |
`CapLedger::decide_for` evaluation precedence:
1. Unknown capability (`!is_known(cap)`) → `Deny(unknown_cap)` (counted under
   `UNKNOWN_CAP_USAGE_KEY`).
2. Outside ceiling (`!allowed.contains(cap)`) → `Deny(outside_ceiling)`.
3. Actor lacks scope (`!actor_permits`) → `Deny(actor_denied)`.
4. Granted (`granted.contains(cap)` or `granted.contains("*")` for non-sensor
   capabilities) → `Allow`.
5. Sensor capability (`is_sensor_cap(cap)`: `loc.*`, `speech.transcribe`,
   `speech.capture`, `layout.inspect.background`) without explicit grant →
   `Deny(cap_denied, reason: "consent_required")` (neither `*` nor
   `grant_on_use` reaches sensor capabilities).
6. Otherwise, if `grant_on_use` is enabled → `AllowAndGrant` (durably adds
   `cap` to `granted`); else `Deny(cap_denied)`.
Location watch lifecycle events (`id_caps::world_caps`):
- Reading delivery (`loc_watch_reading_event`):
  `{"cap":"loc.watch","lat":<f64>,"lon":<f64>,"accuracy_m":<f64>,"fix_age_ms":<u64>,"source":"gnss|network|ip|caller_supplied"}`
- Consent revocation (`loc_watch_revocation_event`):
  `{"cap":"loc.watch","event":"revoked","reason":"consent_withdrawn"}`
`CLIENT_CATALOG_ENTRIES` additionally registers client-side entries (assembled
into `CATALOG_ENTRIES` after `PRODUCTION_CATALOG_ENTRIES` without altering the
legacy host catalog view): `client.file.read` and `client.notify`.
| `DEVICE_MANIFEST_VERSION` | `1` | Manifest version spoken by `device.info` (`manifest.v`) |
### 2.2 Provider-Specific Limits (`id_caps::world_caps` and `world_caps::client`)
| Provider family | Constant | Value | Meaning |
| --- | --- | ---: | --- |
| `chat.history` | `MAX_CHAT_HISTORY_LINES` | `64` | Maximum chat lines returned by one `chat.history` request |
| `schedule.*` | `MAX_PENDING_SCHEDULES` | `64` | Maximum pending schedules per world |
| `schedule.*` | `MAX_SCHEDULE_ID_BYTES` | `64` | Maximum schedule id length (printable ASCII `0x20..=0x7e`) |
| `schedule.*` | `MAX_SCHEDULE_HORIZON_DAYS` | `30` | Maximum schedule horizon past host clock (days) |
| `schedule.*` | `MAX_SCHEDULE_HORIZON_MS` | `2592000000` | Maximum schedule horizon / recurrence interval (ms) |
| `schedule.*` | `MAX_SCHEDULE_FIRES_PER_WAKEUP` | `64` | Maximum due schedules delivered per wakeup |
| `schedule.*` | `MAX_SCHEDULE_RECURRENCES` | `1024` | Maximum finite fire count for a recurring `schedule.at` (`2..=1024`) |
| `kv.*` | `MAX_KV_KEY_BYTES` | `256` | Maximum `kv` key length (printable ASCII `0x20..=0x7e`) |
| `kv.*` | `MAX_KV_VALUE_BYTES` | `8192` | Maximum serialized `kv` value size (8 KiB) |
| `kv.*` | `MAX_KV_ENTRIES` | `1024` | Maximum `kv` entries per world |
| `kv.*` | `MAX_KV_TOTAL_BYTES` | `65536` | Maximum total `kv` bytes (keys + serialized values) per world (64 KiB) |
| `blob.*` | `MAX_BLOB_ID_BYTES` | `64` | Canonical lowercase-hex blob hash length (32-byte BLAKE3/iroh hash) |
| `blob.*` | `MAX_BLOB_BYTES` | `4096` | Maximum single blob content size (4 KiB) |
| `blob.*` | `MAX_BLOB_ENCODED_BYTES` | `5464` | Maximum base64-encoded blob length in `blob.get` results |
| `blob.*` | `MAX_BLOBS` | `256` | Maximum blobs stored per world |
| `blob.*` | `MAX_BLOB_TOTAL_BYTES` | `262144` | Maximum total blob content per world (256 KiB) |
| `http.fetch` | `MAX_HTTP_FETCH_URL_BYTES` | `2048` | Maximum `http.fetch` URL length (bytes) |
| `http.fetch` | `MAX_HTTP_FETCH_RESPONSE_BYTES` | `32768` | Maximum `http.fetch` response body size (32 KiB) |
| `http.fetch` | `MAX_HTTP_FETCH_REDIRECTS` | `3` | Maximum redirect hops followed per `http.fetch` |
| `http.fetch` | `MAX_HTTP_FETCH_TIMEOUT_MS` | `10000` | Total time budget across all hops for one `http.fetch` (ms) |
| `http.fetch` | `MAX_HTTP_FETCH_BURST` | `10` | Maximum `http.fetch` attempts per rate window |
| `http.fetch` | `HTTP_FETCH_RATE_WINDOW_MS` | `60000` | `http.fetch` rate window (ms) |
| `notify` | `MAX_NOTIFY_BURST` | `5` | Maximum `notify` attempts per rate window |
| `notify` | `NOTIFY_RATE_WINDOW_MS` | `60000` | `notify` rate window (ms) |
| `records.read` | `RESULT_EVENT_ENVELOPE_BYTES` | `1024` | Envelope bytes reserved from `MAX_EVENT_BYTES` for `records.read` results |
| `records.read` | `MAX_RECORDS_RESULT_PAGE_BYTES` | `64512` | Maximum `records.read` result page size (`MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES`) |
| Session records | `MAX_RECORDS_PAGE_BYTES` | `786432` | Maximum session-protocol records page size (768 KiB; not delivered via `result_event`) |
| Session records | `MAX_SELECTED_RECORDS` | `64` | Maximum record IDs in one `selected_records` request |
| Session records | `MAX_SELECTED_RECORD_ID_BYTES` | `256` | Maximum UTF-8 record ID length in `selected_records` |
| `client.file.read` | `MAX_CLIENT_FILE_READ_BYTES` | `32768` | Maximum single client file read response size (32 KiB) |
| `client.notify` | `MAX_CLIENT_NOTIFY_RESPONSE_BYTES` | `1024` | Maximum `client.notify` acknowledgment response size (bytes) |
Additional protocol constants:
- `UNKNOWN_CAP_USAGE_KEY = "<unknown>"`: shared usage bucket in `CapLedger`
  so guest-controlled unknown capability names cannot grow usage maps without
  bound.
- `CLIENT_PROVIDER_NAMESPACE = "client."`: reserved prefix for
  `ProviderSide::Client` providers.
### 2.1 Provider-Specific Enforced Limits
Additional `pub const` limits enforced by `id_caps::world_caps` (and
`world_caps::client`) across individual capability providers:
| Constant | Value | Provider / Scope |
| --- | ---: | --- |
| `MAX_CHAT_HISTORY_LINES` | `64` | Maximum lines returned by one `chat.history` request |
| `MAX_PENDING_SCHEDULES` | `64` | Maximum pending schedules per world |
| `MAX_SCHEDULE_ID_BYTES` | `64` | Maximum `schedule.*` id length (printable ASCII bytes) |
| `MAX_SCHEDULE_HORIZON_DAYS` | `30` | Maximum `schedule.at` horizon past host clock (days) |
| `MAX_SCHEDULE_HORIZON_MS` | `2592000000` | Maximum `schedule.at` horizon in milliseconds (`30 * 86_400_000`) |
| `MAX_SCHEDULE_FIRES_PER_WAKEUP` | `64` | Maximum due schedules delivered per actor wakeup |
| `MAX_SCHEDULE_RECURRENCES` | `1024` | Maximum finite fire count for a recurring `schedule.at` |
| `MAX_KV_KEY_BYTES` | `256` | Maximum `kv.*` key length (printable ASCII bytes) |
| `MAX_KV_VALUE_BYTES` | `8192` | Maximum serialized `kv.*` value size (8 KiB) |
| `MAX_KV_ENTRIES` | `1024` | Maximum `kv` store entries per world |
| `MAX_KV_TOTAL_BYTES` | `65536` | Maximum total `kv` key + serialized value bytes per world (64 KiB) |
| `MAX_BLOB_ID_BYTES` | `64` | Length of a lowercase-hex `blob.*` hash identifier (bytes) |
| `MAX_BLOB_BYTES` | `4096` | Maximum decoded `blob.put` content size (4 KiB) |
| `MAX_BLOB_ENCODED_BYTES` | `5464` | Maximum base64-encoded `blob.get` payload size (`4 * ((4096 + 2) / 3)`) |
| `MAX_BLOBS` | `256` | Maximum stored blobs per world |
| `MAX_BLOB_TOTAL_BYTES` | `262144` | Maximum total decoded blob bytes per world (256 KiB) |
| `MAX_HTTP_FETCH_URL_BYTES` | `2048` | Maximum `http.fetch` URL length (bytes) |
| `MAX_HTTP_FETCH_RESPONSE_BYTES` | `32768` | Maximum `http.fetch` response body size (32 KiB) |
| `MAX_HTTP_FETCH_REDIRECTS` | `3` | Maximum redirect hops followed per `http.fetch` |
| `MAX_HTTP_FETCH_TIMEOUT_MS` | `10000` | Total time budget per `http.fetch` across all hops (ms) |
| `MAX_HTTP_FETCH_BURST` | `10` | Maximum `http.fetch` attempts per world per rate window |
| `HTTP_FETCH_RATE_WINDOW_MS` | `60000` | `http.fetch` rate-limit window (ms) |
| `MAX_NOTIFY_BURST` | `5` | Maximum `notify` attempts per world per rate window |
| `NOTIFY_RATE_WINDOW_MS` | `60000` | `notify` rate-limit window (ms) |
| `MAX_RECORDS_PAGE_BYTES` | `786432` | Maximum session/host records page size (768 KiB) |
| `MAX_SELECTED_RECORDS` | `64` | Maximum record IDs named in one `selected_records` request |
| `MAX_SELECTED_RECORD_ID_BYTES` | `256` | Maximum UTF-8 record ID length in `selected_records` (bytes) |
| `RESULT_EVENT_ENVELOPE_BYTES` | `1024` | Envelope bytes reserved from `MAX_EVENT_BYTES` for `records.read` |
| `MAX_RECORDS_RESULT_PAGE_BYTES` | `64512` | Maximum `records.read` result page (`MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES`) |
| `DEVICE_MANIFEST_VERSION` | `1` | Supported `device.info` manifest version |
| `MAX_CLIENT_FILE_READ_BYTES` | `32768` | Maximum single `client.file.read` response size (32 KiB) |
| `MAX_CLIENT_NOTIFY_RESPONSE_BYTES` | `1024` | Maximum `client.notify` acknowledgment response size (1 KiB) |
Note: the world actor (`id-worlds`) also bounds its in-memory
`handled_requests` deduplication set at `4096` entries; when exceeded, ids not
present in the current `wants.requests` document are evicted (at-least-once
semantics).
