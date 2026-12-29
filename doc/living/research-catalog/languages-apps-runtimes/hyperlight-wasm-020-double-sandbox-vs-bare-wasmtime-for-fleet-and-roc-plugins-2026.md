# Hyperlight Wasm `0.20` Double Sandbox vs. Bare Wasmtime for `fleet` & Roc Plugins

- **Revision**: `r2` (deep research & architectural decision synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-28
- **Next Refresh**: 2027-06-28
- **Tracking**: `Refs #20785`

## 1. Core Question & Decision Verdict

When executing untrusted user-submitted WebAssembly components or Roc-compiled plugins on `fleet` servers, when does **`hyperlight-wasm` `0.20.0`** (OS-free hardware micro-VM + embedded Wasmtime) justify its hypervisor requirement and host-call overhead over **bare Wasmtime** (`36.x` LTS / `48.x`)?

**Decision Verdict**:

- Use **bare Wasmtime** (AOT `.cwasm` + pooling allocator + fuel/epoch interruption + WASI 0.2 Component Model) for **trusted, first-party, or single-tenant in-process plugins**—including local ROC Arcade hosts, developer CLIs, and any environment without nested hardware virtualization (browsers, Android devices, unprivileged containers).
- Use **`hyperlight-wasm` `0.20.0`** (on Linux KVM/MSHV, Windows WHP, or macOS Hypervisor.framework across `x86_64` and `aarch64`) for **multi-tenant `fleet` edge/cloud workers executing untrusted third-party Wasm components**, where hardware VM isolation turns a Wasmtime compiler/runtime escape or speculative-execution (Spectre) leak into a contained guest crash.
- Use **`hyperlight-unikraft`** (`0.20.x`) when `fleet` needs millisecond micro-VM isolation for **unmodified native Linux binaries** (Python, Node.js, C/Zig helpers) rather than porting them to WASI.

## 2. History, Governance & 2025–2026 Evolution

- **Wasmtime (Bytecode Alliance)**: Operates on a strict monthly major-release cadence (branch cut on the 5th, release on the 20th). Normal major versions receive 2 months of support, while every 12th release (`24.x`, **`36.x`**, **`48.x`**) is a **24-month LTS** receiving coordinated private security backports. Wasmtime serves as the reference implementation of the WebAssembly Component Model and WASI 0.2, deployed in production by Fastly Compute and Fermyon Spin.
- **Microsoft Hyperlight & `hyperlight-wasm` (CNCF Sandbox)**: Open-sourced by Microsoft and accepted as a CNCF Sandbox project, Hyperlight is an **embeddable Rust library VMM** (linked directly into the host binary rather than spawned as a separate QEMU/Firecracker process). Unlike Firecracker or Cloud Hypervisor, Hyperlight boots **no guest OS and exposes no virtual PCI/virtio devices**—only linear guest memory and a vCPU.
- **Late-2026 Inflection (`v0.18.0` → `v0.20.0`)**:
  - `0.18.0` (Nov 10, 2026): Dropped `x86_64`-only exception-handling assumptions and landed **`aarch64` support** (`#562`), unlocking ARM64 homelab and cloud hosts.
  - `0.19.0` (Nov 4–20, 2026): Added `Sandbox::snapshot_with_options` (`SnapshotOptions::scratch_size`), `platform::dicachesync()` fix (`#578`), and experimental C API (`hyperlight_wasm.h`) and `.NET` WIT component packages.
  - `0.20.0` (Dec 9, 2026): Tracked both **Wasmtime `48.0.11`** and **Wasmtime LTS `36.0.24`** (LTS default), migrated off `cargo-component` to upstream Rust targets, and expanded `hyperlight-unikraft` (Nov 2026) for unmodified Linux executables.

## 3. Architecture, Security Boundary & State Models

| Dimension                          | Bare Wasmtime (`36.x` LTS / `48.x`)                                               | `hyperlight-wasm` `0.20.0`                                                  | `hyperlight-unikraft` `0.20.x`             |
| :--------------------------------- | :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- | :----------------------------------------- |
| **Isolation Layers**               | Single layer: Software Fault Isolation (SFI) + linear memory bounds + guard pages | Double layer: SFI (Wasmtime inside guest) + Hardware VM (KVM/MSHV/WHP/HVF)  | Hardware VM + Unikraft unikernel           |
| **Guest OS / Devices**             | None (runs in host OS process)                                                    | None (raw linear memory + vCPU only)                                        | Unikraft library OS (Linux ABI)            |
| **Host Requirements**              | Any OS/CPU (Linux, macOS, Windows, Android)                                       | Hardware virtualization (`/dev/kvm`, `/dev/mshv`, WHP, HVF)                 | Hardware virtualization (`/dev/kvm`, etc.) |
| **Spectre / Side-Channel Posture** | Configurable mitigations + timer degradation; shared host address space           | Separate guest physical address space; host secrets outside guest VM memory | Separate guest physical address space      |
| **JIT Escape Impact**              | Arbitrary code execution inside host process memory                               | Confined to OS-free micro-VM with zero syscalls/devices (crash on escape)   | Confined to unikernel micro-VM             |
| **State Reset Model**              | Pooling allocator `madvise` zeroing + fresh `Store` instantiation                 | VM memory **snapshot & restore** between invocations                        | VM memory **snapshot & restore**           |
| **ABI / Interface Contract**       | WIT Component Model (`wasmtime::component::bindgen!`)                             | WIT Component Model (`hyperlight_wasm_macro`) + AOT `.aot`                  | POSIX / Linux binary ABI                   |
| **API Stability**                  | Mature semver + 24-month LTS trains                                               | **Pre-1.0** (breaking API changes expected across minor releases)           | **Pre-1.0**                                |

### Execution & Snapshot Mechanics

- **Bare Wasmtime Pooling Allocator**: Pre-allocates a large `mmap()` virtual address slab at startup, partitions it into fixed linear-memory slots with guard pages, and zeroes completed slots via `madvise()` for reuse. Precompiled `.cwasm` AOT modules instantiate in ~0.1 ms, while Cranelift JIT takes ~1–3 ms. Note an operational subtlety documented in Wasmtime's release process: `.cwasm` artifacts embed the **exact** Wasmtime patch version (`ModuleVersionStrategy::WasmtimeVersion`) and must be recompiled on every security patch release.
- **`hyperlight-wasm` Double-Sandbox Lifecycle**:
  1. **AOT Precompilation**: Guest Wasm modules/components are ahead-of-time compiled on the host via `hyperlight-wasm-aot` into `.aot` artifacts so the guest micro-VM never needs runtime code generation (W^X cleanliness inside the guest).
  2. **Micro-VM Boot & Snapshot**: The host instantiates a Hyperlight sandbox (`src/hyperlight_wasm`), loads the embedded Wasmtime guest runtime (`src/hyperlight_wasm_runtime`), registers explicit host-function callbacks derived from WIT interfaces, and takes a memory snapshot (`Sandbox::snapshot_with_options`).
  3. **Per-Request Dispatch & Restore**: Each untrusted invocation executes inside the micro-VM; between calls, Hyperlight restores the snapshot to wipe all guest heap/stack mutations deterministically in milliseconds.
  4. **Explicit Capability Surface**: Guests have zero access to host filesystem, sockets, or environment variables unless explicitly marshaled across registered host functions.

## 4. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Nested Virtualization & Container Deployment Friction**: `hyperlight-wasm` requires `/dev/kvm` (Linux), `/dev/mshv`, WHP (Windows), or Hypervisor.framework (macOS). Standard unprivileged Kubernetes pods, Cloudflare Workers, Android phones, and many budget cloud VMs lack `/dev/kvm`. On Talos Linux homelab nodes, bare-metal KVM works natively, whereas nested-VM cloud instances incur measurable VM-exit penalties.
2. **Pre-1.0 Toolchain & API Churn**: `hyperlight-wasm` is explicitly pre-1.0 and currently pins specific multi-toolchain requirements (host Rust, LTS guest Rust, and a pinned nightly for latest Wasmtime guest builds, plus `just >= 1.5.0` and `wasi-sdk` for examples). Wrapping it behind an internal `fleet` trait (`PluginSandbox`) isolates downstream callers from upstream breaking changes.
3. **Host-Function Marshaling & Boundary Crossing Cost**: While Wasmtime in-process host calls cost nanoseconds, every Hyperlight host call triggers a **VM exit** across the hypervisor boundary. Chatty plugins (e.g., per-frame 60 Hz ROC Arcade entity callbacks or fine-grained DOM/canvas draws) will suffer severe latency amplification under `hyperlight-wasm`; coarse-grained request/response RPCs (one call per HTTP request, hook, or batch job) amortize VM exits cleanly.
4. **Wasmtime SFI CVE Surface**: Academic and industry audits (e.g., UCSD's _Segue & ColorGuard_, 2025) note that mismatches between Wasmtime's compiler and runtime address-space layout contracts are historically the most common source of Wasmtime isolation CVEs—precisely the class of bug that `hyperlight-wasm`'s second hardware wall neutralizes.
5. **Artifact Recompilation Discipline**: Both bare Wasmtime (`.cwasm`) and `hyperlight-wasm` (`.aot`) tie precompiled binaries to exact runtime versions. CI/CD pipelines in `fleet` must key cached AOT artifacts by `(wasm_sha256, runtime_version, target_arch)` and recompile automatically on security patch bumps.

## 5. Benchmarks, Performance & Cross-Platform / Wasm / Android Implications

- **Startup & Throughput Profile**:
  - Bare Wasmtime AOT (`.cwasm`) + pooling allocator achieves ~0.1 ms instantiation (~1–3 ms under Cranelift JIT) with ~15 MB baseline footprint and up to ~10x higher throughput on short-lived workloads vs. on-demand allocation (Spin 2.0 benchmark).
  - `hyperlight-wasm` and `hyperlight-unikraft` target **single-digit millisecond** cold/snapshot-restore latency—orders of magnitude faster than booting a Linux guest kernel in QEMU/Firecracker, while still ~10–50x heavier per call than an in-process Wasmtime function call.
- **Cross-Platform Matrix**:
  - **Linux `x86_64` & `aarch64` (Talos Homelab / Cloud Bare Metal)**: Full support for both bare Wasmtime and `hyperlight-wasm` `0.20.0` (KVM/MSHV).
  - **macOS Apple Silicon & Windows DevShells**: Both work locally (`HVF` on macOS, `WHP` on Windows), enabling developers to test `hyperlight-wasm` locally without Linux VMs.
  - **Android & Browser**: **Bare Wasmtime** (or browser WebAssembly engine) only—no Hyperlight hypervisor API is available to unprivileged Android apps or web pages.

## 6. Epistemic Classification: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `hyperlight-wasm` is a pre-1.0 Rust crate under the CNCF Sandbox Hyperlight project that embeds Wasmtime inside OS-free, virtual-device-free micro-VMs over KVM, MSHV, WHP, and macOS Hypervisor.framework.
  - `hyperlight-wasm` `0.20.0` (Dec 9, 2026) supports both `x86_64` and `aarch64`, tracks Wasmtime `48.0.11` and LTS `36.0.24`, uses AOT compilation (`hyperlight-wasm-aot`), and supports snapshot/restore state resets.
  - Wasmtime issues monthly major releases with 24-month LTS on multiples of 12 (`36.x`, `48.x`), supports async Rust execution, pooling allocators, fuel/epoch interruption, and requires `.cwasm` recompilation across patch versions.
  - Hardware VM isolation prevents a compromised guest from reading host process memory outside the VM's linear memory slice.
- **Vendor Claims**:
  - Microsoft / CNCF blog posts report single-digit millisecond snapshot-restore latency for Hyperlight micro-VMs (including `hyperlight-unikraft` `0.20.1` on an 8-vCPU Azure VM under nested KVM).
  - Zylos/Spin 2.0 benchmark summaries cite ~0.1 ms AOT instantiation, ~1–3 ms Cranelift JIT instantiation, ~15 MB footprint, and ~10x throughput gain from Wasmtime's pooling allocator.
- **Speculation / Open Questions**:
  - Exact VM-exit overhead for high-frequency WIT component calls on `developing-today/code`'s Talos Threadripper and Apple Silicon homelab nodes needs in-repo benchmarking before adopting `hyperlight-wasm` for chatty `fleet` hooks.
  - Upstream stabilization timeline for `hyperlight-wasm` `1.0` and built-in WASI HTTP/sockets defaults remains open.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet`**: Adopt a **two-tier plugin execution trait** (`PluginSandbox`):
  - **Tier 1 (Trusted / First-Party)**: Bare Wasmtime LTS (`36.x` or `48.x`) with pooling allocator, fuel/epoch limits, and `.cwasm` caching for internal `fleet` routing/policy filters.
  - **Tier 2 (Untrusted / Multi-Tenant)**: `hyperlight-wasm` `0.20.0` on KVM-enabled Talos worker pools for third-party webhooks, user-submitted agent tools, and untrusted Wasm components—pairing WIT capability contracts with hardware VM containment.
- **`Roc` & ROC Arcade**: Keep **bare Wasmtime** (and native/browser Wasm targets) for local ROC Arcade game hosts where 60 Hz frame loops require sub-microsecond host calls and must run on Android, macOS, Windows, and browsers. Use `hyperlight-wasm` **only** on server-side `fleet` tournament/leaderboard verifiers that replay untrusted user-submitted Roc Wasm binaries.
- **`Launchpad` & `Super`**: For `Launchpad` build/preview hooks or `Super` AI-agent code-execution sandboxes running untrusted Python/shell snippets, evaluate **`hyperlight-unikraft`** alongside Cloudflare Containers/Sandboxes to serve millisecond snapshot-restored micro-VMs on homelab Kubernetes without full Firecracker/Kata pod boot latency.
- **`id`**: `id`'s local-first device binaries (Android, desktop, CLI) cannot rely on KVM/HVF; keep any `id` policy/transform extensibility on bare Wasmtime or pure-Rust sans-I/O modules.

## 8. Related Research & Primary Citations

### Related Catalog Articles

- Primary deep dive: [Microsoft Hyperlight (`0.16`–`0.20.0`, 2025–2026)](./microsoft-hyperlight-016-to-020-2025-2026-os-free-micro-vm-hyperlight-wasm-unikraft-and-aarch64-2026.md)
- Companion Wasm runtime: [`wasm-tools` & Wasmtime Component Model Pipeline](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md)
- Companion Wasm optimizer: [Binaryen `wasm-opt` (`version_125`–`134.a`)](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)

### Primary External Citations

1. [`hyperlight-dev/hyperlight-wasm` — Official GitHub Repository & Architecture Docs](https://github.com/hyperlight-dev/hyperlight-wasm)
2. [Microsoft Open Source Blog — Hyperlight Wasm: Fast, Secure, and OS-Free (Mar 26, 2025)](https://opensource.microsoft.com/blog/2025/03/26/hyperlight-wasm-fast-secure-and-os-free/)
3. [CNCF Blog — Run Linux Applications in Hypervisor-Isolated Micro-VMs with Hyperlight (`hyperlight-unikraft`, Nov 9, 2026)](https://www.cncf.io/blog/2026/11/09/run-linux-applications-in-hypervisor-isolated-micro-vms-with-hyperlight/)
4. [Wasmtime Official Docs — Release Process, Monthly Cadence & 24-Month LTS Policy](https://docs.wasmtime.dev/stability-release.html)
5. [Wasmtime Official Docs — Maintainer Release Process & `.cwasm` Version Compatibility](https://docs.wasmtime.dev/contributing-release-process.html)
6. [UCSD (_Segue & ColorGuard_, Mar 2025) — SFI Performance, Wasmtime Pooling Allocator & Isolation CVE Analysis](https://cseweb.ucsd.edu/~dstefan/pubs/narayan:2025:segue.pdf)
7. [Zylos Research — WebAssembly Sandboxing for AI Agent Runtime Isolation (Mar 12, 2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)
8. [Cosmonic — Isolation for AI Agents: Container, Wasm & Micro-VM Defense-in-Depth](https://cosmonic.com/ai-sandbox/principles/isolation/)
