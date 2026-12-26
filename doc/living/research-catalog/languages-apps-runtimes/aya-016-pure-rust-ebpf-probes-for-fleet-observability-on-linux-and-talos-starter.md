# Aya `0.16.0` Pure-Rust eBPF Probes for Linux & Talos Observability

- **Slug**: `aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [`aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md`](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md)
  - [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
  - [`nix-lix-and-cloudflare-r2-binary-cache-2026.md`](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
  - [`../databases-authz-infra/talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter.md`](../databases-authz-infra/talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Evolution

Aya (`aya-rs/aya`) is a pure-Rust eBPF userspace loader and kernel-space framework (`aya-ebpf`, `aya-obj`, `aya-ebpf-macros`, `aya-ebpf-bindings`) that eliminates C `libbpf` runtime dependencies and kernel-header build pipelines ([Aya Releases](https://github.com/aya-rs/aya/releases)). Between `0.14.0` (June 2026) and **`0.16.0`** (October 28, 2026, alongside `aya-obj 0.6.0`, `aya-ebpf-macros 0.4.0`, and `aya-ebpf-bindings 0.3.0`, tracking Rust `1.99.1` / `nightly-2026-10-23`), Aya hardened production operability with **BTF map pinning by name** (`#1791`), **pinned-map validation before reuse** (`#1825`), **BTF parser boundary validation** (`#1824`), and **unified type-safe TC attachment backends** (`#1811`) ([Aya Releases](https://github.com/aya-rs/aya/releases)).

A critical architectural nuance verified from the Aya Book (checked October 19, 2026) is the **split status of CO-RE (Compile Once – Run Everywhere) in Rust**: while Aya's userspace loader fully applies CO-RE relocations against `/sys/kernel/btf/vmlinux` and `bpf-linker` emits BTF, **native `rustc` generation of CO-RE field-access relocation records remains in development** (Rust RFC `#3966`, tracking issue `#160616`). Ordinary Rust struct field accesses (`(*task).pid`) compile to fixed build-time byte offsets unless relocatable kernel-struct reads are placed in small C shims ([CO-RE Support in Rust and Aya](https://aya-rs.dev/book/aya/co-re/support.html)).

## 2. Architecture, Mechanics & State Model

### 2.1 Build Pipeline (`rustc` → LLVM Bitcode → `bpf-linker` → ELF)

1. **Dual-Toolchain Compilation**: Userspace crates compile with stable Rust, whereas `aya-ebpf` kernel programs compile with nightly Rust (`--component rust-src`) targeting `bpfel-unknown-none` to LLVM bitcode.
2. **Bitcode Linking & BTF Rewriting**: `bpf-linker` links and optimizes the LLVM bitcode and uses LLVM's BPF backend to emit an eBPF ELF object. With debug info and `--btf`, `bpf-linker` rewrites Rust-specific type names (such as `Foo<u8>`) into C-compatible BTF names accepted by the Linux kernel ([CO-RE Support in Rust and Aya](https://aya-rs.dev/book/aya/co-re/support.html)).
3. **Strict LLVM Version Lockstep**: Because `bpf-linker` consumes LLVM bitcode emitted by `rustc`, the LLVM major version linked into `bpf-linker` **must match the exact LLVM version used by the nightly `rustc`**. In hermetic Nix flakes, pinning both the nightly `rustc` toolchain and a matching `bpf-linker` derivation prevents bitcode version-mismatch failures.

### 2.2 Kernel-to-Userspace Event Transport (`RingBuf` vs. `PerfEventArray`)

- **`RingBuf` (Linux 5.8+, recommended)**: A single memory buffer shared across all CPUs where events arrive in reservation order even across cores. The kernel probe calls `EVENTS.reserve::<T>(0)` (writing directly into reserved ring-buffer memory without a stack copy) and `entry.submit(0)`. Buffer sizes must be a power-of-2 multiple of the host page size ([Getting Data to User Space](https://aya-rs.dev/book/start/getting-data-to-user-space)).
- **`PerfEventArray` (Linux 4.3+)**: Per-CPU buffers that remain unordered across cores and require userspace to poll every CPU buffer independently ([Getting Data to User Space](https://aya-rs.dev/book/start/getting-data-to-user-space)).
- **Tokio Async Consumption**: Userspace extracts the map via `RingBuf::try_from(bpf.take_map("EVENTS")?)` and registers the file descriptor with `tokio::io::unix::AsyncFd::register_with_interest(ring_buf, Interest::READABLE)`, draining items and verifying `item.len() == size_of::<T>()` before `read_unaligned()` ([Getting Data to User Space](https://aya-rs.dev/book/start/getting-data-to-user-space)).

### 2.3 BTF Map Pinning & Safe Daemon Restarts (`0.16.0`)

On daemon restarts (e.g., rolling DaemonSet upgrades), reusing pinned maps under `/sys/fs/bpf/<namespace>/` preserves in-flight counters and latency histograms without dropping telemetry. Aya `0.16.0` adds BTF map pinning by name (`#1791`) and validates pinned map metadata before reuse (`#1825`), preventing silent key/value schema corruption if a new binary changes a map's `#[repr(C)]` layout ([Aya Releases](https://github.com/aya-rs/aya/releases)).

## 3. Talos Linux Security Model & Deployment Surface

Talos Linux (`v1.12+` / `v1.14`) enforces Kernel Self-Protection Project (KSPP) controls by default ([Talos Default Hardening and CIS Compliance](https://docs.siderolabs.com/talos/v1.14/security/talos-default-hardening-and-cis-compliance)):

| Control Layer                    | Talos Default                                                                                                          | Impact on Aya eBPF DaemonSets                                                                                                                                                                         |
| :------------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Runtime sysctls**              | KSPP sysctls restrict kernel pointer exposure, `/proc` access, and unprivileged BPF (`talosctl get kernelparamstatus`) | Unprivileged pods cannot load eBPF programs; requires explicit `CAP_BPF` + `CAP_PERFMON` (plus `CAP_NET_ADMIN` for XDP/TC)                                                                            |
| **Pod Security Admission (PSA)** | Enforces `baseline`, warns/audits `restricted` by default                                                              | Target observability namespace must be explicitly labeled `pod-security.kubernetes.io/enforce=privileged` (or a narrowly scoped privileged DaemonSet namespace)                                       |
| **OS Immutability & Modules**    | Immutable root FS, no SSH/shell/package manager, `CONFIG_MODULE_SIG_FORCE` enabled                                     | Probes must ship as self-contained static binaries with embedded eBPF ELF (`include_bytes_aligned!`) and mount host `/sys/fs/bpf` (`Bidirectional` propagation) + read-only `/sys/kernel/btf/vmlinux` |
| **Seccomp Default**              | `defaultRuntimeSeccompProfileEnabled: true` on kubelet                                                                 | Custom DaemonSet containers invoking `bpf(2)` syscall must override seccomp (`Unconfined` or custom profile allowing `bpf` and `perf_event_open`)                                                     |

## 4. Tool Selection: Custom Aya Probes vs. Perfetto vs. Tetragon

| Dimension                    | Aya `0.16.0` (Custom Rust eBPF)                                                                                           | Perfetto `traced_probes`                                                 | Cilium Tetragon                                                                                  |
| :--------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- |
| **Primary Strength**         | Custom low-overhead XDP/TC/syscall probes sharing `#[repr(C)]` types directly with Rust services                          | System-wide Linux/Android ftrace + userspace SDK traces with PerfettoSQL | Turnkey Kubernetes runtime security observability & in-kernel policy enforcement (`modern_ebpf`) |
| **Kernel Field Portability** | Loader supports CO-RE; pure-Rust `rustc` CO-RE relocations still in development (use C shims for `task_struct` internals) | Built-in kernel tracepoints/ftrace                                       | Ships pre-built CO-RE BTF programs                                                               |
| **Operational Fit**          | Domain-specific network/protocol tail-latency probes embedded directly in Rust daemons                                    | Cross-stack CPU/scheduler/app trace correlation                          | Cluster-wide security detection (syscalls, file writes, privilege escalation)                    |

## 5. Design Trade-Offs, Failure Modes & Mitigations

1. **Implicit Struct Padding Verifier Rejections**: In `#[repr(C)]` structs shared between `-common`, kernel, and userspace, uninitialized compiler padding (e.g., `u16` followed by `u32`) causes BPF verifier `invalid indirect read from stack` errors or leaks stale ring-buffer bytes to userspace. Always widen fields (e.g., `u32` port) or add explicit zeroed `_padding` fields instead of `#[repr(packed)]` ([Getting Data to User Space](https://aya-rs.dev/book/start/getting-data-to-user-space)).
2. **Pure-Rust CO-RE Offset Drift Across Kernel Upgrades**: Reading kernel-internal structs directly in pure Rust without C shims hardcodes compile-time field offsets and silently reads wrong memory after a Talos kernel bump. Restrict pure-Rust probes to stable ABI contexts (`XdpContext`, tracepoint args, `SkBuff`) or isolate kernel-struct reads in minimal C CO-RE shims until Rust RFC `#3966` lands ([CO-RE Support in Rust and Aya](https://aya-rs.dev/book/aya/co-re/support.html)).
3. **Unaligned ELF Embed**: Using `include_bytes!` instead of `aya::include_bytes_aligned!` fails ELF loading because eBPF object parsing requires 4-byte alignment.
4. **Ring-Buffer Backpressure Drops**: When `EVENTS.reserve()` returns `None`, events are dropped silently unless the probe increments an atomic drop counter in a companion `PerCpuArray` map.
5. **No `struct_ops` Registration Yet**: Aya's loader supports `__ksym` externs and `kfunc` calls, but does not yet support `struct_ops` registration ([CO-RE Support in Rust and Aya](https://aya-rs.dev/book/aya/co-re/support.html)).

## 6. Cross-Platform, Wasm & Android Implications

- **Linux-Only**: eBPF is strictly a Linux kernel subsystem; Wasm, macOS, and Windows hosts cannot load Aya programs.
- **Android**: While Android runs a Linux kernel with eBPF support for platform daemons, unprivileged Android apps cannot invoke `bpf(2)`. Use Perfetto / Android 17 `ProfilingManager` for Android client telemetry, reserving Aya for Linux/Talos servers.

## 7. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `aya 0.16.0` (Oct 28, 2026), `aya-obj 0.6.0` / `aya-ebpf-macros 0.4.0` (Oct 27, 2026), and PRs `#1791`, `#1811`, `#1820`, `#1824`, `#1825` are verified from [Aya GitHub Releases](https://github.com/aya-rs/aya/releases).
  - Native `rustc` CO-RE relocation emission being in development (RFC `#3966`, issue `#160616`), `bpf-linker` LLVM version lockstep, and `struct_ops` absence are verified from [CO-RE Support in Rust and Aya](https://aya-rs.dev/book/aya/co-re/support.html).
  - `RingBuf` (Linux 5.8+) vs. `PerfEventArray` (Linux 4.3+), explicit padding rules, and `tokio::io::unix::AsyncFd` integration are verified from [Getting Data to User Space](https://aya-rs.dev/book/start/getting-data-to-user-space).
  - Talos v1.14 KSPP sysctls (restricting unprivileged BPF), PSA `baseline` enforcement, `CONFIG_MODULE_SIG_FORCE`, and `defaultRuntimeSeccompProfileEnabled: true` are verified from [Talos Default Hardening and CIS Compliance](https://docs.siderolabs.com/talos/v1.14/security/talos-default-hardening-and-cis-compliance).
- **Vendor Claims**:
  - Aya's claim that release builds complete "in a matter of seconds" without C toolchains is from crate documentation and depends on warm Cargo/Nix caches and pre-built `bpf-linker`.
  - Sidero Labs' description of Tetragon's in-kernel enforcement hooks being unbypassable from compromised container userspace is from Talos Director documentation.
- **Speculation / Open Unknowns**:
  - Exact CPU and memory overhead of an embedded Aya `RingBuf` tail-latency probe vs. Perfetto `traced_probes` under high packet rates on our Threadripper Talos cluster remains unmeasured and requires a live benchmark.
  - Exact timeline for Rust RFC `#3966` stabilizing native Rust CO-RE relocations is unknown.

## Supplemental: Relevance to `developing-today/code`

- **`Fleet`**: Embed a focused Aya `0.16.0` XDP/TC and socket-latency probe inside a dedicated `fleet-probe` DaemonSet for QUIC/WireGuard/mesh tail-latency metrics using `RingBuf` + `tokio` `AsyncFd` and BTF map pinning by name (`#1791`/`#1825`). Keep probes on stable ABI contexts (avoiding `task_struct` internals) so the build stays 100% pure Rust without C shims. Use Tetragon for cluster-wide security enforcement and Perfetto for deep CPU/app flamegraphs rather than reimplementing them in Aya.
- **Nix Flake Hygiene**: Pin `nightly` (`rust-src`) and a matching LLVM-aligned `bpf-linker` in a dedicated optional flake output so standard `id`, `Roc`, `Launchpad`, and `Super` builds never pull nightly Rust or LLVM BPF toolchains.
- **`id`, `Roc`, `Launchpad`, `Super`**: No direct eBPF runtime dependency in browser/Wasm/Android/Workers tiers; `Fleet` eBPF telemetry feeds back into `Super` and `Launchpad` operational dashboards to diagnose edge-to-origin QUIC and relay tail latency.

## 8. Primary Sources

1. [Releases · aya-rs/aya (GitHub, Oct 2026)](https://github.com/aya-rs/aya/releases)
2. [CO-RE Support in Rust and Aya — The Aya Book (Checked Oct 19, 2026)](https://aya-rs.dev/book/aya/co-re/support.html)
3. [Getting Data to User Space — The Aya Book](https://aya-rs.dev/book/start/getting-data-to-user-space)
4. [Talos Default Hardening and CIS Compliance — Sidero Documentation (v1.14)](https://docs.siderolabs.com/talos/v1.14/security/talos-default-hardening-and-cis-compliance)
