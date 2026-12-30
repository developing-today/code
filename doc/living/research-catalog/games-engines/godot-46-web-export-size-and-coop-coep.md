---
slug: godot-46-web-export-size-and-coop-coep
title: "Godot 4.6 Web Exports on Cloudflare Pages: Size Budgets, MIME Headers & COOP/COEP Threading"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-06-28"
related_items:
  - godot-45-46-wasm-simd-jolt-web-export-2026.md
  - ../crosscutting/latency-ladder.md
---

# Godot `4.6` Web Exports on Cloudflare Pages: Size Budgets, MIME Headers & `COOP`/`COEP` Threading

- **Tracking**: `Refs #28437`, `Refs #20785`
- **Status**: `r2` (Promoted Deep Dive)
- **Last Researched**: `2026-12-28`

## 1. Executive Summary

Deploying **Godot `4.5`–`4.6`** WebAssembly exports (building on [Godot `4.5`–`4.6`'s default Wasm SIMD Web exports](godot-45-46-wasm-simd-jolt-web-export-2026.md)) on **Cloudflare Pages / Workers** or inside embedded iframes (such as **Discord Activities**) hinges on two strict browser constraints: serving `.wasm` binaries with exact `Content-Type: application/wasm` + compression headers, and deciding between **single-threaded** exports (zero cross-origin isolation headers required) vs. **multi-threaded (`SharedArrayBuffer`)** exports that require **Cross-Origin Isolation** (`COOP` + `COEP`) across the entire ancestor document chain ([web.dev — Make your website cross-origin isolated](https://web.dev/articles/coop-coep); [Godot Docs — Exporting for the Web](https://docs.godotengine.org/en/latest/tutorials/export/exporting_for_web.html)).

For `developing-today/code`, this analysis resolves the starter draft's cold-load and iframe questions: **single-threaded Wasm + SIMD128** is the resilient default for embedded iframes (including Discord Activities where non-isolated parent frames strip `SharedArrayBuffer`) and Safari/iOS compatibility, whereas **COOP/COEP-isolated Cloudflare Pages routes** should be reserved for standalone top-level tabs that explicitly need Emscripten pthreads and accept `COEP: require-corp` or `COEP: credentialless` subresource rules.

## 2. Architecture, Headers & Browser Isolation State Model

### 2.1 Cross-Origin Isolation & `SharedArrayBuffer` Mechanics

Following the Spectre/Meltdown side-channel mitigations, modern browsers (Chromium 92+ on desktop, Android Chrome 88+, Firefox, WebKit/Safari) gate `SharedArrayBuffer` (required by Emscripten pthreads / Godot threaded Web exports), `performance.measureUserAgentSpecificMemory()`, and high-resolution timers behind `self.crossOriginIsolated === true` ([web.dev — COOP/COEP](https://web.dev/articles/coop-coep)). Achieving cross-origin isolation requires two response headers on the **top-level HTML document** (not merely on `.wasm` or CDN assets):

| Header                                               | Recommended Value  | Operational Effect & Subresource Constraint                                                                                                                                                                                                       |
| ---------------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Cross-Origin-Opener-Policy` (`COOP`)                | `same-origin`      | Isolates the browsing context group from cross-origin popups/windows (`window.opener` severed)                                                                                                                                                    |
| `Cross-Origin-Embedder-Policy` (`COEP`)              | `require-corp`     | Every cross-origin subresource (`<script>`, `<img>`, `<audio>`, `<iframe>`, `importScripts`) must opt in via `Cross-Origin-Resource-Policy: cross-origin` or CORS; otherwise blocked with `blocked:NotSameOriginAfterDefaultedToSameOriginByCoep` |
| `Cross-Origin-Embedder-Policy` (`COEP`, alternative) | `credentialless`   | Loads cross-origin no-CORS resources without credentials (cookies/client certs stripped) so third-party media does not require `CORP`, with browser-compatibility caveats (validate in Chromium, Firefox, and Safari separately)                  |
| `Content-Type` (`.wasm`)                             | `application/wasm` | Required by browsers for streaming WebAssembly compilation (`WebAssembly.compileStreaming`)                                                                                                                                                       |

### 2.2 Cloudflare Pages & Workers Deployment Mechanics

On **Cloudflare Pages**, static response headers are declared in a root `_headers` file (or applied via **Cloudflare Transform Rules -> Modify Response Header** / Workers middleware):

```text
/games/*
  Cross-Origin-Opener-Policy: same-origin
  Cross-Origin-Embedder-Policy: require-corp
  Cross-Origin-Resource-Policy: cross-origin

/games/*.wasm
  Content-Type: application/wasm
```

Key operational rules for Cloudflare Pages/Workers deployments ([GamineAI — Godot Web COOP/COEP Hosting Fix](https://gamineai.com/help/godot-web-export-sharedarraybuffer-coop-coep-hosting-fix); [Cloudflare Pages `_headers` Thread](https://community.cloudflare.com/t/cross-origin-opener-policy-not-working-in-headers/718433)):

- **Top-Level Navigation Rule**: COOP/COEP must be attached to the HTML document (`index.html`) serving the game route; applying headers only to `.wasm`/`.pck` assets leaves `window.crossOriginIsolated === false` and crashes threaded exports with `SharedArrayBuffer is not defined`.
- **Same-Origin Bundling**: Co-locating `.wasm`, `.pck`, `.js`, and audio/font assets on the same Cloudflare Pages origin avoids `require-corp` subresource blocks without needing `credentialless`.
- **Streaming Compilation & Brotli**: Cloudflare serves Brotli-compressed responses over HTTPS when `Accept-Encoding: br` is negotiated; pairing `Content-Type: application/wasm` with Brotli allows browsers to stream-compile the Wasm module while downloading, though `.pck` asset packs still buffer before Godot's virtual filesystem mounts.
- **PWA Service Worker Fallback**: On static hosts that cannot configure custom HTTP response headers, Godot's Progressive Web App export option registers a Service Worker that intercepts requests and injects synthetic COOP/COEP headers on reload — at the cost of a mandatory first-load double-refresh cycle and brittle behavior inside sandboxed iframes ([Godot Engine — Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)).

### 2.3 Discord Activity & Embedded Iframe Constraints

Embedding a Wasm game inside a third-party iframe (such as **Discord Activities**, hosted at `<application_id>.discordsays.com` inside Discord's desktop/web/mobile client) introduces a hard browser invariant ([web.dev — COOP/COEP](https://web.dev/articles/coop-coep); [Discord Developer Docs — Multiplayer Experience](https://docs.discord.com/developers/activities/development-guides/multiplayer-experience)):

- **Entire-Ancestor-Chain Isolation Requirement**: An embedded `<iframe>` can achieve `crossOriginIsolated === true` **only** if (1) the embedding `<iframe>` tag explicitly grants `allow="cross-origin-isolated"`, AND (2) **every ancestor document** up to the top-level frame is also cross-origin isolated. If the host app (e.g., an embedded webview, Telegram in-app browser, or a non-isolated parent page) omits COOP/COEP or `allow="cross-origin-isolated"`, child-frame headers cannot unlock `SharedArrayBuffer`.
- **Discord Proxy Security Boundary**: Discord Activities communicate with the client over the Embedded App SDK RPC protocol and route backend requests through Discord's proxy; servers using proxy authentication must validate `X-Signature-Ed25519`, `X-Signature-Timestamp`, and `X-Discord-Proxy-Payload` before trusting user/guild IDs and return `401` on invalid signatures ([Discord Developer Docs](https://docs.discord.com/developers/activities/development-guides/multiplayer-experience)).
- **Practical Consequence**: Any web game targeting Discord Activities, itch.io without SharedArrayBuffer enabled, or arbitrary blog/portal iframes must ship a **single-threaded WebAssembly build** (with Wasm SIMD128 enabled) so startup never depends on parent-frame isolation.

## 3. History & Evolution (2020–2026)

- **2020–2021 (Spectre Enforcement)**: Chromium 92 restricted `SharedArrayBuffer` to cross-origin isolated pages, breaking early Godot 4.0–4.2 threaded HTML5 exports on standard static hosts ([web.dev — COOP/COEP](https://web.dev/articles/coop-coep)).
- **May 2024 (Godot 4.3 Single-Threaded Web Export)**: Godot 4.3 introduced single-threaded Web exports to eliminate mandatory COOP/COEP headers and resolve long-standing macOS/iOS Web export breakage, though early single-threaded builds suffered audio garbling on low-end/high-FPS devices until Web Audio buffering workarounds matured ([Godot Engine — Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)).
- **June 2025 – 2026 (Godot 4.5–4.6 Default Wasm SIMD128)**: Enabling Wasm SIMD by default delivered `1.37x–2.0x` CPU speedups on Jolt Physics without requiring threads, narrowing the performance gap between single-threaded and threaded web exports while keeping `.wasm` + `.pck` export templates strictly version-locked per minor/patch release (e.g., `4.6.0` templates do not mix across point releases) ([Godot 4.5–4.6 Wasm SIMD Deep Dive](godot-45-46-wasm-simd-jolt-web-export-2026.md); [Strayspark — Godot 4.6 Export Guide (Jun 2026)](https://www.strayspark.studio/blog/godot-46-export-web-android-ios-guide)).

## 4. Trade-Offs, Failure Modes & Cold-Load Size Budgets

### 4.1 Single-Threaded vs. Threaded (`SharedArrayBuffer`) Matrix

| Dimension                            | Single-Threaded + Wasm SIMD128                                 | Multi-Threaded (`SharedArrayBuffer`)                    | Minimalist Rust / Roc Wasm (`id-web`)        |
| ------------------------------------ | -------------------------------------------------------------- | ------------------------------------------------------- | -------------------------------------------- |
| **COOP / COEP Headers Required?**    | No                                                             | Yes (entire ancestor chain)                             | No (unless using Wasm atomics/workers)       |
| **Iframe / Discord Activity Safety** | High (works inside any iframe)                                 | Fragile (fails if parent is not isolated)               | High                                         |
| **Safari / iOS Compatibility**       | Significantly more reliable                                    | Requires separate mobile Safari QA                      | High (minimal runtime surface)               |
| **Audio Glitch Risk**                | Higher if main thread stalls >16 ms                            | Lower (audio/physics offloaded to worker)               | Low when paired with AudioWorklet            |
| **Cold-Load Payload Footprint**      | Multi-MB Godot `.wasm` + `.pck` (even after size optimization) | Multi-MB Godot `.wasm` + `.pck` + worker spawn overhead | Tens to low hundreds of KB Brotli-compressed |

### 4.2 Common Failure Modes

- **Silent Subresource Blocking Under `COEP: require-corp`**: Adding COOP/COEP fixes `SharedArrayBuffer` while silently breaking external fonts, analytics, avatar CDNs, or OAuth popups (`window.opener` becomes `null` under `COOP: same-origin`, as seen in smart-wallet/OAuth popup flows).
- **Missing `application/wasm` MIME Type**: Forces browsers out of streaming compilation into slower full-buffer fallback or outright module load rejection.
- **Mobile Safari Divergence**: Safari's cross-origin isolation, WebGL2 context loss, and AudioContext resume policies diverge from desktop Chromium; every release requires an explicit iOS Safari smoke test ([GamineAI Hosting Fix](https://gamineai.com/help/godot-web-export-sharedarraybuffer-coop-coep-hosting-fix)).
- **Version-Mismatched Export Templates**: Exporting with mismatched Godot 4.6.x templates produces subtle runtime JS/Wasm loader mismatches ([Strayspark Godot 4.6 Guide](https://www.strayspark.studio/blog/godot-46-export-web-android-ios-guide)).

## 5. Cross-Platform, Wasm & Android Implications

- **Unified Wasm Hosting Contract**: Whether a browser build comes from Godot 4.6, Emscripten C++, or Rust/Roc (`wasm32-unknown-unknown`), Cloudflare Pages/Workers should standardize on `Content-Type: application/wasm`, immutable hashed asset caching (`Cache-Control: public, max-age=31536000, immutable`), and per-route COOP/COEP opt-in rather than global site-wide `require-corp` that breaks OAuth popups and third-party embeds.
- **Android / iOS Contrast**: Native Android exports (Godot 4.6 requires **JDK 17** and Android SDK command-line tools; native Rust/Zig builds enforce 16 KB ELF page alignment) and iOS exports (requiring macOS + Xcode) have zero COOP/COEP overhead, reinforcing that web builds optimize for instant reach and demos while native shells own sustained frame-pacing budgets ([Latency Ladder](../crosscutting/latency-ladder.md)).

## 6. Evidence Quality & Claim Separation

- **Verified Facts**:
  - `SharedArrayBuffer` requires `Cross-Origin-Opener-Policy: same-origin` plus `Cross-Origin-Embedder-Policy: require-corp` (or `credentialless`) across the top-level document and entire iframe ancestor chain with `allow="cross-origin-isolated"`, verified via `self.crossOriginIsolated` ([web.dev — COOP/COEP](https://web.dev/articles/coop-coep)).
  - Godot 4.3 introduced single-threaded Web exports (fixing Apple/macOS/iOS issues while exposing main-thread audio sensitivity) and a PWA Service Worker COOP/COEP workaround ([Godot Engine — Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)).
  - Discord Activities run inside iframes at `<application_id>.discordsays.com` and require Ed25519 signature validation on proxy-authenticated headers ([Discord Developer Docs](https://docs.discord.com/developers/activities/development-guides/multiplayer-experience)).
  - Godot 4.6 Web exports require exact template version parity and JDK 17 for companion Android Gradle exports ([Strayspark — Godot 4.6 Export Guide](https://www.strayspark.studio/blog/godot-46-export-web-android-ios-guide)).
- **Vendor / Community Claims**:
  - Community guides report `COEP: credentialless` resolves third-party CDN asset breakage without `CORP` headers, but browser parity (especially Safari/WebKit) remains uneven and must be verified per target browser matrix.
- **Speculation / Open Validation Items**:
  - Exact Brotli-compressed cold-start delta (TTI / first playable frame) between a stripped Godot 4.6 `.wasm` + `.pck` export and `developing-today/code`'s slim Rust/Roc Wasm arcade carts on Cloudflare Pages has not yet been benchmarked head-to-head in our CI harness.

## 7. Concrete Relevance to `developing-today/code`

| Surface               | Concrete Engineering Action                                                                                                                                                                                                                                                                                                                    |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id`**              | Keep `id-web` arcade shells **single-threaded + Wasm SIMD128** by default so games boot cleanly inside Discord Activities, portals, and mobile Safari without fragile parent-frame COOP/COEP dependencies; scope `COOP`/`COEP` headers strictly to dedicated standalone threaded routes in Cloudflare Pages `_headers`.                        |
| **`Roc`**             | Lean into Roc + slim Rust Wasm builds for the ROC Arcade Catalog: avoiding a multi-megabyte general-purpose engine `.wasm`/`.pck` payload keeps cold-load budgets an order of magnitude smaller than Godot Web exports while preserving deterministic simulation.                                                                              |
| **`Launchpad`**       | Add a Cloudflare Pages/Workers header & payload CI check that verifies `Content-Type: application/wasm`, Brotli-compressed byte budgets, and `window.crossOriginIsolated` expectations (asserting `false`-safe boot for iframe builds and `true` only on explicitly tagged threaded routes).                                                   |
| **`Super` & `Fleet`** | Isolate any `COOP: same-origin` / `COEP: require-corp` game subpaths away from `Super` OAuth/login routes so `window.opener` popup flows and third-party telemetry/media assets are never broken by global isolation headers; validate Discord Activity proxy Ed25519 headers on `Fleet` edge workers when hosting embedded multiplayer rooms. |

## 8. Primary Citations

1. [Godot Docs (`latest` / `4.6`) — Exporting for the Web](https://docs.godotengine.org/en/latest/tutorials/export/exporting_for_web.html)
2. [Godot Engine — Progress Report: Web Export in 4.3 (Single-Threaded & PWA COOP/COEP)](https://godotengine.org/article/progress-report-web-export-in-4-3/)
3. [web.dev — Make your website "cross-origin isolated" using COOP and COEP](https://web.dev/articles/coop-coep)
4. [Strayspark — How to Export Godot 4.6 Games to Web, Android, and iOS (Jun 2026)](https://www.strayspark.studio/blog/godot-46-export-web-android-ios-guide)
5. [GamineAI — Godot Web SharedArrayBuffer Error: COOP/COEP Hosting Fix](https://gamineai.com/help/godot-web-export-sharedarraybuffer-coop-coep-hosting-fix)
6. [Discord Developer Platform — Activities Multiplayer Experience & Proxy Header Validation](https://docs.discord.com/developers/activities/development-guides/multiplayer-experience)
7. [Cloudflare Community — Cross-Origin-Opener-Policy in Cloudflare Pages `_headers`](https://community.cloudflare.com/t/cross-origin-opener-policy-not-working-in-headers/718433)

## Change Log

- `r1` (2026-12-21): Starter draft capturing Godot 4.6 Cloudflare Pages header and iframe questions.
- `r2` (2026-12-28): Promoted to full deep dive covering COOP/COEP (`require-corp` vs. `credentialless`), Cloudflare Pages `_headers` mechanics, single-threaded vs. `SharedArrayBuffer` trade-offs, Discord Activity iframe ancestor-chain and proxy constraints, claim separation, and `id`/`Roc`/`Launchpad`/`Super`/`Fleet` guidance.
