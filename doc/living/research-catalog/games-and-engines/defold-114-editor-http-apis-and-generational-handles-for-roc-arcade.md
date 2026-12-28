# Defold 1.14 Editor HTTP APIs, Automation Bridge & Generational Handles for ROC Arcade

- **Slug**: `defold-114-editor-http-apis-and-generational-handles-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r2` (promoted primary-source research article)
- **Last Researched**: `2026-12-27`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Defold 1.13.0 to 1.14.2 & LÖVE 12.0 (Late-2026 Refresh)](./defold-113-to-114-and-love-12-late-2026-refresh.md)

## 1. Executive Summary

Defold's 2026 editor and runtime automation trajectory (`1.13.1` through `1.14.3`) provides a concrete reference architecture for how a lightweight game engine can expose deterministic, agent-friendly local HTTP/OpenAPI inspection and desktop video capture without bloating release builds. Rather than embedding ad-hoc IPC sockets or brittle GUI automation, Defold splits automation across two clean surfaces: (1) a localhost **Editor HTTP API** discovered via `.internal/editor.port` and `/openapi.json` (extended with `--headless` execution in `1.14.3 Beta`), and (2) a debug-only runtime extension (**Automation Bridge**, `defold/extension-automation-bridge`) that exposes scene queries, input injection, PNG screenshots, timeline markers, and built-in desktop H.264 MP4 recording (available on desktop debug engines starting in Defold `1.14.1`) while validating runtime element identities to raise `engine.StaleElementError` on reused IDs.

For the **ROC Arcade** program (`doc/roc-arcade-program/`), adopting this exact separation—a minimal flag-gated localhost OpenAPI debug host, optional debug-only framebuffer H.264/PNG capture, generational entity handles in shared Roc gameplay libraries, and content-hashed WebAssembly cartridge manifests—directly solves deterministic CI verification, coding-agent playtesting, stale-handle bugs, and browser cache skew across desktop, web/Wasm, and Android hosts.

## 2. Architecture, History & Evolution

### 2.1 Defold Editor HTTP API Evolution (`1.13.1` → `1.14.3`)

- **Port discovery and live OpenAPI contract**: Whenever a Defold project is open, the editor starts a local HTTP server and writes its ephemeral port to `.internal/editor.port`. Clients fetch `http://localhost:<port>/openapi.json` as the live source of truth for available endpoints ([Defold Editor HTTP API Manual](https://defold.com/manuals/editor-http-api/)).
- **Scene preview rendering (`1.13.1`, August 2026)**: Defold `1.13.1` introduced `GET /preview/{path}?width=1280&height=720`, rendering static scene/resource previews to PNG directly from the editor, alongside non-modal `editor.ui.dialog` windows, an `image` module for editor extensions, SDL gamepad database support, and idle macOS CPU reductions (`8–12%` down to `3–6%`) ([Defold 1.13.1 Release Notes](https://forum.defold.com/t/defold-1-13-1-has-been-released/83156)).
- **Explicit per-command OpenAPI paths (`1.13.2`)**: Starting in `1.13.2`, Defold moved commands onto dedicated OpenAPI paths—including `/command/compile`, `/command/run`, `/command/clean-build`, `/command/build-html5`, `/command/debugger-start`, and `/command/hot-reload`—which block until completion and return structured `{success, issues}` payloads; `/command/build` remains a deprecated alias for `/command/run` ([Defold Editor HTTP API Manual](https://defold.com/manuals/editor-http-api/)).
- **Headless editor mode (`1.14.3 Beta`, December 2026)**: Defold `1.14.3 Beta` added `--headless /path/to/game.project`, allowing CI pipelines and local agents to build, bundle, run editor scripts, and edit/save resources over the HTTP API without requiring a graphical display server, alongside GPU frustum culling and indirect rendering (`#13524`) ([Defold 1.14.3 Beta Release Notes](https://forum.defold.com/t/defold-1-14-3-beta/83715)).

### 2.2 Runtime Inspection & Built-In Debug MP4 Recording (`extension-automation-bridge`)

Static `/preview/{path}` endpoints only render editor-time resources without dynamic objects, physics state, or runtime post-processing. Defold solves live runtime inspection via the official debug-only native extension [`defold/extension-automation-bridge`](https://github.com/defold/extension-automation-bridge) ([Automation Bridge Forum Thread](https://forum.defold.com/t/automation-bridge-for-defold/83094)):

- **Debug-only compile boundary**: The bridge is stripped completely from release builds so production binaries carry zero HTTP server attack surface or recorder overhead.
- **Structured runtime control**: Exposes a localhost HTTP API plus Python client helpers (`element()`, `elements()`, `click()`, `drag()`, `key()`, `type_text()`) for querying scene/GUI nodes, injecting normalized input, taking runtime screenshots, adding timeline markers, and exchanging structured state over a Lua channel.
- **Built-in H.264 MP4 capture (`1.14.1+`)**: Desktop debug engines from Defold `1.14.1` support an H.264 MP4 recorder directly through Automation Bridge, allowing automated test runs and coding agents to emit short attract-mode previews or bug-repro clips without external OS screen recorders ([`defold/extension-automation-bridge`](https://github.com/defold/extension-automation-bridge)).
- **Runtime identity verification (`v2.1.0`)**: Passing an `Element` handle to `click()` or `drag()` verifies its runtime identity; if the underlying slot/ID was recycled, the wrapper raises `engine.StaleElementError` instead of dispatching input to an unrelated object ([Automation Bridge Forum Thread](https://forum.defold.com/t/automation-bridge-for-defold/83094)).

## 3. Mechanics, Protocols & State Models for ROC Arcade

### 3.1 Minimal Authenticated Localhost OpenAPI Debug Contract

Mirroring Defold's split between static/build operations and live runtime control, ROC Arcade's desktop and headless debug hosts should expose an opt-in HTTP surface gated behind `--debug-http` (bound strictly to `127.0.0.1:<ephemeral-port>` with a per-session bearer token written alongside the port file in `.internal/roc-arcade-debug.json` with `0600` permissions):

| Endpoint          | Method | Purpose                             | Deterministic Contract                                              |
| ----------------- | ------ | ----------------------------------- | ------------------------------------------------------------------- |
| `/openapi.json`   | `GET`  | Live schema discovery               | Self-describing OpenAPI 3.1 contract; agents read this first        |
| `/v1/state`       | `GET`  | Inspect tick, seed, entity summary  | Read-only JSON snapshot at deterministic frame boundary             |
| `/v1/step`        | `POST` | Advance fixed-timestep simulation   | Accepts `{frames, inputs[]}`; returns `{tick, hash, events}`        |
| `/v1/input`       | `POST` | Queue normalized input events       | Validates key/gamepad names; rejects unknown tokens before queueing |
| `/v1/capture/png` | `POST` | Framebuffer PNG snapshot            | Captures exact post-step framebuffer without OS compositor lag      |
| `/v1/capture/mp4` | `POST` | Start/stop desktop debug H.264 clip | Debug-only; bounded max duration/FPS to cap CI disk usage           |

### 3.2 Generational Entity Handles in Shared Roc Libraries

In pure functional Roc game cartridges (where state transitions are `State, Input -> State`), flat integer IDs (`U32`) reused across entity spawns create ABA bugs: a projectile, AI target, or automation test holding `id = 7` silently hits a newly spawned entity after the original dies.

A **generational handle** packs `{ index : U32, generation : U32 }` (or a `U64` bit-packed equivalent) paired with a slot-table `List (Slot a)` where each slot stores `{ generation : U32, value : [Occupied a, Free] }`:

1. **Allocation**: Pops a free slot index, keeps its current `generation`, marks it `Occupied`, and returns `{ index, generation }`.
2. **Lookup / Mutation**: Checks `slot.generation == handle.generation` and `Occupied`; mismatches return `Err StaleHandle` cleanly—mirroring Automation Bridge's `StaleElementError` at the data-structure level.
3. **Deallocation**: Marks the slot `Free` and increments `slot.generation` (wrapping safely on `U32` overflow, or retiring the slot if `generation == U32.max` in long-lived sessions).
4. **Deterministic serialization**: Because slots live in a dense `List`, state snapshots for `/v1/state` and rollback netcode serialize deterministically without hash-map iteration order nondeterminism.

### 3.3 Content-Hashed Web Cartridge Archives

Browser hosts serving `.wasm` cartridges plus asset packs under static filenames (`game.wasm`, `assets.pak`) suffer from torn updates when a cached HTML/JS host loads a newer Wasm binary (or vice versa). ROC Arcade's web build pipeline should emit immutable content-addressed filenames (`<slug>.<sha256-12>.wasm`, `<slug>.<sha256-12>.assets.bin`) referenced by a short-TTL or `no-cache` JSON cartridge manifest (`manifest.json` with `Cache-Control: no-cache` and SRI `integrity: "sha256-..."` hashes), while serving the hashed payloads with `Cache-Control: public, max-age=31536000, immutable`.

## 4. Trade-Offs, Failure Modes & Performance Considerations

- **Security boundary on localhost**: Unauthenticated localhost debug servers are vulnerable to DNS rebinding and cross-origin local-network requests from malicious browser tabs. Requiring a random per-launch `Authorization: Bearer <token>` header plus strict `Host` validation mitigates CSRF/rebinding while keeping local agent scripts trivial.
- **Encoder dependency bloat**: Linking an in-process software H.264 encoder into every desktop binary increases build times and licensing complexity (GPL vs. MIT/BSD). Preferring OS hardware/platform encoders (or spawning an optional debug-only helper/pipe when `--record-mp4` is enabled) keeps the core Rust/Zig/Roc host lean and avoids shipping video codecs in release artifacts.
- **Generational slot-table memory high-water mark**: Dense generational arrays never shrink automatically after a transient entity spike (e.g., bullet-hell particle bursts). Separating transient VFX particles (ring buffer, no handles needed) from gameplay entities (generational handles) prevents slot-table bloat.
- **Cross-platform / Wasm / Android implications**:
  - **Desktop (Linux/macOS/Windows)**: Full `--debug-http`, headless software/offscreen framebuffer stepping, and optional MP4 capture.
  - **Wasm/Browser**: Cannot open a localhost TCP listener; expose the identical OpenAPI command payload schema over `window.__rocDebug` / `postMessage` for Playwright-driven CI so test scripts share one JSON protocol across desktop and web.
  - **Android**: Restrict debug bridge behind `adb forward tcp:...` loopback binding only in debuggable builds, never in release APKs.

## 5. Evidence Classification

- **Verified Facts**:
  - Defold's editor writes its local HTTP server port to `.internal/editor.port`, serves `/openapi.json` as the live contract, moved commands to per-command paths (`/command/compile`, `/command/run`, etc.) in `1.13.2`, and added `/preview/{path}` in `1.13.1` ([Defold Editor HTTP API Manual](https://defold.com/manuals/editor-http-api/), [Defold 1.13.1 Release Notes](https://forum.defold.com/t/defold-1-13-1-has-been-released/83156)).
  - Defold `1.14.3 Beta` introduced `--headless /path/to/game.project` for running builds, editor scripts, and HTTP API edits without a display ([Defold 1.14.3 Beta Release Notes](https://forum.defold.com/t/defold-1-14-3-beta/83715)).
  - `defold/extension-automation-bridge` is an official debug-only extension supporting runtime scene queries, input injection, screenshots, H.264 MP4 recording on desktop debug engines from Defold `1.14.1`, and `engine.StaleElementError` identity verification in `v2.1.0` ([`defold/extension-automation-bridge`](https://github.com/defold/extension-automation-bridge), [Automation Bridge Forum Thread](https://forum.defold.com/t/automation-bridge-for-defold/83094)).
- **Vendor / Upstream Claims**:
  - Defold `1.13.1` release notes report idle macOS editor CPU dropping from `8–12%` to `3–6%` ([Defold 1.13.1 Release Notes](https://forum.defold.com/t/defold-1-13-1-has-been-released/83156)).
  - Community reports on the Defold forum state Automation Bridge `2.0.2+` replaced custom LLM-agent game-testing harnesses for production game workflows ([Automation Bridge Forum Thread](https://forum.defold.com/t/automation-bridge-for-defold/83094)).
- **Speculation / Open Engineering Questions**:
  - Exact frame-capture latency overhead of inline H.264 encoding vs. raw PNG frame sequences in ROC Arcade's Rust/Wasm host has not yet been benchmarked on target CI runners.
  - Whether ROC Arcade should standardize a single `U64` opaque generational handle across all 298 games or expose typed phantom handles (`Handle Enemy`, `Handle Projectile`) in the shared Roc prelude needs a prototype validation pass.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Roc` / ROC Arcade (`doc/roc-arcade-program/`)**: Adopting a flag-gated localhost OpenAPI debug host (`/openapi.json`, `/v1/step`, `/v1/capture/png`, `/v1/capture/mp4`) and generational entity handles gives all 298 arcade titles a uniform, deterministic CI harness and agent-accessible visual verification loop.
- **`Launchpad`**: Content-hashed Wasm cartridge bundles (`manifest.json` + immutable `.wasm`/asset blobs) align directly with Launchpad's static edge hosting and cache-invalidation model so players never hit mismatched host/cartridge versions.
- **`Super` & `id`**: The same bearer-authenticated localhost OpenAPI debug pattern can be reused for local UI/canvas regression testing in `Super` and `id` desktop/web shells without leaking debug hooks into production builds.
- **`Fleet`**: Headless debug execution (`--headless` equivalent) enables `Fleet` CI workers to run automated smoke tests and render attract-mode preview thumbnails on Linux containers with zero X11/Wayland display dependency.

## 7. Primary Citations & Cross-Links

- [Defold Editor HTTP API Manual](https://defold.com/manuals/editor-http-api/)
- [Defold 1.13.1 Release Notes — Defold Forum](https://forum.defold.com/t/defold-1-13-1-has-been-released/83156)
- [Defold 1.14.1 Release Notes — Defold Forum](https://forum.defold.com/t/defold-1-14-1-has-been-released/83487)
- [Defold 1.14.3 Beta Release Notes — Defold Forum](https://forum.defold.com/t/defold-1-14-3-beta/83715)
- [`defold/extension-automation-bridge` — GitHub](https://github.com/defold/extension-automation-bridge)
- [Automation Bridge for Defold — Defold Forum](https://forum.defold.com/t/automation-bridge-for-defold/83094)
- Related catalog entry: [Defold 1.13.0 to 1.14.2 & LÖVE 12.0 (Late-2026 Refresh)](./defold-113-to-114-and-love-12-late-2026-refresh.md)
