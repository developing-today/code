# Research Supplement: Kubernetes KEP-2254 -- cgroup v2 Support

- **Batch / Track**: `21513-b460` / Track F (`F610-F612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-2254 (`cgroups v2`): https://www.kubernetes.dev/resources/keps/2254/
  - Kubernetes Blog (2022-08-31), "Kubernetes 1.25: cgroup v2 graduates to GA": https://kubernetes.io/blog/2022/08/31/cgroupv2-ga-1-25/
  - Kubernetes Blog (2026-01-30), "New Conversion from cgroup v1 CPU Shares to v2 CPU Weight": https://kubernetes.io/blog/2026/01/30/new-cgroup-v1-to-v2-cpu-conversion-formula/

## 1. Architectural Shift from cgroup v1 to v2

KEP-2254 brought Linux cgroup v2 support to General Availability in Kubernetes 1.25, with kubelet automatically detecting and using cgroup v2 on hosts running a unified hierarchy. Compared with cgroup v1, cgroup v2 introduces:

- **Single unified hierarchy**: Replaces separate per-controller v1 trees with one coherent hierarchy and safer sub-tree delegation to containers.
- **Unified memory accounting**: Accounts for kernel/network memory allocations and non-immediate resource transitions such as page-cache writebacks, unlocking features like `MemoryQoS`.
- **Pressure Stall Information (PSI)**: Exposes kernel-level contention metrics for CPU, memory, and I/O.

## 2. Node and Runtime Prerequisites

Running Kubernetes on cgroup v2 requires aligned host, runtime, and monitoring layers:

- **Linux kernel**: Version 5.8 or later with cgroup v2 enabled (default on modern distributions including Container-Optimized OS >= M97, Ubuntu >= 21.10, Debian >= 11, Fedora >= 31, RHEL >= 9).
- **Container runtime**: `containerd` >= 1.4 or `CRI-O` >= 1.20.
- **Cgroup driver**: Both `kubelet` and the container runtime should use the `systemd` cgroup driver so a single manager owns the cgroup tree.
- **Monitoring and runtimes**: Stand-alone `cAdvisor` DaemonSets require >= v0.43.0; JVM workloads require cgroup v2-aware releases (such as OpenJDK 8u372 / 11.0.16 / 15+).

## 3. CPU Shares-to-Weight Mapping Evolution

In cgroup v1, Kubernetes mapped container CPU requests to `cpu.shares` (`milliCPU * 1024 / 1000`, default `1024`). Under cgroup v2, CPU weight spans `[1, 10000]` with default `100`:

- **Original linear mapping**: `cpu.weight = 1 + ((cpu.shares - 2) * 9999) / 262142`, which mapped 1 CPU (`1024` shares) down to `cpu.weight ~= 39` -- below the default weight `100` for non-Kubernetes system daemons -- and compressed small requests to poor sub-cgroup granularity.
- **Updated quadratic OCI conversion (2026)**: Maps the anchor points `(2 -> 1)`, `(1024 -> 100)`, and `(262144 -> 10000)` so a 1 CPU request receives `cpu.weight = 102` (aligned with default `100`) and `100m` CPU receives `cpu.weight = 17`, improving priority parity and sub-cgroup granularity. Monitoring tools should read CPU requests from the Pod spec rather than back-calculating from `cpu.weight`.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No cluster manifests, runtime code, or build configurations are modified.
