# Worlds and the Roc guest runtime

## What a world is

A world is a hosted, multiplayer program instance. One guest program, one journal of inputs, one current state, and any number of connected participants, each identified inside the program by a participant ID. Participant 0 is reserved: it is the host itself, and host events enter the program under participant ID 0.

A world has a name. The default world name is `lobby`. World names use the character set `a-z 0-9 - _`. A hosted world's files live in `.id-worlds/<NAME>/` under the serve data directory. A single serve process hosts many worlds under operator limits set at startup: `--world-max-open` defaults to `256`, `--world-max-sessions` defaults to `1024`, and `--world-idle-secs` defaults to `600`, with `0` keeping worlds open. Under `--world-host` the idle window defaults to `900` and `0` is refused: an operator keeps a world awake with `id host pin` instead.

The shipped guest programs show the range of the model. The first packaged app is tic-tac-toe (`pkgs/id/apps/tic-tac-toe/`, `app.toml` declaring `[program] kind = "roc-world"`, guest in `program/main.roc`): two players, digit inputs `0` to `8` as moves, ply parity picking X or O, and a records projection publishing `{"board","plays","winner"}`. Three more original packaged apps share the same shape in `pkgs/id/apps/`: space-invaders, checkers and chess. The examples add a chat client, a counter, a 4×3 grid demo, a screen demo and a territory game for up to 8 seated players on a 16×8 grid whose seats persist across leave, rejoin and restart. The initial fourteen-app set is documented in [Design: first apps](../design/first-apps.md); the [generated packaged app roster](../reference/app-roster.md) is the current manifest-derived reference. Host declarations there are not compatibility receipts.

## The guest program shape

Every guest provides eight functions. The platform `requires` block in `examples/roc-world/platform.roc` fixes the signatures:

- `init : U64 -> model` — build the initial model from the host seed.
- `update : model, U64, Str -> model` — apply one event. The second argument is the participant ID; `0` means a host event.
- `view : model -> Str` — render: legacy text, or a portable screen document.
- `layout : model, U64, U64 -> Str` — viewport-sized rendering.
- `records : model -> Str` — a JSON object projection of the model, mirrored by the host.
- `wants : model -> Str` — subscriptions and one-shot capability requests, as JSON.
- `snapshot : model -> Str` — the state as text, for journal checkpoints.
- `restore : Str -> model` — the inverse of `snapshot`.

`update` and `view` are pure. The platform requires no `Task`. An app provides all eight; an app that does not use a function provides it as a stub. The platform exposes nine pure-Roc modules to apps: `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui` and `Line`.

## Plaza ABI v1: the host/guest boundary

Guests compile to WebAssembly, and the contract between host and guest is Plaza ABI v1, documented in `examples/roc-world/ABI.md`. The module may export `memory` plus 16 `plaza_*` export names:

`plaza_abi_version`, `plaza_compiler_dialect_version`, `plaza_state_codec_version`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`.

Required exports are `memory`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view` and `plaza_out_len`. `plaza_abi_version` takes no arguments and returns `1`; it is optional for backward compatibility. The compiler-dialect and state-codec getters are an optional pair. `plaza_layout`, `plaza_records` and `plaza_wants` are also optional. `plaza_snapshot` and `plaza_restore` are both present or both absent. `plaza_error_ptr` and `plaza_error_len` are optional diagnostics, capped at 4096 bytes. Output passes through one shared slot whose length `plaza_out_len` reports. The Rust twin SDK in `examples/rust-world/` emits the same 14 core exports from a `plaza_sdk::World` trait and a `plaza_guest!` macro.

There are no Wasm host functions. Guests are import-free Wasm modules: no WASI, and no filesystem, network, clock or randomness imports. Every effect a guest needs goes through the capability protocol below. The host runner is `id_worlds::sandbox::{Sandbox, WorldInstance}` on wasmtime: `Sandbox::compile(wasm, SandboxLimits)` compiles a module, `Sandbox::instantiate(seed)` creates an instance, and the instance exposes `update`, `view`, `layout_at`, `records`, `wants`, `snapshot` and `restore`. Building that runner requires the `sandbox-exec` feature (legacy feature alias `sandbox`); the state-only `world-state` build keeps journal/replay/rendering and reports execution unavailable. The runner lives at `crates/id-worlds/src/sandbox.rs`, surfaced as `id::sandbox`.

Execution limits are literal serve settings, flattened into `serve` as `WorldRuntimeArgs`: `--world-fuel` defaults to `10000000`, `--world-memory-mib` to `16`, `--world-message-kib` to `1024`, and `--world-total-memory-mib` to `64`. The native (ELF) tier has its own limits: `--world-native-memory-mib` defaults to `256`, `--world-native-cpu-secs` to `10` and `--world-native-deadline-ms` to `10000`. Synchronous guest-burn concurrency is also bounded by `--world-guest-burn-concurrency` (default `0`, auto `parallelism - 2` hub-wide) and `--world-guest-burn-per-account-concurrency` (default `0`, no per-account bound) (#1067). Per-world profiles persist through `id world profile`; the profile flags and their aliases are in [World commands: administering and verifying](../reference/cli-worlds-admin.md).

## The wants capability protocol

`plaza_wants` returns a JSON document: `{"v":1, "subscribe":[…], "requests":[{"id":"r1","cap":"time.now","args":{…}}]}` (see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)). The host parses wants JSON with duplicate-key rejection (`id_core::json_unique::parse_json_without_duplicate_keys`) and requires each request's `args` field to be a JSON object or `null`. The document is capped at 64 KiB, with at most 64 subscriptions, at most 64 requests, at most 4 distinct tick intervals, and at most `MAX_LOC_WATCHES = 4` concurrent `loc.watch` subscriptions (minimum interval `MIN_LOC_WATCH_INTERVAL_MS = 5000` ms).

The host answers each request with a participant-0 `update` event (capped at `MAX_EVENT_BYTES = 65536` bytes): `{"cap":"result","id":…, "ok":true, "value":…}` on success. On failure the event carries `"ok":false`, one stable error code (`cap_denied`, `unknown_cap`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, or `result_too_large`), and an optional advisory `"reason"` string when a refusal supplies one. A request for a known capability the world does not hold returns a refusal event. The host never executes an ungranted request silently. Grants and ceilings are enforced host-side; the model is in [Capabilities, ceilings and providers](capabilities.md).

`RocCap` is the guest-side client library for this protocol. It keeps a session with request IDs `r0, r1, …` and provides `issue`, `attach`, `requests` and `route`, plus request builders: `chat_request` (`chat.say`), `now_request` (`time.now`), `players_request` (`players.list`), `world_request` (`world.info`), `history_request` (`chat.history`), `records_request` (`records.read`), `schedule_at_request` and `schedule_cancel_request`.

Because host answers enter as journaled events, replay is deterministic: the journal records the host event, and replay feeds that recorded event back through `update` instead of asking the provider again. A guest that asked for the time receives, on replay, the time the host recorded.

## Hosting and clients: the F13.8 boundary

`id serve` is the only command that hosts a world. Its long help states the boundary directly: this is the only command that hosts or serves a world. Hosting requires `--world` and `--world-admin-token`. A module is supplied by `--world-module <FILE>` (a precompiled Wasm module in the Roc ABI), by Roc source installs (restricted to source-only under `--world-source-only`, from env `ID_WORLD_SOURCE_ONLY`), or by later client installs. Serving a world over SSH takes `--world-ssh-port`, bound to `--bind`, and exists only in builds with the `ssh` feature.

Every `id world` subcommand is a client. `join`, `records`, `caps`, `install`, `compile`, `mirror`, `download`, `replica` and the rest connect to a host; none of them hosts. Two commands state the distinction in their own docs. `id world mirror` runs a local replica endpoint that accepts sync connections; it is not a world host. `id world dev` runs a fully offline scratch-world loop on the local machine, with no host and no network; it requires `sandbox-exec`, and a state-only build keeps the command visible but reports execution unavailable. The client commands are in [World commands: joining and playing](../reference/cli-worlds.md) and [World commands: administering and verifying](../reference/cli-worlds-admin.md).

## The shell contract

Shells do not speak the guest ABI. A shell speaks the shell contract to a host, and no shell frame depends on the guest ABI. The contract of record is the machine-readable file `pkgs/id/contract/shell-contract.v1.json`: contract `id-shell`, [current version and revision](shells.md). Its join frame may carry `expected_module_hash` and `expected_release_identity` to bind the executable and exact signed manifest verified during preflight to host admission. The release identity is SHA-256 of the exact signed manifest bytes, so a declaration-only change with unchanged executable bytes is still a different join identity. It defines the `/id-world/1` ALPN protocol over four transports: an iroh QUIC stream, WebSocket at `/ws/world`, SSH exec `id-world/1`, and the HTTPS session leg of revision 18 (#18618). The maximum frame is 1 MiB. Session phases are opening, query, install and joined. Frame classes are seven: event, blob, ephemeral, query, control, admin and delegation. The WebSocket binding of the same protocol carries 56 client frame kinds and 47 server frame kinds. The conformance suite `shell-suite.v1.json` names six shells — terminal, browser, native, hardware, tui and android — with each shell's presented and sent frame sets. Two shells declare client providers in the conformance suite: `native` declares `client.file.read` and `android` declares both `client.file.read` (#32203, #32204) and `client.notify` (#31582). The current provider offer/request/reply exchange and authoring seams are documented in [Add a client capability provider](../development/add-a-provider.md).

### Versioned world presentation surfaces

A guest's `view` output is not limited to screen documents: it may be legacy UTF-8 text or a recognized, versioned JSON surface such as `screen/1`, `text/1`, `form/1`, `scene/1`, `audio/1`, `widget/1`, `media/1` or `semantic/1`. In particular, `media/1` is a bounded list of descriptive items, each with a safe id and label, a closed sort (`image`, `audio` or `video`), and a typed reference to a world media artifact. It carries no embedded bytes, URL, script or free-form MIME string; a presenter resolves the artifact id against the world's media artifacts. Width and height are optional but must appear together, are bounded to 1–16,384 pixels, and are not allowed on audio items. Duration is optional, bounded to 1–86,400,000 milliseconds, and is not allowed on image items. The document is limited to 64 items and 64 KiB serialized.

Every recognized versioned surface has a deterministic, escape-free text projection. For `media/1`, that projection is the title (or `Media`) followed by numbered lines containing each label, sort, optional dimensions and optional duration; it does not depend on successfully resolving the artifact. A shell without a media presenter can therefore keep the content readable without rendering the media. If a host does not recognize the surface kind at all, it falls back to the legacy text path. These contracts are implemented by `id-core`'s `WorldSurface` and `parse_surface`.

Three admin toggles travel as contract frames and as `id world` commands: isolation (`id world isolation <NODE> <isolated|unisolated>`), cross-world writes (`id world cross-world-write <NODE> <on|off>`, plus `force-cross-world-write` for force-on only) and file scope (`id world file-scope <NODE> <confined|unrestricted>`, with `--write-override <on|off>`). All three require the admin token.

## Journal, checkpointing and replay

The host keeps a journal per world (`world_store::{FileJournal, ModuleDir}` in `id-worlds`). Inputs and host events append to the journal in order. A checkpoint writes the guest `snapshot` text into the journal, and later replay can start from the checkpoint instead of from the seed. `id serve --world-checkpoint-every` defaults to `1000`; `0` never trims. After startup, a boot window refuses replay: `--world-boot-window-secs` defaults to `600`, and `0` disables the window.

Four offline commands work on journals and modules without a host. `id world journal check <DIR>` and `id world journal backup <DIR> <OUT>` are `world-state` operations: they validate or back up durable state without executing a guest. `id world replay --module <FILE> --fixture <FILE> --seed <N>` and `id world verify` execute recorded guests and require `sandbox-exec`; in a state-only build they remain visible but return an execution-unavailable error. Session recording to replayable fixtures is the input side of the same mechanism.

Read-replica journal sync (`id world replica`, `id world mirror`) and hosted read-replica placement/staleness tracking (`crates/id-worlds/src/host_replica.rs`, `id host replica` `place`/`status`/`list`/`remove`) now ship alongside this core; designs that go past it — hot-world sharding, deployed multi-host native-spill write leases, and recurring cross-world schedules — remain design records rather than deployed production behaviour. They are carried in [Design: worlds and the guest runtime](../design/worlds-runtime.md) and [Design: sync, replication and FileOps](../design/sync-fileops.md).
