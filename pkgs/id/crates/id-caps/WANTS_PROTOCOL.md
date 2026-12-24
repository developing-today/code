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
  each spec must be `1..=MAX_NAME_BYTES` bytes.
- `requests` (optional array of objects): at most `MAX_WANTS_ENTRIES` entries.
  - `id`: required string, `1..=MAX_NAME_BYTES` bytes, no control characters,
    unique within `requests`.
  - `cap`: required string, `1..=MAX_NAME_BYTES` bytes.
  - `args`: optional; if present, **must be a JSON object or `null`**
    (numbers, strings, arrays, and booleans are rejected so handlers cannot
    silently widen omitted-field defaults). Serialized `args` must be at most
    `MAX_ARGS_BYTES` bytes.
- At most `MAX_TICK_INTERVALS` distinct `time.tick` subscriptions per document.
- At most `MAX_LOC_WATCHES` concurrent `loc.watch` subscriptions per document,
  each enforcing `MIN_LOC_WATCH_INTERVAL_MS`.

## 2. Enforced Limits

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

## 4. Production Catalog (`PRODUCTION_CATALOG_ENTRIES`: 63 entries)

Total: **50 runtime providers** (requests, subscriptions, events) +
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

`CLIENT_CATALOG_ENTRIES` additionally registers client-side entries (assembled
into `CATALOG_ENTRIES` after `PRODUCTION_CATALOG_ENTRIES` without altering the
legacy host catalog view): `client.file.read` and `client.notify`.
