# roc-cap-demo — a capability-dependent demo library + app (#5957)

A small worked example of the Roc library import model for worlds:
a **library that is not pure** (it depends on a platform capability)
and an **app** that imports it and runs on a platform providing that
capability.

- `lib/` — the demo library, a Roc package. `lib/Greeter.roc` greets
  world participants by name. The names live in the world records, so
  the library issues a `records.read` capability request through the
  platform's `RocCap` protocol helpers: it cannot do its job on a
  platform that does not provide that capability. `lib/main.roc` is
  the package root and binds the library to
  `../../roc-world/platform.roc`.
- `main.roc` — the demo app. On init it asks for the names through
  the library; its view greets every participant once the result
  arrives. All protocol handling (issuing, announcing in `wants`,
  routing the result by id, retiring it, snapshot/restore of the
  session) lives in the library.

## Tests

`roc-cap-demo-test.sh` (wired into `pkgs/id/scripts/roc-test.sh`, i.e. the `roc-test`
just recipe and flake check) runs:

1. The library's `5` inline `expect` tests in `lib/Greeter.roc`
   (`nix develop ./pkgs/id --command roc test pkgs/id/examples/roc-cap-demo/lib/main.roc`)
   and a typecheck of the demo app
   (`nix develop ./pkgs/id --command roc check pkgs/id/examples/roc-cap-demo/main.roc`)
   — the positive path.
2. **Negative test A** — `main-missing-cap.roc`, the same app and
   library bound to the reduced platform
   `../roc-world/platform-no-caps.roc`, which does not expose
   `RocCap`. Compilation must fail, and the failure must name the
   missing `pf.RocCap` module. (`lib-no-caps/` is the library package
   bound to the reduced platform; its `Greeter.roc` is a
   byte-identical copy of `lib/Greeter.roc` — Roc package modules
   cannot be symlinked in from outside the package root — and
   `roc-cap-demo-test.sh` fails if the copies drift.)
3. **Negative test B** — `main-wrong-usage.roc`, the app against the
   full platform but calling `RocCap.schedule_at_request` with a
   wrong signature. Compilation must fail with a type mismatch at
   that call.

Each negative test pins _why_ it fails (asserted error content), not
just that it fails.

## Callback & Wire Contracts

Verified line-by-line against [`main.roc`](main.roc) and [`lib/Greeter.roc`](lib/Greeter.roc):

- **`init` / `update`** ([`main.roc`](main.roc):22-39, [`lib/Greeter.roc`](lib/Greeter.roc):33-58): `init` ignores `_seed` and issues a `records.read` request for prefix `"names/"` (`cursor: ""`) via `Greeter.ask_for_names`. `update` enforces `pid == 0` (non-zero `pid` events return `model` unchanged) and routes `{"cap":"result",...}` envelopes to `Greeter.absorb_result`, which extracts string `value` entries from `records` on `ok: true` and retires answered request IDs.
- **`view` / `layout`** ([`main.roc`](main.roc):41-53, [`lib/Greeter.roc`](lib/Greeter.roc):71-76): `view` renders `"cap-demo: awaiting participant names"` before names arrive, or `"cap-demo: hello, <name>, ..."` once populated; `layout` delegates identically to `view` regardless of `_width` and `_height`.
- **`records`** ([`main.roc`](main.roc):55-58): emits compact JSON `{"greeted": <count>}` where `<count>` is `List.len(Greeter.known_names(model.greeter))`.
- **`wants`** ([`main.roc`](main.roc):61-62, [`lib/Greeter.roc`](lib/Greeter.roc):62-68): emits `{"v": 1, "requests": [...]}` carrying pending `RocCap` request documents (no `subscribe` field).
- **`snapshot` / `restore`** ([`main.roc`](main.roc):64-79, [`lib/Greeter.roc`](lib/Greeter.roc):93-103): `utf8-text-v1` newline-delimited checkpoint — line 0 is `Greeter.counter(model.greeter)` (`U64`), line 1 is a JSON array of known participant name strings (`["..."]`), and lines `2..` are one compact JSON document per pending `RocCap` request (`Greeter.pending_documents`); `restore` rebuilds via `Greeter.from_parts`, defaulting unparseable counters to `0` and silently skipping non-JSON trailing lines.

## Host ABI & Platform Contract

- Targets the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`:
  `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`,
  memory/length/error helpers, `plaza_abi_version() -> 1`, and paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and its
  capability protocol (`pid == 0` host `{"cap":"result",...}` delivery and
  `wants` `{"v":1,"requests":[...]}` emission in `lib/Greeter.roc:62-68` /
  `main.roc:61-62`) specified in
  [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)
  and [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  via [`../roc-world/platform.roc`](../roc-world/platform.roc).
- Distinct from the Web Wasm contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) and the
  native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (see the registry for live workflow totals rather than hardcoded counts).
- [`id`](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`, `5`–`60` minute per-job timeouts).
- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — nightly Roc app and game checks (`17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`, `5`–`180` minute per-job timeouts).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
