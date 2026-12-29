# AWS Firecracker (NSDI 2020): Lightweight Virtualization for Serverless

- **Batch**: `21513-b225` (`code-producer-seat`, Track A `A298`-`A300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: A. Agache, M. Brooker, A. Iordache, A. Liguori, R. Neugebauer, P. Piwonka, and D.-M. Popa, _Firecracker: Lightweight Virtualization for Serverless Applications_, 17th USENIX NSDI, February 2020 (`https://files.usenix.org/s3fs-public/cdn/nsdi20-paper-agache.pdf`)

## 1. Motivation: Hardware Isolation at Container Density

Multi-tenant serverless platforms (AWS Lambda, AWS Fargate) require executing untrusted tenant code on shared bare-metal hosts without sacrificing startup latency or packing density. Standard Linux containers share a single host kernel (exposing a large syscall attack surface and side-channel risks), whereas traditional QEMU-based VMs emulate dozens of legacy devices (PCI, USB, BIOS, graphics) with higher memory overhead and slower boot times.

Firecracker is a minimalist KVM-based Virtual Machine Monitor (VMM) written in **Rust** designed specifically for Linux/OSv serverless MicroVMs:

- **Startup latency**: Boots to running guest code in under **125 ms**.
- **Memory overhead**: Under **5 MiB** of VMM memory overhead per MicroVM, enabling thousands of MicroVMs per physical host.
- **Minimal device model**: Exposes only `virtio-net` (backed by host TAP devices), `virtio-block` (~1,400 lines of Rust; block devices chosen deliberately over host filesystem passthrough to shrink kernel attack surface), `virtio-vsock` (translated to host `AF_UNIX`), a serial console, and a single keyboard reset key.

## 2. API-Driven Lifecycle Control

Instead of CLI flag parsing or shell spawning, each Firecracker process exposes a **REST API over a Unix domain socket**. The host orchestrator sends structured HTTP PUT/POST requests to configure vCPU/memory topology, kernel image, rootfs block device, TAP networking, and optional MicroVM Metadata Service (MMDS), then issues `InstanceStart`.

## 3. Defense-in-Depth Isolation Model

Firecracker pairs hardware virtualization with strict host-process sandboxing:

1. **KVM + Nested Page Tables**: Hardware virtualization isolates guest memory and traps privileged instructions.
2. **Per-thread `seccomp-bpf` allowlists**: Compiled at build time from JSON policies and installed before guest code executes (~24 syscalls for vCPU threads, ~31 for the API thread, ~50 for the VMM thread). Filters cannot be relaxed once installed.
3. **Jailer binary**: Launches each Firecracker process inside isolated Linux namespaces, cgroups, and `chroot` with minimal privileges so even a hypothetical VMM escape lands in a tightly constrained jail.
4. **Side-channel and host mitigations**: Production multi-tenant deployments disable SMT (Hyper-Threading), swap, and Kernel Samepage Merging (KSM), enable kernel mitigations (KPTI, IBPB, IBRS, L1TF cache flushes, SSBD), and patch fleets via immutable host re-imaging.

## 4. Trade-Offs and Boundaries

Firecracker intentionally omits PCI passthrough (GPUs), live migration, Windows guests, and nested virtualization. Workloads needing those features require Cloud Hypervisor or QEMU/VFIO instead.

- **Primary Source**: A. Agache, M. Brooker, A. Iordache, A. Liguori, R. Neugebauer, P. Piwonka, and D.-M. Popa, _Firecracker: Lightweight Virtualization for Serverless Applications_, 17th USENIX NSDI, February 2020 (`https://files.usenix.org/s3fs-public/cdn/nsdi20-paper-agache.pdf`)
