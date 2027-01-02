# Plaza guest ABI — version 1

This document specifies the byte-level boundary between an `id` world host and
a Roc world compiled for Wasm32. Version 1 is the interface implemented by
[`host/src/host.zig`](host/src/host.zig), [`platform.roc`](platform.roc) (its
capability-free `wasm32`-only sibling [`platform-pure.roc`](platform-pure.roc),
and the `#5957` negative-test fixture [`platform-no-caps.roc`](platform-no-caps.roc)
which implements the v1 ABI without `RocCap`, `Term`, `Ui`, or `Line`),
and the import-free guest runner in [`../../crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
The Roc platform's module-level functions are described in the
[world-platform README](README.md).

`plaza_abi_version() -> i32` returns `1` for this specification. A semantic
change to an existing export or to its wire contract needs an explicit ABI
version decision; adding optional exports does not change the meaning of the
existing ones. The runner treats modules without this getter as legacy v1.
When present, the export must be a function with exactly `() -> i32` and
return `1`; any other value (including `2`), a non-function export, a wrong
signature, a trap, or fuel exhaustion rejects instantiation before
`plaza_init` runs. This is v1 admission checking, not binary ABI v2 support.

The named guest/library profile has two optional startup getters:
`plaza_compiler_dialect_version() -> i32` returns `1` for `roc-v1`, and
`plaza_state_codec_version() -> i32` returns `1` for `utf8-text-v1` (the
UTF-8 text written by `plaza_snapshot` and read by `plaza_restore`). New Roc
platform builds export both. A legacy guest may omit both; exporting only one,
using a non-function or wrong-signature export, trapping, exhausting startup
fuel, or returning an unsupported value rejects instantiation before
`plaza_init`. The host checks these getters after the ABI version and before
initialization, using the same startup fuel budget.

The getter runs once after the Wasm start function and before `plaza_init`.
Start, negotiation, and init share one startup fuel budget without refills;
their combined fuel is reported in the init call metrics. A Wasm start
function necessarily runs during instantiation, before the host can call the
getter. Guests should keep the getter independent of model initialization.
See the [negotiation design record](../../../../doc/2026-12-11T15-33-00Z_design_roc_abi_negotiation/2026-12-11T15-33-00Z_design_roc_abi_negotiation.md).

## Guest/library profile

The pinned guest/library profile (IDEA-0010, #22064) names, alongside
this ABI version, the compiler dialect and the state codec a guest was
built for: dialect `roc-v1` (Roc source compiled for this platform) and
state codec `utf8-text-v1` (snapshot bytes are UTF-8 text, as the
`plaza_snapshot` contract below states). A program bundle may state the
profile in its signed manifest (`program_bundle::GuestProfile`); a
stated profile that differs from the pin is refused at install, before
execution or replay, and a bundle that states no profile is a legacy
bundle, admitted under the same legacy rule as a guest without the
version getter.

## Native worker startup profile

The `x64musl` native worker uses the same pinned profile before it initializes
the linked Roc app. Before `OP_INIT`, the host sends opcode `10`
(`OP_STARTUP_PROFILE`) with an empty payload. A current worker replies with
three consecutive big-endian `u32` values: Plaza ABI version, compiler-dialect
version, and state-codec version. The host compares them with its pinned
`program_bundle` profile and refuses a mismatch before init, update, or
restore; the diagnostic names the field and expected and actual values.

Workers built before opcode 10 return the ordinary empty unsupported response.
The host drops that probe process, starts a fresh worker, and continues using
the established legacy protocol without claiming that the profile was
verified. A success reply with a malformed profile or any version mismatch is
an error, not a legacy fallback. This optional query does not change Plaza ABI
v1 or require raw cartridge source changes.

## Optional native host extensions

Native opcode `11` (`OP_HOST_EXTENSION`) is an optional capability-negotiated
extension. Before `OP_INIT`, the host sends a one-byte kind `0` capability
query. A supporting worker replies with `[protocol_version: u8, kind_mask: u8]`;
version `1` and mask bits `0..=2` advertise kinds `1..=3`. The current kinds
are `1` AutoHints, `2` transclusion, and `3` read-only cartridge metadata.

After init, a host sends `[kind: u8][opaque payload]` for an advertised kind.
The current transport handler returns that payload unchanged; it adds no
filesystem or network access to the worker. Request and reply frames remain
bounded by `MAX_FRAME_BYTES`. Unknown kinds, malformed capability requests,
and unsupported calls receive an empty unsupported reply without terminating
a supporting worker.

Workers that support startup profiles but predate opcode `11` return the
ordinary empty unsupported response to the capability probe. The host drops
that probe process, starts a fresh worker, and continues under ABI v1 with no
host extensions. Workers predating opcode `10` keep the existing restart-and-
legacy path. No extension call is sent to either legacy worker, so optional
support does not poison opcodes `1..=9` or require raw cartridge changes.

## Viewer projection contract (pre-v2)

`id_worlds::program_bundle::Viewer` defines the tagged JSON value reserved for
future viewer-scoped projection calls:

```json
{"kind":"seat","pid":7}
{"kind":"role","pid":7,"role":"dealer"}
{"kind":"spectator"}
{"kind":"public_archive"}
```

The variants are distinct: a public archive is not a live spectator, and role
identity includes both the participant id and the case-sensitive role string.
Unknown fields and variants are rejected. This value only selects a projection;
it does not prove who the viewer is. A host must select it from authenticated
session state. ABI v1 has no viewer-scoped projection exports, and defining this
wire value does not enable or negotiate ABI v2.

## Module and value conventions

- The guest is an import-free Wasm32 module. It exports its linear memory as
  `memory`; the runner provides no WASI, filesystem, network, clock, or random
  imports. Each world has a persistent instance and its model pointer remains
  in that instance's linear memory.
- The default Roc Wasm32 linker may additionally expose three stack globals
  together. `__stack_pointer` is a mutable `i32`. Both `__stack_low` and
  `__stack_high` are immutable `i32` values. The host validates their types
  and ignores their values. A partial set or a function under one of these
  names is invalid. Older guests may omit all three.
- Wasm `i32` values carry pointers, byte lengths, and participant IDs; Wasm
  `i64` values carry seeds and dimensions. In the Roc/Zig source these are
  represented as `usize` or `u64`. Pointers are byte offsets into this
  instance's memory, not host addresses.
- Strings and event/snapshot payloads are UTF-8 byte sequences. Lengths are
  byte counts, not character counts. Pointer/length ranges must be valid in
  the exported memory. The runner bounds-checks copied output and enforces its
  configured message and memory limits.
- A model pointer is opaque to the host. `init`, `update`, and `restore`
  produce the model pointer used by later calls; projection calls must not
  consume or replace it.
- Unless noted otherwise, optional exports may be absent. `memory`,
  `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, and
  `plaza_out_len` are required. `plaza_snapshot` and `plaza_restore` must either
  both be present or both be absent. The diagnostic getters are independently
  optional in the runner, but the Roc host exports them as a pair.

## Exports

Signatures below are Wasm signatures; `i32` pointers and lengths refer to the
guest's linear memory.

| Export                           | Signature                                                                 | Contract                                                                                                                                                                                                                |
| -------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `plaza_abi_version`              | `() -> i32`                                                               | Returns `1` for this ABI specification. New v1 host builds export it; older guest modules may omit it.                                                                                                                  |
| `plaza_compiler_dialect_version` | `() -> i32`                                                               | Optional paired profile getter. Returns `1` for `roc-v1`; legacy modules may omit both profile getters.                                                                                                                 |
| `plaza_state_codec_version`      | `() -> i32`                                                               | Optional paired profile getter. Returns `1` for `utf8-text-v1`, the snapshot/restore codec; legacy modules may omit both profile getters.                                                                               |
| `plaza_alloc`                    | `(i32 byte_len) -> i32 ptr`                                               | Allocates guest-owned memory for host-provided input bytes. The host writes the input before calling the guest operation and releases the allocation with `plaza_free`.                                                 |
| `plaza_free`                     | `(i32 ptr, i32 allocation_len) -> ()`                                     | Releases a matching allocation made by `plaza_alloc`. The length is the allocation length; for an empty logical input the runner allocates and later frees one byte while passing logical length zero to the operation. |
| `plaza_init`                     | `(i64 seed) -> i32 model`                                                 | Creates the initial model from the host-provided `u64` seed. Called once for a newly instantiated world.                                                                                                                |
| `plaza_update`                   | `(i32 model, i32 participant, i32 event_ptr, i32 event_len) -> i32 model` | Applies one UTF-8 serialized world event and returns the next model. `participant` is the sender's ID; host-generated events use participant `0`. The runner commits the returned model only when the call succeeds.    |
| `plaza_view`                     | `(i32 model) -> i32 output_ptr`                                           | Returns UTF-8 text or a portable screen JSON document for the current model.                                                                                                                                            |
| `plaza_layout`                   | `(i32 model, i64 width, i64 height) -> i32 output_ptr`                    | Optional viewport-specific rendering. Width and height are the connection's viewport dimensions. When absent, the host falls back to `plaza_view`.                                                                      |
| `plaza_records`                  | `(i32 model) -> i32 output_ptr`                                           | Optional structured projection. The returned bytes are a JSON object of string keys to JSON values; the host validates and publishes it.                                                                                |
| `plaza_wants`                    | `(i32 model) -> i32 output_ptr`                                           | Optional capability request/subscription document, as specified below.                                                                                                                                                  |
| `plaza_snapshot`                 | `(i32 model) -> i32 output_ptr`                                           | Optional UTF-8 serialization of the model for a journal checkpoint. Must be paired with `plaza_restore`.                                                                                                                |
| `plaza_restore`                  | `(i32 snapshot_ptr, i32 snapshot_len) -> i32 model`                       | Reconstructs a model from bytes produced by `plaza_snapshot`. The input is allocated by the host and released after the call. A Roc program should return a sensible model for invalid snapshot text rather than trap.  |
| `plaza_out_len`                  | `() -> i32 byte_len`                                                      | Returns the byte length of the most recent output from `view`, `layout`, `records`, `wants`, or `snapshot`. It is one shared output slot.                                                                               |
| `plaza_error_ptr`                | `() -> i32 ptr`                                                           | Optional diagnostic pointer exposed after a guest trap. In the Roc host it points to the captured Roc crash message in guest memory.                                                                                    |
| `plaza_error_len`                | `() -> i32 byte_len`                                                      | Optional diagnostic length paired with `plaza_error_ptr`; the Roc host captures at most 4096 bytes. The bytes are not NUL-terminated and are diagnostic only, not a result/status channel.                              |

### Buffer lifetime and errors

For an input call, the host allocates in guest memory, writes the bytes, calls
the guest with the pointer and logical byte length, and frees that allocation
after the call. The guest must not retain the input pointer. The returned model
pointer is retained by the host; it is not a `plaza_alloc` buffer.

Snapshot support is an all-or-nothing pair. Before trimming a journal, the
host restores the snapshot into a probe instance and refuses the trim unless
the probe produces byte-identical snapshot text and identical published
records. A module without the pair keeps its full journal. The host replaces
the probe's initial model when it applies `plaza_restore`; modules should make
restore total for malformed or unsupported snapshot text.

Every output-producing export returns a pointer and leaves its byte length in
`plaza_out_len`. The host reads and copies that range immediately. The Roc
adapter reuses one output slot: the next output-producing call releases the
previous `RocStr`, so consumers must not retain an output pointer across such a
call. The host validates the pointer/length range before reading it.

Guest traps and fuel exhaustion are failures, not successful ABI return
values. The Roc host's `roc_crashed` callback captures up to 4096 bytes and
traps; after a trap the runner may read the optional diagnostic pointer/length
pair. A missing or unusable diagnostic is still a guest failure. The runner
does not use the diagnostic exports for normal return values.

## Capability protocol

When exported, `plaza_wants` returns a UTF-8 JSON document of the current
subscriptions and outstanding one-shot requests. Version 1 uses this shape:

```json
{
  "v": 1,
  "subscribe": ["players", "time.tick:5000"],
  "requests": [{ "id": "r1", "cap": "time.now" }]
}
```

The `v` field is optional for compatibility; when present it must be `1`.
Duplicate JSON keys anywhere in the document are rejected at parse time
(`id_core::json_unique::parse_json_without_duplicate_keys`), preventing
last-wins collapsing of `v`, `subscribe`, `requests`, or request `args`.
`subscribe` and `requests` may be omitted when empty. The complete document is
limited to `MAX_WANTS_BYTES` (64 KiB), with at most `MAX_WANTS_ENTRIES` (64)
subscriptions and 64 requests. Subscription specs and capability names are
1–`MAX_NAME_BYTES` (64) bytes. A request has a unique program-chosen `id`
(1–64 bytes, no control characters), a `cap` name, and optional `args` (when
present, `args` must be a JSON object or `null` — numbers, strings, arrays,
and booleans are rejected — and at most `MAX_ARGS_BYTES` / 8 KiB serialized;
absent means `null`). At most `MAX_TICK_INTERVALS` (4) distinct `time.tick`
intervals and at most `MAX_LOC_WATCHES` (4) concurrent `loc.watch`
subscriptions (each enforcing `MIN_LOC_WATCH_INTERVAL_MS = 5000` ms) may be
requested. A malformed or over-limit document is a guest-program failure. The
host answers a request with a participant-0 event (capped at `MAX_EVENT_BYTES`
/ 64 KiB; oversized results are replaced with `result_too_large`) such as
`{"cap":"result","id":"r1","ok":true,"value":{"now":123}}`;
failures use `"ok":false`, a stable `"error"` code, and an optional advisory
`"reason"` string when the refusal provides one. The seven stable `CapErrorCode`
wire values are `cap_denied`, `unknown_cap`, `bad_args`, `failed`,
`actor_denied`, `outside_ceiling`, and `result_too_large`. Subscription events
include `{"cap":"time.tick","interval":5000,"now":123}` and player joined/left
events; refused subscriptions use a `cap: "subscription"` event with `spec`,
`ok: false`, a stable `"error"` code, and an optional advisory `"reason"`
string. Host events are journaled when the program accepts them, so replay
feeds the same events back through `plaza_update`.

On hosts advertising `graph.get`, `RocCap.graph_request(id, ref)` asks
for one exact public file by content hash or file descriptor ID. The
host checks the declared permission and the applicable access policy.
A successful scalar answer has `value: {ref, size, encoding, data}`.
The returned reference is always the content hash. The input limit
is 44 KiB. The host uses UTF-8 when the escaped text fits, otherwise
base64. `RocCap.graph_text(value)` accepts only the UTF-8 form with an
exact byte count. The event belongs to participant zero. On replay,
the original request and answer are checked without fetching again.

Core runtime providers in the v1 capability protocol include (see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../crates/id-caps/src/world_caps/catalog.rs`](../../crates/id-caps/src/world_caps/catalog.rs) for the full catalog, including additional host-dispatched providers such as `kv.{get,set,delete}`, `blob.{put,get,delete}`, `http.{fetch,request}`, `ws.{connect,send,close}`, `net.{connect,send,close}`, `notify`, `device.info`, `form.{present,result,cancel}`, `loc.position`, and the `loc.watch` subscription):

| Capability        | Behavior                                                                                                                                                                                                                                                                                 |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `time.now`        | One-shot current Unix time in milliseconds (`{"now": ...}`).                                                                                                                                                                                                                             |
| `time.tick`       | Subscribe as `time.tick:<milliseconds>` with a positive interval; periodic host events while a participant is present, subject to the world's configured minimum interval and the four-interval limit.                                                                                   |
| `random.u64`      | One-shot random unsigned 64-bit value (`{"value": ...}`).                                                                                                                                                                                                                                |
| `players`         | Subscribe to participant join/leave events.                                                                                                                                                                                                                                              |
| `players.list`    | One-shot participant list, including ID, display name, and presence.                                                                                                                                                                                                                     |
| `chat.say`        | Commit a chat line from `args.text`; result contains its sequence.                                                                                                                                                                                                                       |
| `chat.history`    | Read recent chat lines; `args.count` defaults to 16 and is capped at 64.                                                                                                                                                                                                                 |
| `records.read`    | Read a byte-bounded, key-ordered page of published records. `args.prefix` filters keys and `args.after` is an exclusive cursor; continue with `next_after`.                                                                                                                              |
| `schedule.at`     | Schedule an event using printable-ASCII `args.id` (1–64 bytes) and Unix-millisecond `args.at`, with optional `args.interval_ms`, `args.count`, and `args.world`; at most 64 schedules may be pending, past times fire on the next wakeup, and times more than 30 days ahead are refused. |
| `schedule.cancel` | Cancel a pending schedule by printable-ASCII `args.id`; result reports `{"cancelled": bool}`.                                                                                                                                                                                            |
| `world.info`      | Read the world ID and current sequence.                                                                                                                                                                                                                                                  |

The `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui`,
and `Line` names are the nine platform modules exposed to Roc source by
`platform.roc`, not runtime request providers (the capability-free `wasm32`-only
sibling [`platform-pure.roc`](platform-pure.roc) exposes the eight non-capability
modules and exports 15 `plaza_*` symbols, omitting `RocCap`, `wants`, `roc_wants`,
and the optional `plaza_wants` export). The full `id-caps` production
catalog (`PRODUCTION_CATALOG_ENTRIES`, 97 entries) registers 84 runtime
providers and 13 `PlatformModule`s (also including `AudioOut`, `LayoutPure`,
`Qr`, and `Pdf`), plus 2 client-side entries in `CLIENT_CATALOG_ENTRIES`
(`client.file.read` and `client.notify`). The
server's grant/ceiling policy still applies to runtime capabilities; a known
but ungranted request is returned as a refusal event, not silently executed.
`wants` is a pure projection of the model: the program stores pending request
state in its model (and, when needed, in snapshots) so it can re-announce
outstanding requests after replay.

## Source references

- Export implementation and memory/output ownership: [`host/src/host.zig`](host/src/host.zig).
- Wasm export list and Roc-to-host declarations: [`platform.roc`](platform.roc)
  (full 16-symbol capability-enabled platform) and
  [`platform-pure.roc`](platform-pure.roc) (15-symbol capability-free `wasm32`
  sibling without `RocCap`/`plaza_wants`).
- Required/optional export checks, memory marshalling, and result handling:
  [`../../crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- Full capability protocol specification:
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- Capability schema, limits, and catalog:
  [`../../crates/id-caps/src/world_caps.rs`](../../crates/id-caps/src/world_caps.rs),
  [`../../crates/id-caps/src/world_caps/catalog.rs`](../../crates/id-caps/src/world_caps/catalog.rs),
  and [`../../crates/id-caps/src/world_caps/client.rs`](../../crates/id-caps/src/world_caps/client.rs).
- Capability execution and result values:
  [`../../crates/id-worlds/src/world/actor.rs`](../../crates/id-worlds/src/world/actor.rs) and
  [`../../crates/id-worlds/src/world/actor/execution/requests.rs`](../../crates/id-worlds/src/world/actor/execution/requests.rs).

## Scope vs cartridge machine adapters (#32083)

Plaza ABI v1 governs **ID/Roc app execution platforms** running ordinary
compiled Roc/Rust/Zig catalog guests (`init`/`update`/`view`, `records`,
`wants`, `snapshot`/`restore`). Fixed-capability **cartridge machine
adapters** under `pkgs/id-explorer/platforms/` (Contract #3, documented in
[`pkgs/id-explorer/platforms/vm-abi-v1.md`](../../../id-explorer/platforms/vm-abi-v1.md)) and their declarations under
[`pkgs/id/platforms/fantasy-console/`](../../platforms/fantasy-console/README.md) (`kind = "cartridge-machine"`,
`roc_app_platform = false`) sit beside Plaza ABI v1 to execute
machine-specific cartridges, stories, and ROMs; they are not ID/Roc app
platforms unless separately promoted through `#21467`
([`id-platform-conformance`](../../crates/id-caps/src/conformance_kit.rs)).
