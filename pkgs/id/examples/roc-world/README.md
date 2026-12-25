# Roc world platform

The platform (`platform.roc` + the freestanding Zig host adapter) that turns a
pure Roc program into an `id` world module, alongside its capability-free
sibling (`platform-pure.roc`, omitting `RocCap`/`wants`/`plaza_wants`), the
platform-agnostic shared module package (`package.roc`, exposing 10 modules
including `Viewer`), the negative-test fixture (`platform-no-caps.roc`), and
native host build support (`build-native.sh`). Roc world apps reference this
directory:
pure Roc program into a `id` world module. Roc world apps reference this one
copy:

```
examples/roc-world/       platform + host adapter (this directory)
examples/roc-counter/     app: a big red button
apps/tic-tac-toe/         packaged app: a two-player game
```

## The module ABI

The host/guest boundary is specified in [ABI v1](ABI.md), including the
`plaza_*` exports, buffer ownership, and capability protocol.

A world program provides these functions:

```
init     : U64 -> model                   # seed from the host
update   : model, U64, Str -> model       # second argument is the participant id
view     : model -> Str                   # legacy text or a portable screen document
layout   : model, U64, U64 -> Str         # viewport-sized rendering
records  : model -> Str                   # optional JSON object projection
wants    : model -> Str                   # optional: subscriptions and requests
snapshot : model -> Str                   # state as text, for journal checkpoints
restore  : Str -> model                   # inverse of snapshot
```

`update` and `view` are pure: they read the model and their arguments and
return a new model or a string. They cannot perform effects — the platform
requires no `Task`, and modules are compiled to an import-free Wasm module.
`records` is optional: when present it must return a JSON object of string
keys to JSON values, which the host validates and mirrors into the world's
iroh-docs document.

`view` may return ordinary UTF-8 text, or a versioned portable screen JSON
document produced by `Screen.render_json`. The host validates the grid (at
most 120×50 cells), Unicode display widths, palette indices, and style ranges.
The SSH presenter emits only trusted cursor/colour escape codes, while the web
presenter creates text-only DOM nodes with fixed palette styles. Never put
terminal escape sequences, HTML, or CSS in a guest view. `Screen.render_plain`
remains useful for older clients and text-only output.

In the browser, focus the world screen and use the keyboard to send input. The
web adapter encodes common keys as terminal bytes (UTF-8 text, control keys,
and standard navigation sequences), matching SSH PTY input and the existing
`layout` hook. Apps define `layout : model, U64, U64 -> Str` next to `view`;
sessions with a viewport render through it (no journal, no sequence change),
and cropping remains the fallback for programs that return `view(model)`.
`Screen.fill` and `Screen.rule` cover rect fills and separators.

`Key.parse` helper. Keyboard events are journaled exactly like other world
input. Resize remains presentation-local and is not sent to shared game state.
When a session has no viewport or a module does not implement `layout`, the host
falls back to `view(model)` and crops a structured screen to each participant's
connection-local viewport; modules implementing `layout : model, U64, U64 -> Str`
receive the connection-local `(width, height)` dimensions during rendering
without journaling a shared state transition.
The host crops a structured screen to each participant's connection-local
viewport; Roc apps still render at their declared dimensions and do not receive
viewport metadata.

`wants` is the capability protocol: a JSON document of the subscriptions the
program holds and the one-shot requests it has outstanding
(`{"v":1,"subscribe":["players","time.tick:5000"],"requests":[{"id":"r1","cap":"time.now"}]}`).
The host parses wants JSON with duplicate-key rejection
(`parse_json_without_duplicate_keys`), requires each request's `args` to be a
JSON object or `null`, caps `loc.watch` subscriptions at `MAX_LOC_WATCHES = 4`
(minimum interval `MIN_LOC_WATCH_INTERVAL_MS = 5000` ms), and caps host-to-guest
result events at `MAX_EVENT_BYTES = 65536` (`result_too_large`). The host answers
each new request with a host event (participant 0) carrying
`{"cap":"result","id":"r1","ok":true,"value":...}` or `"ok":false` with a
stable error code (and an optional advisory `"reason"` string on refusals), and
delivers subscription events (`time.tick`, `players`) as host events too. Every
host event is journaled once the program accepts it, so replay is exact. A
request to a capability the world has not granted is answered with `cap_denied`
— never silently. See [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)
for the wire contract and catalog (`time.now`, `time.tick`, `random.u64`,
`players`, `players.list`, `chat.say`, `chat.history`, `records.read`,
`schedule.at`, `schedule.cancel`, `world.info`, plus the nine exposed platform
modules `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`,
`Ui`, and `Line`; the sibling pure `package.roc` exposes all 14 shared modules
by adding `RocList`, `RocNum`, `RocApart`, `Viewer`, and `Pointer`).

`schedule.at` asks for one fire of a named schedule at a unix-millisecond time
(a time already past fires on the next wakeup; one more than 30 days ahead is refused).
In a durable world, pending schedules survive a restart, and they fire even when
nobody is connected. A fire arrives as `{"cap":"schedule","event":"fired","id":...}`, with
`"late":true` when the world reopened after the time had passed.
`schedule.cancel` drops a pending schedule and reports whether one was dropped.

The platform also exposes the dependency-free `RocJson.roc` module to apps as
`pf.RocJson`. Its `decode`/`encode`, object `get`, and type-specific `as_*` accessors let
apps handle host events and produce request/record documents without string
splicing. JSON number lexemes are preserved as strings to avoid implicit
floating-point conversion. Decode accepts at most 65,536 UTF-8 bytes and 64
nested arrays/objects; exceeding either bound is an explicit error. Encoding
also validates number lexemes and returns an error rather than emitting
malformed JSON. Duplicate object keys are preserved, and `get` returns the
first matching key. `get_digits_u64_or(value, key, max_digits, fallback)`
reads a numeric field as 1 to `max_digits` ASCII digits (capped at 19 so
the result always fits in `U64`), returning `fallback` for missing keys,
non-numbers, signs, fractions, exponents, or overlong digit runs.
`get_strings_or(value, key, fallback)` looks up a JSON array field and
maps each item via `as_string_or(item, "")`, returning `fallback` when
the key is missing or the member is not an array.

The platform also exposes `RocGrid.roc` as `pf.RocGrid` for row-major byte
grids. `new`, `in_bounds`, `index`, `get`, `set`, `count`, `neighbors4`, and
`row` are bounds-checked and never trap: a read outside the grid returns a
caller-supplied fallback, and a write outside it returns the grid unchanged.
Boards, canvases, maps, and inventories build on this instead of re-deriving
index arithmetic per app. `examples/roc-grid` is the checked-in example.

`RocCap.roc` is exposed as `pf.RocCap` for the request side of the capability
protocol. `issue` reserves `r0`, `r1`, … ids and records each one's capability;
`attach` stores the request document so `requests` can re-announce it in
`wants` after replay; `chat_request`, `now_request`, `players_request`,
`world_request`, `history_request`, `records_request`, `schedule_at_request`, and `schedule_cancel_request` build the documents; `answered` routes a
result back to the capability that asked; `done` retires it; and `from_pending`
rebuilds a session from a snapshot. `history_lines` reads the rows of a
`chat.history` result. Apps stop re-deriving id counters and pending lists.

`Screen.put_grid` draws a `RocGrid` at a position through a glyph function with
one style for the whole grid, so maps and single-colour boards need no manual
row assembly. `Screen.fill` and `Screen.rule` cover rect fills and separators.

`RocText.roc` is exposed as `pf.RocText`: total, byte-level text helpers
(`trim`, `lowercase`, `starts_with`, `drop_prefix`, `contains`, `lines`,
`join_lines`) for the operations the pinned Roc nightly builds reliably.

`Term.roc` is exposed as `pf.Term`: the three-mode terminal harness
(#14861). `Mode` names the presentation mode a session negotiates —
`Alternate` (presenter-owned alternate screen), `Primary` (cursor
addressing and erase/rewrite in the primary screen), `Text` (low-write
plain lines). `Term.paint_primary` turns two frames into one
primary-mode ANSI transition stream and `paint_primary_full` into a
full repaint; `Term.text_lines` and `Term.diff_lines` render a frame
as trimmed plain lines and a transition as only the changed lines.
The currency underneath all three is `Screen.diff_cells`, the minimal
set of cells a transition must write, so a game never changes when
the mode does.

`Ui.roc` is exposed as `pf.Ui`: the pure semantic UI builder emitting
`semantic/1` and `semantic/2` JSON documents for `plaza_view`.

`Line.roc` is exposed as `pf.Line`: the pure line-oriented stdio command parser
and escape-free text formatter (guaranteeing zero `0x1B` ESC and C0/C1 control
characters).

One nightly caveat: with
nightly-2026-10-04-130536d's wasm backend, `List.get` past the second
element of a string list produced by `Str.split_on` returned truncated
elements in some module compositions (observed while building
`examples/lounge`; recorded in the design doc). The examples avoid
positional access beyond index 1; prefer `after`/`between`-style extraction
for now and re-check with a newer nightly before relying on it.

A second one, found while making `Screen` cheaper: using a `Str` again after
passing it to `Str.to_utf8` corrupts memory in that backend (`roc test` does
not show it; the wasm build returns rows made of other allocations). Read the
bytes once and rebuild the `Str` from them when you need both, as
`Screen.json_quote` does.

`snapshot`/`restore` let the host trim a world's journal. Without them a
world restarts by replaying every input it ever received; with them the host
periodically replaces the journal's history by a checkpoint holding
`snapshot(model)` and restarts from `restore(checkpoint)` plus the inputs that
followed. `restore(snapshot(m))` must behave exactly like `m`: before trimming,
the host restores the snapshot into a probe instance and refuses to trim unless
the probe re-snapshots to identical text and publishes identical records.
`restore` should be total (return a sensible model for text it cannot parse).
Both exports are optional at the Wasm level, so older modules keep working and
keep their full journals.

## Source-only server policy

For a server that accepts guest programs only as Roc source, enable
`id serve --world --world-admin-token <secret> --world-source-only` and configure
the trusted compiler/platform with `--roc-bin` and `--roc-platform` (or their
`ID_ROC_BIN` / `ID_ROC_PLATFORM` environment variables). The server refuses
startup if source-only mode has no compiler/platform, and the flag cannot be
combined with a raw `--world-module` bootstrap. It rejects raw Wasm/native
uploads before receiving upload chunks; authorized source compilation still
installs through the normal Wasm validation and execution bounds. The default
remains backward-compatible and accepts admin-authenticated raw modules.

Source-only mode is not a compiler sandbox or a compiler supply-chain
attestation: the server operator must trust the configured compiler and
platform. What the server does record with each source-built module is the
compiler's identity: every source build journals a source-build provenance
record (the BLAKE3 digest of the compiler executable bytes and the version
string the compiler reports for itself, alongside the platform-tree and
source digests) in the install event, and that record is exposed in module
info and via `id world provenance`. Native execution remains a separate
opt-in and retains OS sandboxing.

The host passes the id of the participant who sent an event as the second
argument of `update`, so programs can implement turn-taking or per-player
rules without the host knowing anything about the game.

## Regenerating the ABI bindings

```sh
ROC=/path/to/roc ZIG=zig ./build-host.sh      # rebuilds targets/wasm32/host.wasm
roc glue /path/to/roc/src/glue/src/ZigGlue.roc ./out platform.roc
cp ./out/roc_platform_abi.zig host/src/roc_platform_abi.zig
```
layout   : model, U64, U64 -> Str         # viewport-aware render (width, height); required by platform.roc
wants    : model -> Str                   # optional: subscriptions and requests (omitted in platform-pure.roc)
examples/roc-world/       platform (`platform.roc`, `platform-pure.roc`, `package.roc`) + host adapter
layout   : model, U64, U64 -> Str         # viewport-sized rendering (width, height)
records  : model -> Str                   # JSON object projection (stub "{}" if unused)
wants    : model -> Str                   # subscriptions and requests (stub "{}" if unused)

Keep the Roc compiler pinned to the nightly the bindings were generated with
(see the top of `host/src/roc_platform_abi.zig`); the ABI is pre-1.0 and
changes between nightlies.

`Ui.roc` and `Line.roc` are also exposed by `platform.roc` (`pf.Ui` for
semantic `WorldSurface::Semantic` UI trees and `pf.Line` for line-oriented
render helpers).
## Native `x64musl` worker (`host/src/native_worker.zig`)
In addition to the `wasm32` host (`host/src/host.zig`), `platform.roc` supports
the `x64musl` target using `host/src/native_worker.zig`. The worker speaks a
length-prefixed binary frame protocol over stdin/stdout (big-endian `u32`
length up to `MAX_PAYLOAD` = 1 MiB, 1-byte opcode `1..8` covering `init`,
`update`, `view`, `records`, `wants`, `snapshot`, `restore`, `layout`; replies
prefix `1` for success or `0` for failure; guest crashes exit with status `2`).
After regenerating, `./build-host.sh` checks every symbol in the bindings
against `host/src/host.zig` at compile time. A signature that no longer
matches stops the build with one message per symbol, naming it, the
signature `roc_platform_abi.zig` declares, the signature the host has and
the ownership rule that symbol carries, instead of a bare linker or loader
error later. Update the host function, or the `HostCalls` entry for an
entrypoint, to match. `host/abi-diagnostics-test.sh` proves the check by
mis-signing `roc_dbg` and `roc_init` in a copy of the host.
`world.info`, plus the wider 65-entry `id_caps::world_caps` catalog — 50 runtime
host providers, 13 `PlatformModule` entries, and 2 client providers — and the
nine modules exposed by `platform.roc`: `Screen`, `Key`, `RocJson`, `RocGrid`,
`RocCap`, `RocText`, `Term`, `Ui`, and `Line`).
answered with `cap_denied` — never silently. See [ABI v1](ABI.md) and `id_caps::world_caps` (`PRODUCTION_CATALOG_ENTRIES` and
`CLIENT_CATALOG_ENTRIES`) for the full catalog of 50 host providers and 2 client
providers (`client.file.read`, `client.notify`) — including core capabilities
such as `time.now`, `time.tick`, `random.u64`, `players`, `players.list`,
and `world.info`. `platform.roc` exposes 9 platform modules (`Screen`, `Key`,
`RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui`, `Line`), and
`package.roc` exposes all 10 shared modules (adding `Viewer`).
