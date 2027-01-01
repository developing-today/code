# Qualcomm `qemu-profiler` (TCG PGO/BOLT/AutoFDO) and `robius-push-gateway` (Cloudflare Workers) for `id`, Rust/Android, and Nix CI (2026)

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`#20785`)
- **Batch:** `research-library-lane3-b220-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Hardware-free cross-architecture PGO/BOLT/AutoFDO profile collection with [`qualcomm/qemu-profiler`](https://github.com/qualcomm/qemu-profiler), serverless Matrix push delivery on Cloudflare Workers with [`project-robius/robius-push-gateway`](https://github.com/project-robius/robius-push-gateway), and a brief Nix packaging cross-check on `devenv` `languages.rust.import` (`crate2nix`).

## 1. Qualcomm `qemu-profiler`: Hardware-Free Cross-Arch PGO

[`qualcomm/qemu-profiler`](https://github.com/qualcomm/qemu-profiler) (Rust 98% / C 1.7%, **BSD-3-Clause-Clear**, initial commit `c8498d5`) is a QEMU TCG plugin and profile converter (`tcg-prof-convert`) that collects execution profiles from **unmodified release binaries** across Hexagon, RISC-V, AArch64, and x86 without target hardware `perf` counters or `-fprofile-generate` recompilation.

### Architecture & Plugin Tiers

- **Two plugin builds + converter:**
  - `libtcg_prof_2.so`: QEMU Plugin API **v2** (tiers 0–2, requires **QEMU 9.0+**). Note that Ubuntu's packaged `qemu-user` disables plugins, so CI must build QEMU with `--enable-plugins` (e.g., QEMU 9.2.4 or Nix-packaged QEMU).
  - `libtcg_prof_6.so`: QEMU Plugin API **v6** (tiers 0–3, requires **QEMU 11.0+**); optional `--features api-v7` for newer trees.
  - `tcg-prof-convert`: converts a single `.pgo` run into **BOLT** (`llvm-bolt`), **AutoFDO** (`llvm-profgen` + Clang), **CGSort** (`ld.lld --call-graph-ordering-file`), **temporal startup** (`lld --bp-startup-sort=function`), and **GCC AutoFDO** (`create_gcov`). Refuses mismatched ELF build IDs or corrupted footers.
- **Tiered instrumentation:**
  - **Tier 0 (`hotness`):** Inline per-vCPU scoreboard `ADD` + first-execution sequence number for temporal startup ordering.
  - **Tier 1 (`edges`, default):** Detects non-fallthrough branches via QEMU's in-order callback execution; computes fall-through counts as `total_exec - branch_entries`.
  - **Tier 2 (`calls`):** Decodes direct call/jump opcodes for Hexagon, AArch64, x86, and RISC-V, plus indirect call relay via `pending_indirect_callsite`.
  - **Tier 3 (`resources`):** Classifies HVX/HMX/FP usage, MMIO device accesses, and interrupts/exceptions (system emulation; API v6+).

### Comparison Matrix

| Property                 | Hardware Sampling (`perf -b`) | Instrumentation PGO (`-fprofile-generate`) | `qemu-profiler` (TCG Plugin)       |
| ------------------------ | ----------------------------- | ------------------------------------------ | ---------------------------------- |
| Requires target hardware | Yes (LBR / BRBE)              | Execution env only                         | **No** (any QEMU host)             |
| Requires recompilation   | No                            | Yes (2-phase build)                        | **No** (unmodified release binary) |
| Microarch fidelity       | **Yes** (cache / mispred)     | No                                         | No (`mispred=0`)                   |
| Output formats per run   | One at a time                 | Compiler-specific                          | **All 5 from one run**             |
| Cross-arch CI friendly   | No                            | Partial                                    | **Yes**                            |

### Known Failure Modes & Limitations

- **Single-binary model:** Records one binary path and `text_start`/`text_end` range. Shared libraries and dynamically loaded objects cannot be symbolized, and `BOLT`/`AutoFDO` emit incorrect offsets for addresses outside the main executable while `CGSort` silently drops `[unknown]` edges.
- **Virtual address reuse:** Translation blocks are keyed by `(start_addr, n_insns)`. Because QEMU's plugin API lacks `mmap`/`munmap` notifications, `dlclose`/`dlopen`, JIT code, or self-modifying code silently merges counts into stale TB entries.
- **No branch misprediction or full call stacks:** Emits `mispred=0` to BOLT and captures only direct caller-callee pairs (Tier 2), preventing **CSSPGO** (context-sensitive sample PGO).
- **Thread & granularity limits:** Caps `linux-user` guests at `1024` threads/vCPUs (drops excess); QEMU TB splits at page boundaries do not always match compiler basic blocks; bounded `top_n` (default `65536`) prunes cold edges.

### Relevance to `id`, `fleet`, and Rust/Zig CI

- Useful for **statically linked** cross-architecture Rust/Zig binaries (such as AArch64/RISC-V CLI tools or embedded targets without hardware labs) to generate deterministic BOLT/CGSort/temporal startup profiles in Nix CI — complementing hardware CoreSight ETM / `simpleperf` profiling when physical Android devices are unavailable.

## 2. `project-robius/robius-push-gateway`: Serverless Matrix Push on Cloudflare Workers

[`project-robius/robius-push-gateway`](https://github.com/project-robius/robius-push-gateway) (MIT, JavaScript, launched/updated late December 2026 alongside [Robrix](https://github.com/project-robius/robrix) and its [`push-notifications.md`](https://github.com/project-robius/robrix/blob/main/packaging/push-notifications.md) packaging guide) implements a lightweight **Matrix push gateway on Cloudflare Workers** for apps using `robius-push`.

### Architecture & Platform Routing

- **Zero-content (`event_id_only`) relay:** The gateway forwards only `room_id`, `event_id`, unread counts, `default_payload`, and `sent_at` — the client fetches and decrypts the actual message.
- **Platform split:**
  - **iOS / macOS:** APNs via a single `.p8` key (`APNS_KEY` / `APNS_KEY_ID`, both Production `.apns` and Development `.apns.dev`). Always sets APNs priority **`10`** because lower priorities are held back or coalesced when backgrounded.
  - **Android (Google Play services):** FCM Web Push signed with a **VAPID key pair** (`p256dh` + `auth`).
  - **De-Googled Android / Linux:** UnifiedPush distributors (`Sunup`, `ntfy`, `NextPush`, `KUnifiedPush`) supply their own push gateway; `robius-push-gateway` intentionally **rejects** UnifiedPush endpoints so homeservers remove misconfigured pushers.

### Cloudflare & Mobile Operational Gotchas

- **Bot Fight Mode & Browser Integrity Check:** On Cloudflare Workers, Bot Fight Mode challenges automated homeserver `POST` requests (and cannot be skipped per path), while Browser Integrity Check blocks unusual/missing `User-Agent` headers (always enabled on `*.workers.dev`). Use a **custom domain** with adjusted security rules.
- **Free-tier budget & flood exposure:** Cloudflare's free plan permits `100,000` requests/day and `10 ms` CPU time/request (`1–2 ms` per push). Because `/_matrix/push/v1/notify` accepts open `POST`s, add rate limiting on a custom domain (or Workers Paid) to avoid daily quota exhaustion.
- **Key rotation asymmetry:** Rotating the Apple `.p8` key is seamless for existing devices; rotating the **VAPID key pair** breaks FCM pushes for every existing Android install until apps rebuild with the new public key and re-register.
- **iOS filtering entitlement:** Notification Service Extensions cannot silently drop non-notifying encrypted events without Apple's restricted `com.apple.developer.usernotifications.filtering` entitlement, so users still see `default_payload` (e.g., `"New message"`).

## 3. Nix Rust Packaging Update: `devenv` `languages.rust.import`

As a cross-check to our GNU Guix lockfile packaging note, [`devenv`](https://devenv.sh/languages/rust/) now exposes **`languages.rust.import`** (documented in its [August 2025 announcement](https://devenv.sh/blog/2025/08/22/closing-the-nix-gap-from-environments-to-packaged-applications-for-rust/) and [Outputs guide](https://devenv.sh/outputs/)) backed by **`nix-community/crate2nix`**, mirroring `uv2nix` for Python and building on its earlier migration from `fenix` to `rust-overlay` (PR `#1500`).

## Related Lane 3 Research

- [Android `simpleperf`, `profcollectd`, and CoreSight ETM AutoFDO (2025–2026)](./android-simpleperf-profcollectd-and-coresight-etm-autofdo-2025-2026-trbe-branch-list-bolt-rustc-1100-profile-sample-use-and-samply-workflows-for-id-android-2026.md)
- [Cargo PGO and BOLT Release Pipeline with Gungraun Gates for `id` and `fleet`](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
- [GNU Guix Lockfile Rust Packaging (2025–2027) vs. Nix, Crane, `devenv`, and `crate2nix`](./gnu-guix-lockfile-rust-packaging-2025-2027-cargo-inputs-from-lockfile-rust-sources-pregenerated-binary-audit-and-vs-nix-crane-devenv-crate2nix-2026.md)
- [Linebender Xilem/Masonry 0.40 and Makepad 1.0–2.0 / Project Robius (2025–2026)](./linebender-xilem-masonry-040-and-makepad-10-to-20-project-robius-2025-2026-pure-rust-cross-platform-ui-architectures-for-android-wasm-and-desktop-vs-slint-dioxus-and-compose-for-id-2026.md)
- [Perfetto v59 Agent Mode, Callstack Flamecharts, and OTel Profiling](./perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Evaluate a Nix-packaged QEMU (`--enable-plugins`) + `qualcomm/qemu-profiler` proof-of-concept for statically linked AArch64/RISC-V release binaries (comparing CGSort/BOLT output against hardware `simpleperf`).
- Adopt `robius-push-gateway`'s custom-domain + Cloudflare WAF/rate-limit checklist and VAPID key-backup policy if `id` deploys serverless Matrix/notification push via Cloudflare Workers.

## Sources

- GitHub — [`qualcomm/qemu-profiler`](https://github.com/qualcomm/qemu-profiler) (BSD-3-Clause-Clear, commit `c8498d5`)
- GitHub — [`project-robius/robius-push-gateway`](https://github.com/project-robius/robius-push-gateway) (MIT, Dec 2026)
- GitHub — [`project-robius/robrix`](https://github.com/project-robius/robrix) and [`packaging/push-notifications.md`](https://github.com/project-robius/robrix/blob/main/packaging/push-notifications.md)
- devenv — [Closing the Nix Gap for Rust](https://devenv.sh/blog/2025/08/22/closing-the-nix-gap-from-environments-to-packaged-applications-for-rust/), [Rust language docs](https://devenv.sh/languages/rust/), and [Outputs docs](https://devenv.sh/outputs/)
