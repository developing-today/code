# Starter Draft: Aya `0.16.0` Pure-Rust eBPF Probes for `Fleet` Observability on Linux & Talos

- **Slug**: `aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md`](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Prototype a minimal pure-Rust `aya 0.16.0` + `aya-ebpf` CO-RE probe (using BTF map pinning by name and `tokio` ring-buffer consumption) inside `Fleet` to measure syscall/network tail latency on NixOS and Talos Linux nodes without introducing a Clang/`libbpf` build dependency.

## Open Questions for `r2` Promotion

1. How cleanly does `aya-ebpf` (`bpfel-unknown-none`) build inside our Nix flake alongside `Fleet` Rust crates?
2. What exact Talos Linux DaemonSet capabilities (`CAP_BPF`, `CAP_PERFMON`) and `/sys/fs/bpf` mounts are required for safe map-pin reuse?
3. When should `Fleet` use custom Aya probes vs. Perfetto `traced_probes` or Tetragon?
