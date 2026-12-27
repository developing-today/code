# Deno `2.0`–`2.9.10` & the October 2026 Cloudflare Acquisition: `celld` Self-Hosted `workerd`, Runtime Sunset, JSR Transition & Selection vs. Bun `1.4` and Node.js

- **Domain / Lane**: Languages, Apps & Runtimes (Lane 3)
- **Status**: Living research catalog entry (last verified December 26, 2026)
- **Related Tracking**: `Refs #20785`
- **Primary Relevance to `developing-today/code`**: Guiding JS/TS runtime, CLI tooling, and self-hosted Cloudflare Workers decisions across `launchpad`, `id`, and `fleet` after Cloudflare's October 9, 2026 acquisition of the Deno team—avoiding new bets on the sunsetting `deno` runtime while tracking the high-value Apache 2.0 **`celld` + `workerd`** self-hosted Workers/Durable Objects convergence.

## Executive Summary

On **October 9, 2026**, Ryan Dahl announced that the entire Deno team is joining **Cloudflare**—four months after Cloudflare's June 2026 acquisition of **VoidZero** (Vite, Vitest, Rolldown, and Oxc) ([Wikipedia — Deno](<https://en.wikipedia.org/wiki/Deno_(software)>); [DEV Community — Cloudflare Bought Deno](https://dev.to/max_quimby/cloudflare-bought-deno-you-have-12-months-13ie); [Medium — Cloudflare Gets the Deno Team](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e)). Understanding the **four separate clocks** in that announcement is critical for `developing-today/code`:

1. **Deno Deploy (Hosted Service) → ~6-Month Shutdown (~April 2027)**: Paying customers are offered migration support to **Cloudflare Workers**; free-plan users, Deno KV, Deno Queues, and Subhosting must self-migrate before shutdown ([RocketDevs — Vendor Lock-In Exit Plan](https://rocketdevs.com/blog/vendor-lock-in-exit-plan); [DEV Community — Six-Month Migration Window](https://dev.to/axrisi/cloudflare-workers-and-deno-deploy-the-six-month-migration-window-207h)).
2. **Deno CLI Runtime (`2.9.x`, MIT-Licensed) → 1-Year Maintenance Window (~October 2027)**: The Deno team committed to monthly bug-fix and security releases for one year (`2.9.10` shipped October 21, 2026), after which Cloudflare's team ends active development and leaves the MIT codebase for community maintenance ([Medium](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e); [VersionUpdates](https://versionupdates.com/)).
3. **JSR (JavaScript Registry) → Continues Under Cloudflare**: JSR continues operating, with its infrastructure migrating to Cloudflare ([RocketDevs](https://rocketdevs.com/blog/vendor-lock-in-exit-plan)).
4. **`celld` (Apache 2.0, Rust, `v0.1.0` Aug 5, 2026 → `v0.4.1`) → Merging with `workerd`**: Written by Ryan Dahl and Bert Belder, **`celld`** is a single Rust binary that runs Cloudflare Workers applications directly from an existing `wrangler.json` on your own servers—supporting Workers, **Durable Objects** (each with its own SQLite database replicated to an S3/GCS/Azure bucket with zero separate consensus/control plane), KV, Queues, D1, R2, Workflows, and Cron Triggers. Cloudflare plans to merge `celld` with open-source **`workerd`** (Apache 2.0) to make self-hosted Workers a first-class production target ([Medium](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e); [DEV Community](https://dev.to/max_quimby/cloudflare-bought-deno-you-have-12-months-13ie)).

## JS/TS Runtime Landscape Post-Acquisition (Late 2026)

| Dimension                         | Deno (`2.0`–`2.9.10`)                                                            | Bun (`1.4`, Anthropic)                      | Node.js (`v23`–`v26`)                        | `workerd` + `celld` (Cloudflare)                                     |
| --------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------- | -------------------------------------------- | -------------------------------------------------------------------- |
| **Core Architecture**             | Rust + Google V8                                                                 | Zig → Rust rewrite (`1.4`) + JavaScriptCore | C++ / libuv + Google V8                      | C++ (`workerd`) + Rust (`celld`) + Google V8                         |
| **License**                       | **MIT**                                                                          | **MIT**                                     | **MIT**                                      | **Apache 2.0** (`workerd` & `celld`)                                 |
| **Stewardship & 2027 Outlook**    | **Maintenance-only until ~Oct 2027**; community fork uncertain                   | Active (Anthropic ships Claude Code on Bun) | Active (OpenJS Foundation; multi-vendor)     | Active (Cloudflare core edge + self-hosted Workers strategy)         |
| **Permission Sandbox**            | Flag-based (`--allow-read`, `--allow-net`) + `deno.json` permission sets (`2.5`) | None (full host access by default)          | Native permission model (stable since `v23`) | Strict V8 isolate capability bindings (`wrangler.json`)              |
| **Standalone Binaries / Desktop** | `deno compile --bundle` (`2.9`), `deno desktop` (`2.9`)                          | `bun build --compile`                       | Single Executable Applications (SEA)         | Self-hosted daemon (`celld`) for Workers/DOs                         |
| **Best Fit in Repo**              | **Do not adopt for new projects**; pin only for existing scripts                 | High-speed local JS/TS tooling & CLI        | Boring, stable server/build baseline         | Edge + homelab/Talos self-hosted Workers & DOs (`launchpad`/`fleet`) |

Sources: [Deno Blog](https://deno.com/blog), [Medium — Cloudflare Gets the Deno Team](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e), [DEV Community — Cloudflare Bought Deno](https://dev.to/max_quimby/cloudflare-bought-deno-you-have-12-months-13ie), [RocketDevs](https://rocketdevs.com/blog/vendor-lock-in-exit-plan), [Node.js vs Deno vs Bun 2026](https://dev.to/dataformathub/nodejs-vs-deno-vs-bun-the-ultimate-runtime-guide-for-2026-di).

## Deno `2.0` → `2.9` Technical Evolution (2024–2026)

Even as the standalone runtime enters maintenance mode, its 2025–2026 releases proved out several patterns now converging into Node.js, Vite/Rolldown, and `workerd`:

- **`2.0` (October 9, 2024)**: Full `package.json` and `node_modules` support, `deno install`/`add`/`remove`, workspaces, JSR, and Node-API native addons ([Announcing Deno 2](https://deno.com/blog/v2.0)).
- **`2.2` – `2.4` (Feb – Jul 2025)**: Built-in OpenTelemetry (stabilized in `2.4`), `node:sqlite`, lint plugins, return of `deno bundle`, bytes/text imports, `--preload`, and `deno update` ([Deno Blog](https://deno.com/blog)).
- **`2.5` (October 21, 2025)**: Named permission sets in `deno.json`, test setup/teardown hooks, custom WebSocket headers, and reduced CommonJS wrapper memory ([InfoQ — Deno 2.5](https://www.infoq.com/news/2025/10/deno-2-5-released/)).
- **`2.6` (December 10, 2025)**: `dx` (`npx` replacement), granular permissions, source phase imports, `deno audit`, native source maps, and faster type checking via **`tsgo`** (the Go-based TypeScript 7 compiler) ([Deno Blog](https://deno.com/blog)).
- **`2.7` (February 23, 2026)**: Temporal API, **Windows ARM** support, and npm overrides ([Deno Blog](https://deno.com/blog)).
- **`2.8` (May 21, 2026)**: `import defer`, six package-lifecycle subcommands (`deno transpile`, `deno pack`, `deno bump-version`, `deno ci`, `deno why`, `deno audit fix`), `catalog:` monorepo protocol, framework-aware `deno compile`, **3.66x faster cold npm installs**, and Node.js API compatibility jumping from **42% to 76.4%** ([Deno Blog](https://deno.com/blog); [daily.dev — Deno 2.8](https://daily.dev/posts/wordpress-7-0-ships-ai-connectors-deno-2-8-rewrites-the-cli-toolbox-ebxdnkigq)).
- **`2.9` (May–June 2026, patched to `2.9.10` in Oct 2026)**: **`deno desktop`** for packaging native desktop apps from web tech, first-class migration from npm/pnpm/yarn/Bun, CSS module imports, snapshot & parameterized testing, smaller `deno compile --bundle` binaries, and **Node.js 26 compatibility** ([Deno Blog](https://deno.com/blog); [VersionUpdates](https://versionupdates.com/)).

## Why `celld` + `workerd` Matters More Than the Deno CLI Sunset

The sharpest strategic takeaway from October 2026 is the divergence between **open-source license survival** and **funded maintainer alignment** ([Medium](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e)):

- **Why Deno's runtime sunsets while Bun doesn't**: Both are MIT-licensed, but Anthropic's flagship product (Claude Code) runs on Bun, whereas Cloudflare's Workers platform runs on **`workerd`**. Cloudflare acquired the Deno team to merge **`celld`** (Apache 2.0, Rust) into **`workerd`** (Apache 2.0), turning self-hosted Workers + Durable Objects into an enterprise-grade on-prem/homelab deployment target without a separate consensus cluster.
- **Self-Hosted Durable Objects Caveats**: As of October 2026, `celld` (`v0.4.1`) is still in beta, and Cloudflare's joint announcement explicitly notes current scaling limitations for self-hosted Durable Objects in `workerd` ([RocketDevs](https://rocketdevs.com/blog/vendor-lock-in-exit-plan); [DEV Community](https://dev.to/axrisi/cloudflare-workers-and-deno-deploy-the-six-month-migration-window-207h)). Treat `celld` + `workerd` as a high-priority architecture to prototype on Talos/homelab with R2/Garage S3 backing, not a drop-in replacement for distributed consensus databases yet.
- **Workers Node Compatibility**: For Cloudflare Workers projects with `compatibility_date >= 2026-08-04`, Cloudflare enables `nodejs_compat` and `nodejs_compat_v2` by default—eliminating one of the main historical reasons teams preferred Deno over Workers ([RocketDevs](https://rocketdevs.com/blog/vendor-lock-in-exit-plan)).

## Concrete Guidance for `developing-today/code`

1. **Do NOT introduce new `deno` CLI or Deno Deploy dependencies** in `id`, `launchpad`, or `fleet`. For local/CI JS/TS scripting and web builds, standardize on **Node.js** (stable permission model in `v23+`) or **Bun `1.4`** alongside our **Rolldown `1.0` / Oxc / Vite `8`** and **TypeScript `7` (`tsgo`)** toolchain ([Bun 1.4](./bun-1314-to-14-aug-2026-zig-to-rust-runtime-rewrite-memory-safety-raii-leak-fixes-native-web-streams-and-lto-attribution-for-id-launchpad-and-roc-2026.md); [Rolldown 1.0 & Vite 8](./rolldown-10-oxc-oxlint-tsrs-and-vite-8-2025-2026-rust-bundler-napi-hook-filters-type-aware-linting-wasm-build-and-biome-tradeoffs-for-id-and-launchpad-2026.md); [TypeScript 7](./typescript-7-native-go-compiler-and-71-beta-api-2026.md)).
2. **Track `celld` + `workerd` for Self-Hosted `launchpad` & Homelab**: Running the exact same `wrangler.json` Workers + Durable Objects (with SQLite replicated to S3/R2/Garage) on Talos Linux or homelab nodes via `celld` / `workerd` gives `launchpad` a credible self-hosted exit path from managed Cloudflare Workers ([`workers-rs` & `workerd` ABI](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)).
3. **Skip `deno desktop` in Favor of Tauri 2 / Dioxus / GPUI**: Because `deno` enters maintenance-only mode in October 2027, avoid building native desktop shells on `deno desktop`; stay on **Tauri 2** or pure-Rust **Dioxus / Slint / GPUI** ([Tauri 2](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md); [Dioxus 0.7–0.8](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)).

## Cross-References in This Research Catalog

- [Bun `1.3.14`–`1.4` (Aug 2026): Zig-to-Rust Runtime Rewrite & Memory Safety](./bun-1314-to-14-aug-2026-zig-to-rust-runtime-rewrite-memory-safety-raii-leak-fixes-native-web-streams-and-lto-attribution-for-id-launchpad-and-roc-2026.md) — primary competing all-in-one JS/TS runtime backed by Anthropic.
- [Rolldown `1.0`, Oxc (`oxlint`/`tsrs`) & Vite `8`: Rust Bundler & Toolchain](./rolldown-10-oxc-oxlint-tsrs-and-vite-8-2025-2026-rust-bundler-napi-hook-filters-type-aware-linting-wasm-build-and-biome-tradeoffs-for-id-and-launchpad-2026.md) — VoidZero stack also acquired by Cloudflare in June 2026.
- [`workers-rs` `0.8`–`0.9` & `wasm-bindgen`: `workerd` ABI & Panic Recovery](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md) — Rust-on-`workerd` runtime layer intersecting `celld`.
- [TypeScript `7` Native Go Compiler (`tsgo`) & `7.1` Beta API](./typescript-7-native-go-compiler-and-71-beta-api-2026.md) — adopted in Deno `2.6` for fast type checking.
- [Tauri `2`: Cross-Platform Desktop & Android Capability ACLs](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md) — active desktop alternative to `deno desktop`.
- [Dioxus `0.7`–`0.8-alpha`: Subsecond Hot-Patching & Blitz WGPU Native](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md) — pure-Rust UI alternative.

## Sources

- [Deno Blog — Release Archive (`2.0`–`2.9` & "Deno is joining Cloudflare")](https://deno.com/blog)
- [Deno Blog — Announcing Deno 2 (Oct 2024)](https://deno.com/blog/v2.0)
- [Wikipedia — Deno (Software) (Oct 9, 2026 Cloudflare Acquisition)](<https://en.wikipedia.org/wiki/Deno_(software)>)
- [Medium (Andy G) — Cloudflare Gets the Deno Team: 6 Months for Deploy, 1 Year for Runtime, and `celld` (Oct 26, 2026)](https://medium.com/@andy.a.g/cloudflare-gets-the-deno-team-deno-deploy-gets-six-months-and-the-deno-runtime-one-year-of-fixes-50b79e71999e)
- [DEV Community — Cloudflare Bought Deno. You Have 12 Months (`celld v0.4.1`, VoidZero, Oct 11, 2026)](https://dev.to/max_quimby/cloudflare-bought-deno-you-have-12-months-13ie)
- [RocketDevs — Cloudflare Bought Deno: Vendor Lock-In Exit Plan & `workerd`/`celld` Merger (Oct 16, 2026)](https://rocketdevs.com/blog/vendor-lock-in-exit-plan)
- [DEV Community — Cloudflare Workers and Deno Deploy: The Six-Month Migration Window (Oct 9, 2026)](https://dev.to/axrisi/cloudflare-workers-and-deno-deploy-the-six-month-migration-window-207h)
- [InfoQ — Deno 2.5 Permission Sets and Test API Hooks (Oct 2025)](https://www.infoq.com/news/2025/10/deno-2-5-released/)
- [daily.dev — Deno 2.8 Rewrites the CLI Toolbox (May 2026)](https://daily.dev/posts/wordpress-7-0-ships-ai-connectors-deno-2-8-rewrites-the-cli-toolbox-ebxdnkigq)
- [DEV Community — Node.js vs Deno vs Bun: Runtime Guide for 2026](https://dev.to/dataformathub/nodejs-vs-deno-vs-bun-the-ultimate-runtime-guide-for-2026-di)
- [VersionUpdates — Deno `2.9.10` Release Tracking (Oct 21, 2026)](https://versionupdates.com/)
