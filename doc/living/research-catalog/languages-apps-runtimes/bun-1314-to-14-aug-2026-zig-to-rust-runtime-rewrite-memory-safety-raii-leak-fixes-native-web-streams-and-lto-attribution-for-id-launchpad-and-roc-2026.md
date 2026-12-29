# Bun `1.3.14` → `1.4.0` (Aug 2026): The 535k-Line Zig-to-Rust Runtime Rewrite, RAII Leak/UAF Elimination, Native Web Streams, and LTO Performance Attribution for `id`, `launchpad`, and `Roc`

- **Catalog lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Captured**: 2026-12-26
- **Upstream project**: [Bun](https://bun.com/blog/bun-v1.4) (MIT license; JavaScript/TypeScript full-stack runtime acquired by Anthropic on December 2, 2025)
- **Tracked milestones**: Anthropic acquisition (2025-12-02), Zig→Rust port start (2026-05-03), `Bun v1.3.14` final Zig release (2026-05-13), PR `#30412` merge (2026-05-14), Andrew Kelley response (2026-07-09), **`Bun v1.4.0` stable Rust release** (2026-08-20)
- **Relevance to `developing-today/code`**: High-signal empirical case study on **Rust vs. Zig systems engineering** (directly contrasting [Roc's Rust→Zig compiler rewrite](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md) with Bun's Zig→Rust runtime rewrite), plus practical JS/TS tooling, profiling, and memory-pressure lessons for `id` web, `launchpad`, and Cloudflare Workers builds alongside [TypeScript 7 (`tsgo`)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md), [Zig `0.17`](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md), and [Rust `1.101`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)

## Executive Summary

On **August 20, 2026**, Bun shipped **`v1.4.0`**, replacing roughly **535,000 lines of Zig** (final Zig tag: `v1.3.14`, May 13, 2026) with a mechanically ported **Rust** runtime after four years on Zig ([Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4); [Morello.dev Technical Review](https://morello.dev/blog/bun-14-rust-rewrite); [Claude Hub Timeline](https://www.claudehub.fr/en/blog/rewrite-code-ai-agents-bun-rust/)). The port—executed initially over 11 days with 64 pre-release Claude agents (`PR #30412`, May 14, 2026) followed by three months of stabilization—passes **1,386,826 `expect()` assertions** on Debian with zero skipped tests and fixes over 2,900 issues overall (128 bugs directly vs. `1.3.14`, plus 19 regressions caught and fixed pre-GA) ([Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4); [Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite)).

Separating verified engineering wins from marketing framing yields four concrete takeaways for `developing-today/code`:

1. **Where Rust genuinely beat Zig (long-lived async memory safety & RAII)**: In a long-running, multi-subsystem async server runtime mixing native bindings (`node:zlib`, HTTP, SSR, bundlers), manual memory management in Zig produced persistent `heap-use-after-free` crashes (e.g., `node:zlib` `.reset()` racing async completion) and runaway leaks—an in-process build loop that ballooned to **6.7 GB** in `1.3.14` leveled off at **609 MB** in `1.4`, and a 4,000-page Next.js App Router SSR workload settled at **238 MB** (vs. Node's **410 MB**). Safe Rust's `Drop` semantics and borrow checker converted that entire failure class into compile-time errors ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite); [Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4)).
2. **Where the gain was build engineering, not language**: Independent review highlights that Bun `1.4`'s **2–5% throughput uplift** (`Bun.serve` 169.6k → 177.7k req/s, +4.8%; `next build` 13.62 s → 13.03 s) and **~20% binary shrink** (Linux 88 → 70 MB; Windows 94 → 76 MB) stem primarily from cross-language LTO, ICU trimming, and linker optimizations that could also have shipped in Zig ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite)).
3. **Startup, idle footprint & native Web Streams (`v1.4`)**: On Linux `hello.js`, `Bun 1.4` starts in **5.1 ms** at **14.6 MB** peak RSS (vs. Bun `1.3`: 10.9 ms / 33.0 MB; Node.js `26`: 27.2 ms / 44.5 MB), cuts idle CPU by 5×, and replaces JS stream wrappers with native `ReadableStream`/`WritableStream`/`TransformStream` passing 100% of Web Platform Tests (moving 64 MB in 4 KB chunks at **751 MB/s** for subprocess pipes vs. Node `26.7`'s 256 MB/s and Deno `2.9`'s 170 MB/s) ([Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4)).
4. **Production observability & OS memory-pressure hooks**: `v1.4` adds `process.on("memoryPressure")` (Linux, macOS, Windows), V8-compatible `--cpu-prof` / `--heap-prof`, `node:inspector` `Profiler.start`/`stop`, OpenTelemetry (`@opentelemetry/instrumentation-http`/`fs`), Datadog `pprof`, async stack traces, `Bun.Image`, and `Bun.WebView` ([Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4)).

## Chronology & Architecture of the Zig → Rust Transition

| Date           | Milestone                         | Verified Scope                                                                                                                                                                                              |
| :------------- | :-------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **2025-12-02** | Anthropic acquires Bun            | Bun (which runs Claude Code) moves inside Anthropic ([Claude Hub](https://www.claudehub.fr/en/blog/rewrite-code-ai-agents-bun-rust/))                                                                       |
| **2026-05-03** | Mechanical Zig → Rust port begins | File-by-file translation of ~535,000 lines of Zig preserving `1.3.14` runtime semantics ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite))                                                       |
| **2026-05-13** | `Bun v1.3.14` tagged              | Final Zig-based Bun release ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite))                                                                                                                   |
| **2026-05-14** | `PR #30412` merges                | Initial 11-day multi-agent port merges into main branch ([Claude Hub](https://www.claudehub.fr/en/blog/rewrite-code-ai-agents-bun-rust/))                                                                   |
| **2026-08-20** | **`Bun v1.4.0` stable**           | First public stable Rust runtime release; 2,900+ issues fixed, native Web Streams, `Bun.Image`, `Bun.WebView`, `memoryPressure`, V8/OTel profiling ([Bun 1.4 Official Blog](https://bun.com/blog/bun-v1.4)) |

## Verified Benchmarks: Bun `1.4` vs. Bun `1.3`, Node.js `26.7`, and Deno `2.9`

| Workload / Metric                               | Bun `1.4` (Rust)           | Bun `1.3` (Zig)             | Node.js `26` / `26.7` | Deno `2.9`      | Source                                                      |
| :---------------------------------------------- | :------------------------- | :-------------------------- | :-------------------- | :-------------- | :---------------------------------------------------------- |
| **Linux `hello.js` startup / peak RSS**         | **5.1 ms / 14.6 MB**       | 10.9 ms / 33.0 MB           | 27.2 ms / 44.5 MB     | —               | [Bun 1.4 Blog](https://bun.com/blog/bun-v1.4)               |
| **In-process build loop peak RSS**              | **609 MB** (flat)          | 6.7 GB (leaked)             | —                     | —               | [Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite) |
| **Next.js App Router SSR (4,000 pages)**        | **238 MB**                 | Unbounded growth            | 410 MB                | —               | [Bun 1.4 Blog](https://bun.com/blog/bun-v1.4)               |
| **Web Streams: 64 MB subprocess (4 KB chunks)** | **751 MB/s** (peak 62 MB*) | 505 MB/s                    | 256 MB/s              | 170 MB/s        | [Bun 1.4 Blog](https://bun.com/blog/bun-v1.4)               |
| **Web Streams: 64 MB transcode (4 KB chunks)**  | **132 MB/s** (62 MB)       | 116 MB/s (92 MB)            | 52 MB/s (72 MB)       | 91 MB/s (57 MB) | [Bun 1.4 Blog](https://bun.com/blog/bun-v1.4)               |
| **HTTP `Bun.serve` throughput**                 | **177.7k req/s**           | 169.6k req/s (+4.8%)        | —                     | —               | [Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite) |
| **Binary size (Linux / Windows)**               | **70 MB / 76 MB**          | 88 MB / 94 MB (~20% shrink) | —                     | —               | [Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite) |

_\*Note: Peak memory figures reported across the four 64 MB stream pipelines in the Bun 1.4 announcement are 57 MB (Download), 60 MB (Upload), 62 MB (Transcode), vs. Node.js 26.7 at 86 / 84 / 72 MB ([Bun 1.4 Blog](https://bun.com/blog/bun-v1.4))._

## Architectural Contrast: Why Bun Moved Zig → Rust While Roc Moved Rust → Zig

This symmetry is directly instructive for `developing-today/code`, which runs **both** Rust (`id`, `fleet`, `super`, `launchpad`) and Zig/Roc ([Roc compiler](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md), [Zig `0.17`](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)):

| Dimension                   | Short-Lived Batch Compiler (Roc in Zig)                                                       | Long-Lived Async Server Runtime (Bun in Rust)                                                                   |
| :-------------------------- | :-------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- |
| **Lifetime model**          | Arena-allocated compilation phases; process exits after emitting binary                       | Unbounded concurrent async tasks, cancellation, streams, FFI callbacks, and GC-linked handles                   |
| **Memory-bug blast radius** | Leaks are bounded by single-invocation arena lifetimes; fast compile iteration dominates      | Async cancellation races (`reset()` vs. in-flight I/O) cause silent UAFs and multi-GB RSS creep                 |
| **Optimal language fit**    | Zig excels for compact, fast-compiling batch compilers, C-ABI shims, and arena-scoped tooling | Rust's `Drop` RAII + borrow checker pays massive dividends in long-lived daemons and multi-owner async runtimes |

## Trade-Offs, Failure Modes & Cross-Platform / Wasm / Nix Implications

- **Mechanical-port upgrade risk**: Even with 1.38M passing assertions, a full-runtime rewrite is a major behavioral boundary. Validate `bun upgrade` on an isolated branch with a sustained soak test (e.g., 2,000+ repeated builds/requests) to verify flat RSS before adopting in production ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite)).
- **JavaScriptCore + C++ boundary remains**: Porting Bun's Zig layer to Rust eliminated Zig-side UAFs/leaks, but Bun still embeds C++ JavaScriptCore (WebKit) across an FFI boundary—so memory-safety guarantees stop at the JSC FFI seam, making [Miri / BorrowSanitizer](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md) discipline still critical for any Rust↔C++ runtime.
- **Linux/Nix/Cloudflare packaging**: Bun `1.4`'s ~70 MB static-friendly Linux binary and 5.1 ms cold start make it a compelling local dev/build runner for `id` web and `launchpad` TypeScript tooling alongside [TypeScript 7 (`tsgo`)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md), though Cloudflare Workers production deploys still target `workerd` ([`workers-rs`](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)) rather than Bun directly.
- **`Bun.WebView` vs. native Rust/Zig shells**: `Bun.WebView` joins [`zero-native`](./vercel-labs-zero-native-zig-webview-vs-dioxus-08-alpha4-slint-117-and-tauri-for-id-and-launchpad-2026.md) and Tauri 2 as a lightweight webview option, but for `id` Android/desktop where we already own a Rust core, native Rust/Kotlin/Slint/Dioxus avoids shipping a ~70 MB JSC runtime.

## Concrete Relevance & Actionable Patterns for `developing-today/code`

1. **Keep long-lived async daemons (`id`, `fleet`, `super`) in Rust, and arena-scoped compilers/platforms (`Roc`, C-ABI shims) in Zig**: Bun `1.4` provides hard production evidence that async cancellation + multi-owner I/O runtimes suffer real UAF/leak tax without RAII `Drop` and borrow checking, whereas Roc's arena-scoped compiler benefits from Zig's compile speed and comptime simplicity.
2. **Adopt OS `memoryPressure` event handling in `id` and `fleet` daemons**: Mirror Bun `1.4`'s `process.on("memoryPressure")` pattern (Linux PSI / cgroup memory pressure, macOS dispatch memory pressure, Android `onTrimMemory`) to flush caches and trim idle connections before the OOM killer terminates a node.
3. **Prioritize cross-language LTO + ICU/asset trimming in Nix release builds**: Bun `1.4`'s ~20% binary shrink and 2–5% speed boost came largely from cross-language LTO and ICU trimming rather than language semantics—apply the same LTO and locale/ICU pruning discipline in our [`crane`](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md) Nix release derivations.
4. **Evaluate Bun `1.4` for `id`/`launchpad` frontend dev & test scripts**: With 5.1 ms Linux startup, native WPT-compliant Web Streams, and Chrome DevTools `--cpu-prof`/`--heap-prof`, Bun `1.4` is a strong candidate for local TS test/build orchestration (subject to soak-testing against our Node/Vite pipeline).

## Epistemic Status & Verification Notes

- **Verified primary/secondary facts**: Release dates (Dec 2, 2025 acquisition; May 13, 2026 `v1.3.14`; May 14, 2026 `PR #30412`; Aug 20, 2026 `v1.4.0`), 535k-line Zig→Rust scope, 1,386,826 `expect()` assertions, startup/RSS/Web Streams/Next.js SSR numbers, `Bun.serve` and binary size figures, and new `1.4` APIs (`memoryPressure`, `--cpu-prof`, `--heap-prof`, `Bun.Image`, `Bun.WebView`, OTel) are verified from the official Bun `1.4` blog and independent technical analyses.
- **Attribution caveat**: Official Bun benchmarks compare against Node `26`/`26.7` and Deno `2.9` on Bun's chosen microbenchmarks; independent review ([Morello.dev](https://morello.dev/blog/bun-14-rust-rewrite)) explicitly attributes the 2–5% speed gain and ~20% binary shrink to LTO/ICU/linker work rather than Rust-vs-Zig codegen.
- **Newly queued follow-up candidates**:
  - **Rolldown `1.0` (May 2026), Vite `8` (Mar 2026) & Oxc (`oxlint`, `oxfmt`, `tsrs 7.1` Dec 2026)**: Unified Rust JS/TS bundler, parser, type-aware linter, and Prettier-compatible formatter (10–30× faster than Rollup / 30× faster than Prettier) for `id` web and `launchpad`.
  - **Deno `2.9` (2026)**: Rust/V8 runtime, JSR, `deno compile`, and Web Streams/memory comparison against Bun `1.4` and Node.js `26.7`.
  - **QuickJS-ng & Boa (2026)**: Embeddable JS/TS engines for lightweight scripting inside Rust/Wasm hosts vs. shipping a 70 MB JSC/V8 runtime.

## Primary References

1. [Bun 1.4 Official Release Blog (2026-08-20)](https://bun.com/blog/bun-v1.4)
2. [Bun Rust Rewrite: 64 Claude Agents, 535k Lines of Zig — Independent Technical Review (Morello.dev, Aug 2026)](https://morello.dev/blog/bun-14-rust-rewrite)
3. [Rewriting 535,000 Lines with AI Agents: Bun's Method — Chronology & Context (Claude Hub, 2026-08-23)](https://www.claudehub.fr/en/blog/rewrite-code-ai-agents-bun-rust/)
