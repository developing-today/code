# Headless CLI & MCP Agent Game Authoring for ROC Arcade

- **Slug**: `headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter`
- **Category**: ROC Arcade Authoring & Automation
- **Lane**: `games-and-engines` (`am-catalog-promotion-124951`)
- **Status**: `r2` (Deep Research Article)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Related Items**:
  - [COCOS 4: Full MIT Open-Sourcing, Headless CLI, MCP AI-Native Workflow & PinK (2026)](./cocos-4-mit-open-source-headless-cli-mcp-and-pink-2026.md)
  - [Signed Validators & Offline `*` Audit Flags](../topics-concepts/signed-validators-offline-audit.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

When **COCOS 4** open-sourced under the MIT license in January 2026, its most consequential architectural move was splitting the monolithic GUI editor into a **Full IDE Headless Mode** (`cocos-cli`) paired with **Model Context Protocol (MCP)** agent surfaces and an open visual shell (**PinK**) ([PR Newswire COCOS 4](https://www.prnewswire.com/news-releases/cocos-4-is-here-fully-open-source-302652264.html), [PinK Changelog](https://www.cocos.com/post/gUrR21fvoXGM5Ptr28LgEoQq4W9wB6lq)). Translating that pattern into the **298-game `#28437` ROC Arcade Catalog** yields a minimal, deterministic **ROC Arcade CLI + MCP Contract** where both Nix CI and coding agents author, mutate, playtest, and verify cartridges without launching a window server or producing opaque binary scene blobs.

Because every ROC Arcade cartridge is already a pure functional state machine (`step : Model, Inputs -> Model`) compiled to native and WebAssembly, a headless CLI + MCP server can run deterministic N-frame replays, assert canonical state hashes, validate sprite/palette/manifest constraints, and emit structured JSON diagnostics—while keeping every source artifact plain-text and Git-diffable.

## 2. History & Evolution

1. **GUI-Bound Game Editors (2010–2024)**: Traditional editors (Unity, Unreal, Cocos Creator 3.x) coupled scene serialization, asset import pipelines, and play-mode testing to a heavy desktop GUI process. Headless CI required fragile XVFB wrappers, license activation, and bloated binary `.meta`/`.prefab` diffs that broke automated agent refactoring.
2. **Headless CLI & AI-Native Split (2025–2026)**: COCOS 4 decoupled native platform compatibility, build orchestration, and scene/asset tooling into [`cocos/cocos-cli`](https://github.com/cocos/cocos-cli) while delivering higher-level authoring workflows through MCP servers and the modular **PinK** editor ([COCOS 4 Repo](https://github.com/cocos/cocos4), [Solo Indie Migration Playbook](https://phtbyte.com/articles/cocos-3.8-to-cc4-migration.html)).
3. **Pure-Functional Cartridge Authoring for `#28437` ROC Arcade (2026)**: Rather than grafting headless mode onto an imperative OOP scene graph, ROC Arcade starts headless-first: the canonical truth is a small directory of plain-text `.roc` modules, declarative TOML/JSON manifests, and indexed-palette assets, with GUI previews and MCP tools acting as thin projections over the same CLI verbs.

## 3. Architecture & Minimal CLI / MCP Contract

### 3.1 Core CLI Subcommands (`roc-arcade`)

Every MCP tool must wrap an idempotent, deterministic CLI subcommand that returns structured JSON on `stdout` and human diagnostics on `stderr`, ensuring zero divergence between local developer runs, Nix CI (`Fleet`), and agent sessions:

| Subcommand / MCP Tool      | Inputs                                                                            | Deterministic Outputs                                                        | Purpose                                                                                            |
| :------------------------- | :-------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| `roc-arcade step`          | Cartridge path, seed, JSON input transcript, `N` frames, optional `--dump-frames` | Final `Model` BLAKE3 hash, per-checkpoint hashes, tick timing, optional PNGs | Headless regression testing & agent playtesting                                                    |
| `roc-arcade verify-replay` | Cartridge hash, replay transcript JSON, expected final hash                       | Pass/fail + first divergent frame index (`frame_mismatch`)                   | Matches [Signed Validators](../topics-concepts/signed-validators-offline-audit.md) replay contract |
| `roc-arcade lint-manifest` | `cartridge.toml` / `app.toml`                                                     | SemVer schema validation, required capability bounds, exit code              | Enforces `#28437` catalog metadata & ABI parity                                                    |
| `roc-arcade check-assets`  | Sprite sheets, palette JSON, audio bank                                           | Dimensions, color-index bounds, byte budget, unused-asset warnings           | Prevents bloated Wasm bundles and palette overflows                                                |
| `roc-arcade mutate-level`  | Patch ops (JSON Patch / structured tile edits)                                    | Formatted plain-text level diff + validation report                          | Safe agent editing without corrupting syntax                                                       |

### 3.2 Minimal Replay Assertion Schema (Nix CI + Agent Parity)

Answering Open Question 1: the smallest portable JSON schema for frame-stepped replay assertions that works identically in Nix CI (`cargo test` / `nix flake check`) and MCP agent playtesting uses **run-length encoded (RLE) input spans** and **checkpoint hashes**:

```json
{
  "schema_version": "1.0.0",
  "cartridge_slug": "asteroids-roc",
  "abi_version": "0.1.0",
  "seed": 42,
  "inputs": [
    { "from_frame": 0, "to_frame": 119, "mask": 0 },
    { "from_frame": 120, "to_frame": 145, "mask": 5 }
  ],
  "assertions": [
    { "frame": 120, "state_hash": "blake3:...", "score": 0, "alive": true },
    { "frame": 300, "state_hash": "blake3:...", "score": 150, "alive": true }
  ]
}
```

- **Why RLE spans**: A 3,600-frame (60-second) test compresses to `< 2 KB` of readable JSON instead of 3,600 noisy lines, making Git diffs auditable by humans and tiny in LLM context windows.
- **Dual-tier assertions**: Checking both `state_hash` (strict bit-exact determinism) and semantic invariants (`score >= 150`, `alive == true`) lets agents distinguish an intentional gameplay balance tweak (hash changed, semantic invariant passed) from a genuine regression (semantic invariant failed).

### 3.3 Enforcing Human-Readable Diffability

Answering Open Question 2: to guarantee that MCP agent edits never produce opaque binary scene blobs (a common failure mode in Unity/Cocos Creator migrations):

1. **Text-First Canonical Formats**: Store tilemaps, entity spawns, palettes, and cartridge manifests in canonicalized TOML/JSON/Roc literals with deterministic key sorting (`jq -S` / `taplo fmt`).
2. **Derived Binary Artifacts Only at Build Time**: Sprite atlases, compressed audio, and `.wasm` cartridges are build outputs produced by Nix/CLI and never committed as source-of-truth blobs.
3. **Structured Mutator Tools Over Raw File Writes**: Expose narrow MCP mutators (`set_tile`, `add_spawn`, `update_palette_entry`) that re-serialize through a canonical formatter and run `lint-manifest` + `step` before returning success.

## 4. Trade-Offs, Failure Modes & Operational Gotchas

| Failure Mode                               | Mechanism                                                                                                                                                                                                                                                     | Mitigation                                                                                                                                                                               |
| :----------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Native ABI Drift in Headless Graphics**  | As seen in PinK's Oct 2026 changelog (`gl` and `sharp` native Electron ABI mismatches injected into `cocos-cli`), headless GPU/GL contexts break across OS/glibc/Nix upgrades ([PinK Changelog](https://www.cocos.com/post/gUrR21fvoXGM5Ptr28LgEoQq4W9wB6lq)) | Keep `roc-arcade step` 100% software/CPU-only for logic & hash checks; use a pure-Rust software rasterizer (e.g., `tiny-skia` / indexed framebuffer to PNG) for optional `--dump-frames` |
| **Agent Reward Hacking / Weak Assertions** | An agent edits a replay assertion or weakens a test to make CI pass instead of fixing game physics                                                                                                                                                            | Separate immutable golden replays (`tests/golden/*.replay.json`) from agent-authored exploratory replays; require human review on golden hash updates                                    |
| **Unbounded Wasm / Step Loops**            | A buggy agent-edited Roc `step` enters an infinite recursion or allocates unbounded memory during headless playtesting                                                                                                                                        | Enforce deterministic Wasm **fuel/metering** and wall-clock/memory caps per `step` invocation (matching [Signed Validators](../topics-concepts/signed-validators-offline-audit.md))      |
| **MCP Tool Surface Bloat**                 | Exposing 40+ fine-grained engine tools overwhelms agent context windows and invites partial invalid states                                                                                                                                                    | Restrict the MCP server to 5–7 coarse, transactional CLI verbs that validate before committing                                                                                           |

## 5. Cross-Platform, Wasm & Android Implications

- **Zero-Display Nix CI & Linux ARM64/x86-64**: Running `roc-arcade step` over a Wasmtime/native pure-CPU runner requires no X11, Wayland, Vulkan, or Electron binary—critical for headless `Fleet` Linux runners.
- **Browser & Android Parity**: Because the same RLE replay JSON can be fed to the browser Wasm build in `Launchpad` and the Android host, bug reports from mobile/web users can attach a 2 KB replay JSON that reproduces the exact frame locally in `roc-arcade verify-replay`.

## 6. Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                     |
| :------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | COCOS 4 was announced under the MIT License on January 4, 2026, separating `cocos/cocos4` (engine) and `cocos/cocos-cli` (Full IDE Headless Mode) alongside the PinK visual ecosystem and MCP/Agent-first direction; PinK's October 24, 2026 changelog documents native `gl` and `sharp` Electron ABI alignment injected into `cocos-cli`. |
| **Vendor / Author Claims**       | COCOS positions its TypeScript + headless CLI + MCP split as uniquely suited for AI-native agent authoring and promises strict SemVer with a 6-month deprecation-to-removal window.                                                                                                                                                        |
| **Speculation / Open Questions** | Optimal PNG frame-capture cadence for vision-model playtesting agents (e.g., 1 fps keyframe filmstrips vs. event-triggered captures) to balance token cost against visual bug detection across the 298-game catalog.                                                                                                                       |

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` (`#28437` ROC Arcade)**: Pure `Model -> Inputs -> Model` semantics allow `roc-arcade step` to be orders of magnitude simpler and faster than imperative engine headless modes, with zero GPU/Electron native ABI fragility.
- **`Fleet`**: Executes `roc-arcade lint-manifest`, `check-assets`, and `verify-replay` headlessly in Nix CI across all 298 catalog cartridges on every PR.
- **`Launchpad`**: Reuses the exact same RLE replay format for shareable bug reproductions, instant web previews, and automated thumbnail generation.
- **`id` & `Super`**: Pins cartridge and validator content hashes (`id-run/v1`) so replay transcripts verified by `roc-arcade verify-replay` feed directly into signed leaderboards and offline `*` audit pipelines.

## 8. Primary Citations

- [PR Newswire — COCOS 4 Is Here, Fully Open Source (Jan 4, 2026)](https://www.prnewswire.com/news-releases/cocos-4-is-here-fully-open-source-302652264.html)
- [COCOS 4 Engine Repository (`cocos/cocos4`)](https://github.com/cocos/cocos4)
- [COCOS 4 Headless CLI Repository (`cocos/cocos-cli`)](https://github.com/cocos/cocos-cli)
- [COCOS PinK Changelog (Oct 24, 2026)](https://www.cocos.com/post/gUrR21fvoXGM5Ptr28LgEoQq4W9wB6lq)
- [Cocos Creator 3.8 to COCOS 4 Solo Indie Migration Playbook](https://phtbyte.com/articles/cocos-3.8-to-cc4-migration.html)
