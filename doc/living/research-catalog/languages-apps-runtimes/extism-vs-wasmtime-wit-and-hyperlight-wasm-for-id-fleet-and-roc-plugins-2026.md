# Extism vs. Wasmtime WIT & Hyperlight Wasm for `id`, `fleet` & Roc Plugins

- **Slug**: `extism-vs-wasmtime-wit-hyperlight`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`, promoted `r1` → `r2` via `am-catalog-promotion`)
- **Status**: `r2` (Deep Comparative Synthesis)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Extism (`v1.12`–Dec 2026 / Wasmtime 48 LTS) Deep Dive](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
  - [Microsoft Hyperlight (`0.16`–`0.20.0`, 2025–2026): OS-Free Micro-VMs & `hyperlight-wasm`](./microsoft-hyperlight-016-to-020-2025-2026-os-free-micro-vm-hyperlight-wasm-unikraft-and-aarch64-2026.md)
  - [Hyperlight Wasm `0.20` Double Sandbox vs. Bare Wasmtime](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)
  - [`wasm-tools`, `wasm-smith` & Wasmtime Component Model Linker Pipeline](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md)
  - [WASI Preview 2 & the WebAssembly Component Model](../protocols-standards/wasi-preview2-component-model.md)

## 1. Executive Summary & Decision Boundary

Choosing a WebAssembly plugin runtime across `developing-today/code` is not a single-winner decision; it is a **three-tier isolation and ABI boundary problem** spanning polyglot CLI plugins, pure-Rust application extensions, and hostile multi-tenant server execution:

1. **Extism (`v1.12`–Dec 2026 / Wasmtime 48 LTS / Wazero)** standardizes a byte-buffer linear-memory plugin ABI across 14+ host languages (Rust, Go, JS/TS, Python, .NET, Java, C/C++, Zig) with Plugin Development Kits (PDKs), manifest-scoped capabilities, `CompiledPlugin` fuel limits, and `XTP Bindgen` ([`extism/extism` GitHub](https://github.com/extism/extism), [`extism/extism` Releases](https://github.com/extism/extism/releases)).
2. **Bare Wasmtime (`36.x` LTS / `48.x` LTS) + WIT Component Model (`WASI 0.2` / `WASI 0.3`)** eliminates byte-buffer glue in pure-Rust hosts via statically typed `bindgen!` interfaces, canonical ABI resource handles, fine-grained capability attenuation, and native async `stream<T>` / `future<T>` concurrency in `WASI 0.3` ([wasmCloud FAQ — WASI 0.3 on Wasmtime 48](https://wasmcloud.com/docs/faq/), [Hacker News — WASI 0.3 Launch Discussion](https://news.ycombinator.com/item?id=48504063)).
3. **Microsoft Hyperlight Wasm (`0.17.0`–`0.20.0`, Nov–Dec 2026)** wraps Wasmtime + AOT-compiled Component Model guests inside an **OS-free, virtual-device-free hardware micro-VM** (`KVM`, `/dev/mshv`, or Windows Hypervisor Platform), adding hardware defense-in-depth against JIT or Spectre sandbox escapes at millisecond startup cost—while remaining explicitly marked experimental ([`hyperlight-wasm` on Lib.rs](https://lib.rs/crates/hyperlight-wasm), [Microsoft Open Source Blog — Hyperlight Wasm](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)).

## 2. Plugin Boundary Matrix

| Dimension                               | Extism (`v1.12`–Dec 2026)                                             | Wasmtime `48` LTS + WIT (`WASI 0.2`/`0.3`)                             | Hyperlight Wasm (`0.17`–`0.20.0`)                                                    |
| :-------------------------------------- | :-------------------------------------------------------------------- | :--------------------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| **Isolation Boundary**                  | Software Wasm sandbox + fuel limits                                   | Software Wasm sandbox + fuel/epoch + capability attenuation            | Hardware micro-VM (`KVM`/`mshv`/WHP) + Wasmtime double sandbox                       |
| **Interface Contract**                  | Linear-memory byte buffers (`alloc`/`free`) + `XTP Bindgen`           | Typed WIT Component Model (`bindgen!`, resources, async streams)       | WIT Component Model (`WIT_WORLD` + `host_bindgen!`) + AOT (`hyperlight-wasm-aot`)    |
| **Host Language Breadth**               | 14+ host SDKs (Wasmtime, pure-Go Wazero, Chicory Java)                | Rust-first (`wasmtime` crate); C/Python/Go via C ABI                   | Rust-first (`hyperlight-wasm`), experimental C & `.NET` bindings                     |
| **Host OS / Hardware Reqs**             | Any OS/CPU; browser via JS SDK; Android via Chicory                   | Any OS/CPU supporting Cranelift/Winch (Linux, macOS, Windows, Android) | Requires hardware hypervisor (`/dev/kvm`, `/dev/mshv`, or WHP); `x86_64` + `aarch64` |
| **Maturity & Stability**                | Production-used (Helm 4 `H4HIP-0026`, `mcp.run`); `Pool` API unstable | Production LTS (`36.x` / `48.x`); WASI 0.3 async newly shipped         | Explicitly experimental (`hyperlight-wasm` crate warning); 10 breaking releases      |
| **Best Fit in `developing-today/code`** | Polyglot CLI/tool plugins (Go/JS/Python hosts, MCP sandboxes)         | Pure-Rust `id`, `launchpad`, `super` & local Roc extensions            | Untrusted multi-tenant `fleet` edge/cloud user functions                             |

## 3. Architecture, History & Evolution (2024–Dec 2026)

- **Extism Lineage**: Created by Dylibso to solve the ergonomic gap of core Wasm modules (where host/guest calls only pass numeric scalars). Extism ships a uniform `libextism` / Rust runtime plus pure-Go Wazero and JS/Web runtimes. Between late 2025 and December 2026, Extism shipped `v1.12.0` (`Pool` for concurrent plugin execution), `v1.13.0` (Nov 25, 2025: Wasmtime exceptions `#880` and `CompiledPlugin` with fuel limits `#883`), and the December 5, 2026 upgrade to **Wasmtime 48 LTS** (`#912`) with `no-default-features` support (`#904`) ([`extism/extism` Releases](https://github.com/extism/extism/releases)). Helm 4 (`H4HIP-0026`) adopted Extism specifically to get zero-CGo Go cross-compilation via Wazero without waiting for pure-Go Component Model support ([Helm `H4HIP-0026`](https://helm.sh/community/hips/hip-0026)).
- **Wasmtime & Component Model / WASI 0.3**: The Bytecode Alliance's Component Model standardized typed cross-language interfaces via `.wit` files and canonical ABI lifting/lowering. In 2026, **WASI 0.3 (Preview 3)** landed on top of **Wasmtime 48**, introducing native async concurrency (`future<T>`, `stream<T>`, composable tasks) without requiring OS threads inside the guest ([wasmCloud FAQ](https://wasmcloud.com/docs/faq/), [Jacar — WASI Preview 3 Async](https://jacar.es/en/wasi-preview-3-threads-and-async-in-webassembly/)).
- **Hyperlight & `hyperlight-wasm`**: Originating at Microsoft and donated as a CNCF Sandbox project, Hyperlight strips away the guest Linux kernel and emulated virtio devices used by traditional micro-VMs (like Firecracker), exposing only a raw linear memory slice and vCPU mediated by host callbacks ([Microsoft Open Source Blog](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)). Through `0.17.0` (Nov 20, 2026) to `0.20.0` (Dec 9, 2026), Hyperlight added `aarch64` support (`0.18.0`), configurable `SnapshotOptions::scratch_size` (`0.19.0`), Wasmtime `48.0.11` / `36.0.24` LTS tracking (`0.20.0`), upstream Rust target migration off `cargo-component`, and **`hyperlight-unikraft`** (Nov 9, 2026) for unmodified Linux binaries ([`hyperlight-wasm` on Lib.rs](https://lib.rs/crates/hyperlight-wasm), [CNCF Blog — `hyperlight-unikraft`](https://www.cncf.io/blog/2026/11/09/run-linux-applications-in-hypervisor-isolated-micro-vms-with-hyperlight/)).

## 4. Mechanics, Protocols & State Models

### 4.1 Memory & ABI Contracts

- **Extism**: Uses a host-managed linear-memory allocator (`alloc`/`free`/`load`/`store`) plus explicit host-function tables, persistent module-scoped `Var` key-value state, and manifest-gated HTTP/filesystem capabilities (`allowed_hosts`, `allowed_paths`, `config`) without requiring WASI ([`extism/extism` GitHub](https://github.com/extism/extism)). Guest payloads are serialized (JSON, Protobuf, MsgPack, or custom bytes) across the linear-memory boundary.
- **Wasmtime + WIT**: Generates strongly typed Rust traits (`wasmtime::component::bindgen!`) directly from `.wit` worlds. Complex records, variants, lists, and opaque `resource` handles cross the boundary via the Canonical ABI without ad-hoc JSON serialization. Capabilities are strictly attenuated—a component does not even receive wall-clock access unless explicitly linked ([Hacker News — WASI 0.3 Discussion](https://news.ycombinator.com/item?id=48504063)).
- **Hyperlight Wasm**: Compiles guest Wasm modules/components ahead of time (`hyperlight-wasm-aot`) and embeds a specialized guest binary matched to a binary-encoded `WIT_WORLD` (`wasm-tools component wit -w -o ...`), paired with `hyperlight_component_macro::host_bindgen!()` on the host ([`hyperlight-wasm` on Lib.rs](https://lib.rs/crates/hyperlight-wasm)). State resets between invocations via fast memory snapshot restoration (`Sandbox::snapshot_with_options`) rather than tearing down the VM.

### 4.2 Determinism, Fuel & Async Execution

- **CPU Metering**: Both Extism (`CompiledPlugin` fuel limits) and bare Wasmtime support deterministic instruction fuel and epoch-based interruption so runaway guest loops cannot starve host threads.
- **Async Concurrency**: `WASI 0.3` maps guest `async`/`await` directly to Component Model `future` and `stream` primitives, avoiding `WASI 0.2`'s imperative `pollable` boilerplate—though cooperative/preemptive OS threads remain deferred to `0.3.x` follow-ups ([Jacar — WASI Preview 3](https://jacar.es/en/wasi-preview-3-threads-and-async-in-webassembly/)). Extism's linear-memory ABI remains synchronous per call unless wrapped in host-side async task pools.

## 5. Trade-Offs & Failure Modes

1. **Software Sandbox Escape Surface (Extism & Bare Wasmtime)**: Both rely on Cranelift/Winch codegen correctness and software bounds checks inside the host process address space. Vulnerabilities in the underlying engine (e.g., Wasmtime advisories tracked upstream like `RUSTSEC-2026-0222` in [`extism/extism#910`](https://github.com/extism/extism/issues/910)) affect every host embedding it until patched.
2. **Hypervisor & Experimental Lock-In (`hyperlight-wasm`)**: `hyperlight-wasm` requires `/dev/kvm`, `/dev/mshv`, or Windows Hypervisor Platform—unavailable on macOS (without Linux VM), Android, browsers, or nested-virt-disabled cloud VMs. Upstream explicitly warns that `hyperlight-wasm` is **experimental, not production-grade, and has shipped 10 breaking releases** ([`hyperlight-wasm` on Lib.rs](https://lib.rs/crates/hyperlight-wasm)).
3. **Component Model Dynamic Hot-Loading Friction**: While WIT excels at typed host-plugin slots, practitioners note that composing and hot-loading arbitrary dynamic component graphs still requires careful host linker orchestration compared to Extism's single `.wasm` byte-buffer contract ([Hacker News — WASI 0.3 Discussion](https://news.ycombinator.com/item?id=48504063)).
4. **Extism `Pool` Semver Churn**: Extism's concurrent `Pool` API is not yet semver-stabilized (the Dec 2026 upgrade introduced thread-safe `UserData` requirements for Rust `Pool`s).

## 6. Benchmarks & Performance Envelope

- **Bare Wasmtime / Extism Baseline**: ~1–5 ms cold start (typically ~3 ms on Wasmtime; ~0.5 ms in precompiled Fermyon micro-demos), 500 KB–5 MB compiled module footprint, 1–15 MB RAM per instance, and ~80–95% of native C compute throughput ([Zylos Wasm Sandboxing](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/), [WebAssembly in 2026](https://nextghost.digitalpress.blog/webassembly-in-2026-from-browser-sandbox-to-cloud-native-backbone/)). Extism adds serialization overhead (JSON/MsgPack) on high-frequency, small-payload host calls compared to WIT canonical ABI lifting.
- **Hyperlight Wasm Micro-VM Overhead**: Vendor documentation reports single-digit millisecond micro-VM instantiation (typically a few milliseconds) with snapshot reset amortizing repeated calls—orders of magnitude faster than full Linux micro-VMs, but measurably heavier in memory and host-call VM-exit latency than in-process Wasmtime calls ([Microsoft Open Source Blog](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)).

## 7. Cross-Platform, Wasm & Android Implications

- **Android (`id` Mobile)**: `hyperlight-wasm` cannot run on consumer Android devices (no unprivileged `/dev/kvm`). For Android, **bare Wasmtime** compiled for `aarch64-linux-android` (with 16 KB ELF alignment; see [Android 15+ 16 KB ELF Page-Size Alignment](../topics-concepts/android-ndk-elf-16kb-page-alignment.md)) or **Extism via the pure-Java Chicory SDK** (explicitly recommended by Extism for Android in [`extism/extism`](https://github.com/extism/extism)) are the viable paths.
- **Browser / WebAssembly Hosts**: Neither Wasmtime (native JIT) nor Hyperlight runs inside a browser tab. Browser surfaces (`launchpad` web shell, `super` explorer) must either use **Extism's JS SDK** or transpile WIT components via `jco` into browser-native JS/Wasm.
- **Linux / `aarch64` Servers (`fleet`)**: Linux bare-metal and nested-virt `x86_64`/`aarch64` nodes support all three options, making `hyperlight-wasm` viable specifically as the untrusted tenant tier on `fleet`.

## 8. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - `extism/extism` provides SDKs across Rust, JS (Web/Node/Deno/Bun), Go (Wazero), Python, .NET, Java (Chicory recommended for Android), C/C++, Zig, and upgraded its Rust core to Wasmtime 48 LTS in Dec 2026 ([`extism/extism`](https://github.com/extism/extism), [`extism/extism` Releases](https://github.com/extism/extism/releases)).
  - `hyperlight-wasm` (`0.17.0` Nov 20, 2026 → `0.20.0` Dec 9, 2026) supports KVM, `/dev/mshv`, and Windows Hypervisor Platform, offers experimental Component Model support via `WIT_WORLD` + `host_bindgen!()`, and carries an explicit upstream warning that it is experimental and not production-grade ([`hyperlight-wasm` on Lib.rs](https://lib.rs/crates/hyperlight-wasm)).
  - `WASI 0.3` shipped native async `future`/`stream` primitives on Wasmtime 48 (used by wasmCloud 2.5.0) while deferring cooperative/preemptive threads to `0.3.x` ([wasmCloud FAQ](https://wasmcloud.com/docs/faq/), [Jacar — WASI Preview 3](https://jacar.es/en/wasi-preview-3-threads-and-async-in-webassembly/)).
- **Vendor Claims**:
  - Fermyon's ~0.5 ms precompiled cold-start figure and Microsoft's "few milliseconds" Hyperlight micro-VM startup claims are vendor-measured best-case envelopes; real-world `developing-today/code` workloads must benchmark with actual `id`/Roc payloads and snapshot sizes.
- **Speculation / Open Questions**:
  - Whether `WASI 0.3` browser polyfills (`jco`) will achieve zero-overhead parity with native Wasmtime `48` async streams before `launchpad` needs streaming browser plugins.
  - Whether `hyperlight-wasm` will reach a semver-stable `1.0` ABI before `fleet` opens public multi-tenant user function hosting.

## 9. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Pure-Rust Core & Mobile)**: Adopt **Wasmtime 48 LTS + WIT (`WASI 0.2`/`0.3`)** as the primary in-process plugin ABI for pure-Rust `id` extensions (graph transformers, indexing filters, sync hooks). Avoid Extism's extra byte-buffer layer inside Rust-to-Rust `id` paths, and keep WIT worlds minimal so the same `.wit` contract can lower to browser JS or Android.
- **Roc & `ROC Arcade`**: Roc's own host ABI remains the zero-overhead path for trusted first-party games/utilities; for third-party Roc-compiled Wasm plugins (`roc build --target=wasm32`), expose a single deterministic WIT host world (fuel-metered, no wall clock, no ambient I/O) runnable under bare Wasmtime locally and `hyperlight-wasm` on multi-tenant servers.
- **Launchpad & Super**: Where `launchpad` or `super` hosts polyglot user automations or MCP tool plugins across Node/JS/Go/Python toolchains, **Extism** provides immediate cross-language SDK parity without CGo or custom FFI glue.
- **Fleet (Multi-Tenant Edge/Cloud)**: Gate untrusted third-party Wasm workloads behind **`hyperlight-wasm` (`0.20.0+`)** on KVM-enabled Linux `x86_64`/`aarch64` workers, keeping bare Wasmtime behind a shared WIT contract so plugins migrate cleanly between local dev (Wasmtime) and hardened multi-tenant production (Hyperlight Wasm).

## 10. Primary Citations

- [`extism/extism` Repository & Supported Targets](https://github.com/extism/extism)
- [`extism/extism` Releases (`v1.12.0`, `v1.13.0`, Dec 2026 Wasmtime 48 LTS)](https://github.com/extism/extism/releases)
- [`extism/extism#910` — Wasmtime Security Advisory `RUSTSEC-2026-0222`](https://github.com/extism/extism/issues/910)
- [`hyperlight-wasm` Crate & Component Model Documentation (Lib.rs)](https://lib.rs/crates/hyperlight-wasm)
- [Microsoft Open Source Blog — Hyperlight Wasm: Fast, Secure, and OS-Free (Mar 26, 2025)](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)
- [CNCF Blog — Run Linux Applications in Hypervisor-Isolated Micro-VMs with `hyperlight-unikraft` (Nov 9, 2026)](https://www.cncf.io/blog/2026/11/09/run-linux-applications-in-hypervisor-isolated-micro-vms-with-hyperlight/)
- [Helm `H4HIP-0026` — Wasm Plugin System via Extism](https://helm.sh/community/hips/hip-0026)
- [wasmCloud FAQ — WASI 0.3 & Wasmtime 48 (Sep 2026)](https://wasmcloud.com/docs/faq/)
- [Jacar — WASI Preview 3: Threads and Async in WebAssembly](https://jacar.es/en/wasi-preview-3-threads-and-async-in-webassembly/)
- [Hacker News — WASI 0.3 Launch & Dynamic Linking Discussion](https://news.ycombinator.com/item?id=48504063)
- [Zylos — WebAssembly Sandboxing for AI Agent Runtime Isolation (Mar 12, 2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)
