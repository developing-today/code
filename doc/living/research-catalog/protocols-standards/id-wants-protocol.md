# ID `wants` Capability Protocol

- **Status:** `Active Baseline`
- **Category:** `protocol-standard` (Lane 2 — Decentralization & Protocols)
- **Tracking Issue(s):** `#20785`, `#27664`, `#28215`, `#28216`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`wasi-preview2-component-model.md`](wasi-preview2-component-model.md)
- **Last Updated:** `2026-12-25`
- **Next Refresh:** `2027-03-20`

## 1. Executive Summary

The `wants` protocol (`WANTS_VERSION = 1`) is the implemented guest-to-host object-capability declaration and enforcement contract between untrusted guest apps (Roc/Rust/Zig Wasm) and `id` host runtimes. Grounded directly in `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, `pkgs/id/crates/id-caps/src/world_caps.rs`, and `pkgs/id/crates/id-caps/src/world_caps/catalog.rs`, it enforces strict deny-by-default ceilings, duplicate-JSON-key rejection, bounded payload/subscription limits, and a closed set of 7 immutable `CapErrorCode` wire values. Host routes fail closed with HTTP `403` (`"code": "cap_denied"`) before spawning guest execution when required capabilities are absent.

## 2. Implemented Wire Contract & Enforced Limits

Guest modules export `plaza_wants`, returning a UTF-8 JSON object (`v`, `subscribe`, `requests`) parsed by `id_caps::world_caps::parse_wants`:

- **Strict Canonical Parsing**: Rejects duplicate JSON keys anywhere in the document (`id_core::json_unique::parse_json_without_duplicate_keys`), preventing last-wins smuggling of `v`, `subscribe`, `requests`, or `args`.
- **Typed `args` Guard**: Request `args` must be a JSON object or `null` (primitives and arrays are rejected so handlers cannot silently widen omitted-field defaults).
- **Hard Resource Ceilings**:
  - `MAX_WANTS_BYTES = 65536` (64 KiB) and `MAX_EVENT_BYTES = 65536` (64 KiB; oversized responses are replaced with `result_too_large`).
  - `MAX_WANTS_ENTRIES = 64` (each for `subscribe` and `requests`), `MAX_NAME_BYTES = 64`, `MAX_ARGS_BYTES = 8192` (8 KiB).
  - `MAX_PENDING_FORMS = 64`, `MAX_TICK_INTERVALS = 4`, `MAX_LOC_WATCHES = 4`, `MIN_LOC_WATCH_INTERVAL_MS = 5000`.
- **7 Immutable `CapErrorCode` Wire Values**: `cap_denied`, `unknown_cap`, `bad_args`, `failed`, `actor_denied`, `outside_ceiling`, `result_too_large`, plus an optional advisory `"reason"` string on refusal events.

## 3. Production & Client Capability Catalog (90 + 2 Entries)

Defined in `pkgs/id/crates/id-caps/src/world_caps/catalog.rs` (`PRODUCTION_CATALOG_ENTRIES`: 90 entries — 36 default-included, 54 default-excluded) plus `CLIENT_CATALOG_ENTRIES` (2 entries):

- **77 Runtime Providers** (71 `Request`, 5 `Subscription`, 1 `Event`):
  - _Default-Included (24)_: `time.now`, `time.tick`, `random.u64`, `players`, `players.list`, `chat.say`, `chat.history`, `records.read`, `kv.get`, `kv.set`, `kv.delete`, `blob.put`, `blob.get`, `blob.delete`, `schedule.at`, `schedule.cancel`, `world.info`, `device.info`, `form.present`, `form.result`, `form.cancel`, `speech.synthesize`, `layout.self`, `embed.slot`.
  - _Default-Excluded (53)_:
    - _Network / Sensor / Host-Escape (26)_: `http.fetch`, `http.request`, `net.connect/send/close`, `ws.connect/send/close`, `notify`, `loc.position`, `loc.watch`, `speech.transcribe`, `speech.capture`, `layout.inspect.page/pages/background`, `exec.python`, `ipc.call/subscribe`, `layout.integrate`, `portal.send`, `stream.post`, `clipboard.read/write`, `fs.sandbox.read/write`.
    - _Hardware / Arcade / Netplay (12)_: `display.framebuffer`, `input.gamepad`, `input.keypad`, `input.pointer`, `input.keyboard`, `audio.tone`, `audio.beep`, `storage.disk`, `program.cartridge`, `timer.delay`, `timer.sound`, `netplay.rollback`.
    - _Console / Stepping / Storage (15)_: `display.text-stream`, `display.tile-text`, `input.controller`, `input.keyboard-text`, `program.bundle`, `program.gba`, `program.rom`, `program.story`, `program.world`, `step.frame`, `step.instruction`, `step.turn`, `storage.memory-card`, `storage.snapshot`, `storage.sram`.
- **13 `PlatformModule`s**: `Key`, `Screen`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui`, `Line`, `LayoutPure`, `Qr`, `Pdf` (12 default-included) and `AudioOut` (1 default-excluded).
- **2 Client-Side Entries** (`CLIENT_CATALOG_ENTRIES`): `client.file.read` and `client.notify`, appended without altering the legacy host catalog view.

## 4. Comparison to External Capability Models

| Model                    | Enforcement Boundary                                                           | Delegation / Attenuation                                | Primary Difference vs. `id` `wants`                                                 |
| :----------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------ | :---------------------------------------------------------------------------------- |
| **`id` `wants` v1**      | JSON manifest + host route gate (`403 cap_denied`) + runtime provider ceilings | Static per-world ceiling + actor scope (`actor_denied`) | Simple, auditable JSON wire contract; no transitive capability passing yet          |
| **WASI Preview 2 (WIT)** | Static Wasm Component import/export linking                                    | Host passes typed resource handles                      | Compile-time WIT interface binding vs. dynamic JSON `wants` requests                |
| **CapTP / Cap'n Web**    | Connection-scoped import/export object stubs                                   | First-class transitive delegation & promise pipelining  | Eliminates multi-RTT request chains; ideal evolution for `ipc.call` / `portal.send` |
| **Deno Permissions**     | CLI flags (`--allow-net`, `--allow-read`)                                      | Coarse process-wide allowlists                          | Less granular than per-world/per-actor `id` ceilings                                |

- Spec & contract tests: `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, `pkgs/id/crates/id-caps/tests/wants_protocol_contract.rs`, `pkgs/id/crates/id-web/tests/runs_manifest_caps.rs`.
- Open gaps (`#28216`): `pkgs/id/apps/*/app.toml` manifests (382 in tree; `0/382` declare `[capabilities]`, `0/338` in the initial `#28216` audit, while `121/382` declare non-empty `[platforms].permissions`) still lack `[capabilities]` backfill; `pkgs/id/examples/roc-world/ABI.md` is now aligned with `WANTS_PROTOCOL.md` and `catalog.rs` (90 production entries: 77 runtime providers + 13 `PlatformModule`s, 9 `platform.roc` modules, `MAX_LOC_WATCHES = 4`, duplicate-key rejection, `args` object-or-null enforcement, and advisory `"reason"` fields) as well as all 16 `plaza_*` exports in `host/src/host.zig`.

## 5. Open Gaps & Actionable Next Steps (`#28216`)

1. **Manifest Adoption Gap**: `pkgs/id/apps/*/app.toml` files (382 manifests in tree; `0/382` declare `[capabilities]`, `0/338` in the initial `#28216` audit, while `121/382` declare non-empty `[platforms].permissions`) need automated backfill from static `plaza_wants` inspection to unlock pre-spawn enforcement across the catalog.
2. **ABI Alignment Status**: `pkgs/id/examples/roc-world/ABI.md` now aligns with `WANTS_PROTOCOL.md` on the nine `platform.roc` modules, `MAX_LOC_WATCHES = 4`, duplicate-key rejection, `args` object-or-null enforcement, advisory `"reason"` fields, and the 90-entry `PRODUCTION_CATALOG_ENTRIES` summary (77 runtime providers + 13 `PlatformModule`s), with `WANTS_PROTOCOL.md` serving as the canonical full provider catalog.
3. **Future Evolution**: Consider pairing `wants` v1 ceilings with CapTP-style scoped handles for `ipc.call` and `portal.send` so multi-app workflows can attenuate capabilities without widening world ceilings.

## 6. Repository & Protocol References

- Implemented Contract: `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`
- Catalog Implementation: `pkgs/id/crates/id-caps/src/world_caps/catalog.rs`
- Contract Tests: `pkgs/id/crates/id-caps/tests/wants_protocol_contract.rs`, `pkgs/id/crates/id-web/tests/runs_manifest_caps.rs`
- Tracking Issues: `#20785`, `#27664`, `#28215`, `#28216`
