# Aya (`0.14`–`0.16.0`, Oct 2026): Pure-Rust eBPF Userspace & Kernel CO-RE Without `libbpf` or Clang

- **Slug**: `aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md`](./aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md), [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Aya (`aya-rs/aya`, ~4,971 GitHub stars, 100% documented on docs.rs) is a pure-Rust eBPF library built for developer experience and operational simplicity: unlike `libbpf-rs` or `bcc`, Aya requires **no `libbpf` C library, no compiled kernel headers, and no C/Clang toolchain**—compiling both userspace loaders and kernel-space `aya-ebpf` programs directly with Rust/LLVM in seconds ([aya 0.16.0 on docs.rs](https://docs.rs/crate/aya/latest)). Across 2026 (`0.14.0` on June 24, 2026 → `0.15.0` on October 27, 2026 → **`0.16.0`** on October 28, 2026, tracking Rust `1.99.1`), Aya matured its BTF CO-RE safety and ergonomics with **BTF map pinning by name** (`#1791`), **pinned-map validation before reuse** (`#1825`), **BTF parser boundary validation** (`#1824` in `aya-obj 0.6.0`), and **unified type-safe TC attachment backends** (`#1811`) ([GitHub Releases](https://github.com/aya-rs/aya/releases), [docs.rs](https://docs.rs/crate/aya/latest)).

## Architecture & 2026 Capabilities

1. **Zero-C-Dependency BTF CO-RE**:
   - `Ebpf::load()` (replacing deprecated `Bpf` since `0.13.0`) parses embedded eBPF ELF bytecode (`include_bytes_aligned!`, requiring 4-byte alignment) and automatically loads `/sys/kernel/btf/vmlinux` for Compile Once – Run Everywhere (CO-RE) relocations across Linux kernel versions ([aya::Ebpf Docs](https://docs.rs/aya/latest/aya/type.Bpf.html), [docs.rs](https://docs.rs/crate/aya/latest)).
   - Supports function-call relocations, global data maps with initializers, `maps_disjoint_mut` for borrowing multiple BPF maps simultaneously without aliasing UB, and native async integration with **`tokio`** and `async-std`.
2. **`0.16.0` Hardening & Operability (Oct 2026)**:
   - **`aya-ebpf` BTF map pinning by name (`#1791`)** and **`aya` validation of pinned maps before reuse (`#1825`)** prevent subtle schema/key-size corruption when restarting eBPF daemons against existing `/sys/fs/bpf` pins.
   - **`aya-obj` BTF boundary validation (`#1824`)** hardens ELF/BTF parsing against malformed object inputs.
   - **Unified type-safe TC attachment (`#1811`)** abstracts legacy netlink TC vs. modern `tcx` attachment safely ([GitHub Releases](https://github.com/aya-rs/aya/releases)).

## Design Trade-Offs & Failure Modes

| Dimension               | Aya (`0.16.0`, Pure Rust)                                                 | `libbpf-rs` (Rust wrapper over C `libbpf`)     | Trade-Off                                                                       |
| :---------------------- | :------------------------------------------------------------------------ | :--------------------------------------------- | :------------------------------------------------------------------------------ |
| Build & Nix hygiene     | Pure Rust (no Clang/kernel headers/C `libbpf` build)                      | Requires `libbpf` C build + Clang for `.bpf.c` | Dramatically simpler hermetic Nix & cross-compile (`x86_64` ↔ `aarch64`) builds |
| Shared types            | Share `#[repr(C)]` structs directly between `aya-ebpf` and userspace Rust | Manual C-to-Rust `bindgen` structs             | Eliminates kernel/userspace struct-layout drift                                 |
| Kernel feature lag      | Reimplements CO-RE/BTF loader in `aya-obj`                                | Tracks upstream Linux `libbpf` immediately     | Bleeding-edge kernel BPF features may land in `libbpf` slightly earlier         |
| BPF verifier ergonomics | `aya-ebpf` compiles via nightly Rust `bpfel-unknown-none`                 | Mature Clang BPF backend                       | Nightly Rust BPF codegen occasionally needs verifier-friendly loop/bounds hints |

### Key Failure Modes

- **4-Byte Alignment Panic/Error on `Ebpf::load`**: Passing an unaligned `include_bytes!` slice instead of `include_bytes_aligned!` fails ELF parsing ([aya::Ebpf Docs](https://docs.rs/aya/latest/aya/type.Bpf.html)).
- **Kernel Privileges & Talos Immutability**: Loading eBPF programs requires `CAP_BPF` + `CAP_PERFMON` (or `CAP_NET_ADMIN` for XDP/TC) and `/sys/kernel/btf/vmlinux` enabled in the kernel; on Talos Linux, unprivileged pods cannot attach probes without explicit privileged DaemonSet security contexts.
- **`maps_disjoint_mut` Duplicate Name Panic**: Passing duplicate map names panics at runtime and checks duplicates in `O(n^2)` time ([aya::Ebpf Docs](https://docs.rs/aya/latest/aya/type.Bpf.html)).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `aya 0.16.0` shipped October 28, 2026 (`aya-obj 0.6.0`, `1,225/1,225` items documented, `1.3 MB` source size, `4,971` GitHub stars) ([docs.rs](https://docs.rs/crate/aya/latest), [GitHub Releases](https://github.com/aya-rs/aya/releases)).
  - Eliminates C toolchain / `libbpf` / kernel header dependencies and integrates with `tokio` ([docs.rs](https://docs.rs/crate/aya/latest)).
- **Gaps**:
  - Measure per-event ring-buffer overhead of an Aya kprobe/tracepoint collector vs. Perfetto `traced_probes` on our `Fleet` Linux nodes.

## Cross-Platform, Wasm & Android Implications

- **Linux-Only Kernel Surface**: eBPF is strictly Linux (desktop/server/Talos/Android Linux kernels); not applicable to Wasm, macOS, or Windows. On Android, non-root apps cannot load custom eBPF programs, so Aya targets our Linux `Fleet` and homelab infrastructure.

## Relevance to `developing-today/code`

- **`Fleet` Watchdog & Network Telemetry**: Aya lets us embed custom low-overhead XDP/TC packet counters, syscall/latency probes, and watchdog telemetry directly inside our Rust `Fleet` binaries with shared `#[repr(C)]` types and zero C/Clang Nix build baggage.
- **Next Action**: See starter prototype [`aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md`](./aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md).

## Primary Sources

- [aya 0.16.0 — Docs.rs](https://docs.rs/crate/aya/latest)
- [Releases · aya-rs/aya](https://github.com/aya-rs/aya/releases)
- [aya::Ebpf API Documentation](https://docs.rs/aya/latest/aya/type.Bpf.html)
