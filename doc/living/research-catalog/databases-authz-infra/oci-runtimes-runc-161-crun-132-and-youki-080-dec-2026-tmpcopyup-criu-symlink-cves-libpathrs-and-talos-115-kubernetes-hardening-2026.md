# Low-Level OCI Runtimes (`runc` 1.6.1, `crun` 1.32 & `youki` 0.8.0) — Dec 2026 `tmpcopyup`/CRIU Symlink CVEs, `libpathrs`, and Talos 1.15 / Kubernetes Hardening

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Quarterly (next refresh: `2027-03-31`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `fleet` (Talos Linux + Kubernetes `1.38` nodes), `launchpad` (CI/CD & multi-tenant build/runtime isolation), Threadripper homelab, and developer workstations (Podman / Docker / containerd)

---

## 1. Executive Summary

Low-level Open Container Initiative (OCI) runtimes sit directly on the Linux kernel boundary: each reads an OCI `config.json` bundle, creates namespaces and cgroups, prepares mounts (`pivot_root`, `/dev`, `/proc`, `tmpcopyup`), applies seccomp/AppArmor/SELinux profiles, spawns container PID 1, and exits. In November–December 2026, two coordinated classes of symlink-resolution vulnerabilities hit both **`runc`** (Go reference runtime) and **`crun`** (C runtime, default in Podman and CRI-O), establishing a hard late-2026 security floor:

1. **December 17, 2026 `tmpcopyup` symlink race (`runc` `CVE-2026-151720` / `GHSA-xvf6-j2xc-68w3`, CVSS v4 `7.3`; `crun` `CVE-2026-133553` / `GHSA-pr58-cg48-f76c`, CVSS `7.8`)**: When mounting with the `tmpcopyup` option (used by Podman and CRI-O, not enabled by default in `containerd`), both runtimes followed symlinks during mountpoint copy-up / destination lookup, enabling a container sharing a writable volume to read or write host files. Fixed in **`runc` `v1.6.1`**, **`v1.5.4`**, and **`v1.4.5`** ([opencontainers/runc releases](https://github.com/opencontainers/runc/releases)), and **`crun` `1.32`** ([containers/crun releases](https://github.com/containers/crun/releases)).
2. **November 12, 2026 CRIU checkpoint/restore host bind-mount escape (`runc` `CVE-2026-119101`; `crun` `CVE-2026-115520`; CRIU `CVE-2026-119614`)**: Crafted symlinks in an untrusted container rootfs confused external mount naming during CRIU checkpointing so `restore` bind-mounted an arbitrary host directory read-write into the restored container. Fixed in `runc` `v1.5.3` / `v1.6.0` and `crun` `1.31` (alongside `crun` `CVE-2026-115521` / `GHSA-jj7h-4c3m-j6wf`, a fallback read-only remount bypass).
3. **Talos Linux `v1.15.0` (Dec 23, 2026) already ships the patched floor**: Talos `v1.15.0` bundles **`runc 1.6.1`**, `containerd 2.3.9`, `Kubernetes 1.38.0`, and `Linux 7.3.10`, while the `v1.14.x` maintenance stream ships **`runc 1.5.4`** ([siderolabs/talos releases](https://github.com/siderolabs/talos/releases)).
4. **Rust `youki` `v0.8.0` (Nov 23, 2026)** is mature as an embeddable CNCF Sandbox `libcontainer` crate with ~3 MB static `musl` binaries and newly added `tmpcopyup` support (`#3769`), but upstream documentation still warns that `youki` expects `systemd` as init system—making it **unsuitable as a default replacement for `runc` on systemd-less Talos Linux** without explicit `cgroupfs` validation and a `tmpcopyup` symlink-safety audit.

---

## 2. Architecture & Ecosystem Comparison (Late 2026)

All three runtimes implement the OCI Runtime Specification (`create`, `start`, `state`, `kill`, `delete`, `exec`, `update`, `checkpoint`/`restore`), invoked by high-level CRI daemons (`containerd` via `containerd-shim-runc-v2`, `CRI-O`, or `Podman`/`conmon`).

| Dimension                      | `runc` (`v1.6.1` / `v1.5.4`)                                     | `crun` (`1.32`)                                                      | `youki` (`v0.8.0`)                                             |
| :----------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------------------- |
| **Language / Governance**      | Go (+ optional Rust `libpathrs 0.2.7`), OCI                      | C (`libcrun`), Containers org (Red Hat-led)                          | Rust (`libcontainer` / `libcgroups`), CNCF Sandbox             |
| **License**                    | Apache-2.0                                                       | GPL-2.0-or-later (`libcrun`: LGPL-2.1-or-later)                      | Apache-2.0                                                     |
| **Latest 2026 Release**        | `v1.6.1` (Dec 17, 2026)                                          | `1.32` (Dec 17, 2026)                                                | `v0.8.0` (Nov 23, 2026)                                        |
| **Default In**                 | Docker Engine, `containerd`, Talos Linux                         | Podman, CRI-O (since 1.31)                                           | Opt-in (`containerd` / Docker / `talos-extensions`)            |
| **Binary Footprint (`amd64`)** | ~8.02 MB static (`runc.amd64`)                                   | Sub-MB dynamic / static `-disable-systemd`                           | ~3.16–3.29 MB (`gnu`/`musl`)                                   |
| **Memory-Safety Posture**      | GC-managed Go + C `nsexec` bootstrap + optional Rust `libpathrs` | Manual C (added `--enable-sanitizers` / `--enable-werror` in `1.32`) | Memory-safe Rust (unsafe FFI only at Linux syscall boundaries) |
| **Non-`systemd` (`cgroupfs`)** | First-class (`runc` default on Talos)                            | First-class (`-disable-systemd` release builds)                      | Caveat: upstream docs state `youki` expects `systemd` init     |
| **MicroVM / Wasm Extensions**  | None (separate `runsc` / `kata` shims)                           | Built-in `krun` (`libkrun` microVM + `passt` / TAP) & Wasm handlers  | Built-in `wasmer` / `wasmtime` crate integrations              |

_Sources: [opencontainers/runc releases](https://github.com/opencontainers/runc/releases), [containers/crun releases](https://github.com/containers/crun/releases), [youki-dev/youki releases](https://github.com/containers/youki/releases), [Kiri OCI runtime comparison (Dec 2026)](https://runkiri.com/blog/posts/crun-vs-runc-vs-youki/), [Youki Basic Setup Docs](https://youki-dev.github.io/youki/user/basic_setup.html)._

---

## 3. Deep Dive: `runc` `v1.6.0`–`v1.6.1` & `libpathrs`

### 3.1 Key `v1.6.0` (Nov 27, 2026) & `v1.6.1` (Dec 17, 2026) Changes

- **`CVE-2026-151720` (`GHSA-xvf6-j2xc-68w3`)** in `v1.6.1`, `v1.5.4`, and `v1.4.5`: Fixed symlink-following during `tmpcopyup` mountpoint copy-up (affecting Podman and CRI-O deployments where a container shares a writable volume with the container being started). Static release binaries also bumped `libseccomp` to **`2.6.2`** (`#5655`, `#5656`) and bundled **`libpathrs-0.2.7`** ([opencontainers/runc releases](https://github.com/opencontainers/runc/releases)).
- **`CVE-2026-135844`** in `v1.6.0` & `v1.5.4` (`moby/sys/user v0.5.1`, `#5631`): Fixed unbounded reads when parsing `/etc/passwd` and `/etc/group` inside `runc init` (a malicious image with a giant `/etc/passwd` could trigger excessive CPU/memory consumption when `HOME` was unset) ([runc CHANGELOG.md](https://github.com/opencontainers/runc/blob/main/CHANGELOG.md)).
- **`CVE-2026-119101`** in `v1.5.3` & `v1.6.0-rc.2` (Nov 12, 2026): Prevented crafted rootfs symlinks from confusing CRIU external-mount naming during checkpoint/restore to bind-mount arbitrary host directories read-write; `runc restore` also stopped making read-only bind mounts temporarily writable during mount preparation.
- **Rootless & cgroup v2 correctness (`v1.6.0`)**:
  - Fixed a buffer overflow in `runc init` when more than 5 user-namespace ID mappings are configured via `newuidmap`/`newgidmap` (`failed to execv: Bad address`); now supports up to **340 mappings** (the Linux kernel limit, `#5507`).
  - When a container lacks its own cgroup namespace, `runc` now bind-mounts the existing `/sys/fs/cgroup` hierarchy instead of mounting a new cgroup v2 instance, preventing silent mutation of host mount options such as `nsdelegate` (`#5258`, `#5267`).
  - Switched to `opencontainers/cgroups v0.1.2` (`#5612`, `#5623`), removing the transitive `cilium/ebpf` (and indirect crypto) dependency tree, fixing systemd CPU quota overflow / `cpu.max` rounding, and adding `zswap` unified resource support.
  - Added `THREAT_MODEL.md` (`#5361`, `#5566`) clarifying what `runc` treats as a vulnerability vs. out-of-scope host misconfiguration.

### 3.2 `libpathrs 0.2.7`: Rust Path-Safety Inside Go `runc`

A defining architectural shift in `runc` `1.4`–`1.6` is optional linkage against **`libpathrs`** (bundled as `libpathrs-0.2.7.tar.xz` in `v1.6.1` release assets)—a Rust library implementing safe `openat2(RESOLVE_IN_ROOT | RESOLVE_BENEATH)` path resolution with kernel-fallback emulation on older kernels. Because Go's runtime creates multiple OS threads before `nsexec` enters container namespaces and historically struggled with TOCTOU symlink races across `procfs` and container rootfs mounts, delegating path resolution to `libpathrs` systematically eliminates an entire class of symlink-traversal escapes without rewriting `runc` from scratch.

---

## 4. Deep Dive: `crun` `1.30`–`1.32` & `krun`

### 4.1 2026 Security Floor & Regressions

`crun` remains the fastest and leanest OCI runtime (written in C, default in Podman and CRI-O), but 2026 highlighted the audit burden of manual C mount/namespace handling:

- **`1.30` / `1.30.1`**: Fixed **`CVE-2026-88264`** (`/dev/console` symlink caused `crun` to create a root-owned file on the host before `pivot_root`), **`CVE-2026-88265`** (CVSS 3.1 `5.6` — `/dev/null` symlink hijacked stdio descriptors and `chown`ed a host bind-mounted file to the container user; now strictly validates char device `1:3`, [NVD CVE-2026-88265](https://nvd.nist.gov/vuln/detail/CVE-2026-88265)), and **`CVE-2026-84042`** (rootful `krun` with `passt` confinement bypass).
- **`1.31` (Nov 12, 2026)**: Fixed **`CVE-2026-115520`** (CRIU checkpoint/restore arbitrary host bind-mount escape, [CIRCL CVE-2026-115520](https://cve.circl.lu/cve/CVE-2026-115520)) and **`CVE-2026-115521`** (`GHSA-jj7h-4c3m-j6wf` — fallback remount symlink redirect leaving a read-only rootfs writable, [CVE-2026-115521](https://www.cve.org/CVERecord?id=CVE-2026-115521)).
- **`1.32` (Dec 17, 2026, commit `c5854df`)**: Fixed **`CVE-2026-133553`** (`GHSA-pr58-cg48-f76c`, CVSS `7.8` — `tmpcopyup` mount-destination lookup symlink race), repaired a `1.29` regression where `mount_setattr()` dropped `MS_REC` on `rslave` mounts (allowing a container bind-mounting `/dev` to clobber host `devpts`), added `--enable-werror` and `--enable-sanitizers` build flags, published `crun.keyring`, and added TAP-backed networking + render server support for `krun` ([containers/crun releases](https://github.com/containers/crun/releases)).

### 4.2 Licensing & `krun` MicroVM Bridge

Unlike `runc` and `youki` (both Apache-2.0), `crun` is **GPL-2.0-or-later** (`libcrun` is LGPL-2.1-or-later). Invoking `crun` as an external OCI binary via `containerd` or `Podman` has no copyleft contagion for container workloads, whereas static embedding of `libcrun` into proprietary or Apache/MIT Rust binaries requires LGPL/GPL compliance review. `crun`'s `krun` handler provides a compelling middle ground for KVM-capable Linux hosts (using `libkrun` microVMs with `passt` or TAP networking), though on Talos Linux, `gVisor` (`runsc`) and `Firecracker`/`Cloud Hypervisor` (via Kata or Talos Hypervisor) remain better integrated.

---

## 5. Deep Dive: `youki` `v0.8.0` (Rust OCI Runtime)

`youki` `v0.8.0` (Nov 23, 2026) demonstrates steady OCI conformance progress ([youki-dev/youki releases](https://github.com/containers/youki/releases)):

- **New features & parity**: Added `tmpcopyup` mount option (`#3769`), PTY-to-host stdio bridging (`#3639`), `DeviceAllow`/`DevicePolicy` systemd cgroup controller (`#3721`), CRIU `page-server` (`#3777`), `youki update --blkio-weight` (`#3698`), `SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV` (`#3404`), and `runc`-compatible `youki spec` / `youki list` outputs (`#3834`, `#3864`).
- **Hardening**: Scoped `pivot_root` `rslave` propagation to the old root only (`#3621`), hardened cgroup path handling (`#3807`), rejected duplicate namespace types (`#3782`), and set `SOCK_CLOEXEC` on D-Bus sockets (`#3744`).
- **Embeddable Rust crates**: `libcontainer`, `libcgroups`, and `liboci-cli` are Apache-2.0 crates that can be embedded directly in Rust sandboxing or developer tools (e.g., future `launchpad` local sandbox runners) without shelling out to `runc`.
- **Critical operational caveats**:
  1. **Systemd expectation**: Upstream `youki` documentation explicitly notes that `youki` currently expects `systemd` as the host init system ([Youki Basic Setup](https://youki-dev.github.io/youki/user/basic_setup.html)). Although community Talos extensions exist (`container-registry/talos-extensions`), Talos runs `machined` (no `systemd`) and `cgroupfs`, so `youki` should not replace `runc` on Talos production clusters until `systemd`-free builds are first-class upstream.
  2. **`tmpcopyup` audit gap**: `youki` merged `tmpcopyup` (`#3769`) just three weeks before `CVE-2026-151720` (`runc`) and `CVE-2026-133553` (`crun`) were disclosed. Any Podman/CRI-O deployment evaluating `youki` `v0.8.0` with shared writable volumes should verify `youki`'s `tmpcopyup` implementation does not follow symlinks before production use.

---

## 6. Performance & Startup Benchmarks

Published upstream microbenchmarks illustrate the language-runtime trade-off (note: these are single-host vendor/upstream measurements on older minor releases and must be re-benchmarked on target Threadripper / ARM64 hardware before making latency-driven switches):

- **`youki` README `hyperfine` benchmark** (create + start + delete of 1 container, ≥100 runs after 10 warm-ups, caches dropped, Ubuntu 22.04.4 / Linux 6.5 / 16 cores / 64 GB): **`crun 1.15` = `47.3 ms`**, **`youki 0.3.3` = `111.5 ms`**, **`runc 1.1.7` = `224.6 ms`** ([Kiri OCI runtime comparison](https://runkiri.com/blog/posts/crun-vs-runc-vs-youki/)).
- **`crun` README sequential benchmark** (100 sequential `/bin/true` containers): **`crun` = `1.69 s`** vs. **`runc` = `3.34 s`**.
- **Practical Kubernetes / Talos takeaway**: In Kubernetes pods managed by `containerd`, image pull, overlayfs mount, CNI (Cilium) network setup, and kubelet reconciliation dominate cold-start time; saving ~100–170 ms on `runc` spawn rarely justifies leaving Talos's default, first-class-tested `runc 1.6.1` runtime unless running high-churn serverless/FaaS burst pods (where `crun` via a dedicated `RuntimeClass` or Cloudflare Containers / Firecracker microVMs is the right lever).

---

## 7. Failure Modes, Standards & Cross-Platform Implications

- **Shared-kernel blast radius**: Neither `runc`, `crun`, nor `youki` defends against Linux kernel vulnerabilities such as DirtyWrap (`CVE-2026-145930` kTLS escape). Untrusted multi-tenant code (e.g., `launchpad` user-submitted builds or AI agent execution) must layer **Pod User Namespaces** (GA in Kubernetes `1.36+`) and/or a **microVM / user-space kernel boundary** (`gVisor`, `Kata`/`Firecracker`, `Cloud Hypervisor`, or `crun`+`krun`).
- **OCI Runtime Spec & Mount API drift**: `crun`'s `1.29` `mount_setattr()` `MS_REC` regression and `OPEN_TREE_NAMESPACE` pinned-namespace edge cases show that adopting newer Linux mount APIs (`open_tree`, `move_mount`, `mount_setattr`) requires strict conformance testing against Kubernetes CDI devices and user-namespaced pods.
- **Cross-platform / Wasm / Android**: OCI runtimes are Linux-only (macOS/Windows rely on Linux VMs). Both `crun` and `youki` (`wasmer`/`wasmtime`) can dispatch OCI-packaged Wasm workloads directly, offering a lighter path than spinning full Linux rootfses for sandboxed plugins, while Android builds/tests in CI still run inside Linux containers where `runc` `v1.6.1` + rootless user-namespace mappings (up to 340 IDs) improve non-root CI ergonomics.

---

## 8. Concrete Relevance & Recommendations for `developing-today/code`

1. **Talos Linux (`fleet` & homelab) — Stay on `runc 1.6.1` via Talos `v1.15.0` (or `v1.14.x` with `runc 1.5.4`)**:
   - Talos `v1.15.0` (Dec 23, 2026) already ships `runc 1.6.1` + `containerd 2.3.9` + `Linux 7.3.10`, clearing `CVE-2026-151720`, `CVE-2026-135844`, and `CVE-2026-119101` out of the box.
   - Because Talos uses `containerd` (not Podman/CRI-O), `tmpcopyup` is not active by default, but upgrading to the `1.6.1` / `1.5.4` floor ensures `libseccomp 2.6.2`, `libpathrs 0.2.7`, and host cgroup v2 `nsdelegate` safety.
   - Do **not** switch Talos default runtime to `youki` while upstream requires `systemd`; if ultra-fast container spawn is ever needed for a burst workload, add `crun >= 1.32` (`-disable-systemd`) strictly as an opt-in `RuntimeClass` via `/etc/cri/conf.d/20-custom.part` ([OneUptime Talos containerd guide](https://oneuptime.com/blog/post/2026-03-03-configure-containerd-runtime-in-talos-linux/view)).
2. **Developer Workstations & CI Runners (Podman / CRI-O)**:
   - Immediately enforce **`crun >= 1.32`** (for Podman defaults) or **`runc >= 1.6.1` / `1.5.4` / `1.4.5`** on every Linux workstation and Nix/CI runner using Podman, since Podman actively uses `tmpcopyup` and is directly exposed to `CVE-2026-151720` / `CVE-2026-133553`.
3. **`launchpad` / Multi-Tenant Untrusted Execution**:
   - Treat `runc`/`crun`/`youki` strictly as trusted-or-semi-trusted OCI isolation; pair with Kubernetes Pod User Namespaces (KEP-127) and route untrusted agent/build jobs to `gVisor` or `Firecracker`/`Cloud Hypervisor` microVMs.
   - Keep `youki`'s `libcontainer` crate on the watchlist for future Rust-native local sandbox tooling in `developing-today/code` (Apache-2.0, zero Go runtime overhead), contingent on verifying `tmpcopyup` symlink safety.

---

## 9. Related Catalog Articles

- [containerd 2.3 LTS & 2.4 (Dec 2026 CVE Floor & Talos Hardening)](./containerd-23-lts-and-24-dec-2026-cve-2026-156993-156994-154489-floor-17-20-eol-cliff-proc-interrupts-masking-and-talos-fleet-hardening-2026.md)
- [DirtyWrap (`CVE-2026-145930`) Linux kTLS Container Escape & Talos 1.15.0 GA Hardening](./dirtywrap-cve-2026-145930-linux-ktls-container-escape-and-talos-115-0-ga-hardening-2026.md)
- [Talos 1.16 Alpha & Omni 1.15.2 (Dec 2026 Hardening & KVM Isolation)](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [Firecracker v1.14–v1.17 & Cloud Hypervisor v51–v55 vs. gVisor & Kata](./firecracker-v114-to-v117-and-cloud-hypervisor-v51-to-v55-2025-2026-rust-vmm-vfio-sev-snp-uffd-snapshots-uaf-cves-and-vs-gvisor-kata-for-fleet-talos-and-homelab-2026.md)
- [Kubernetes 1.38 ("The Lotus of the Heart", Dec 2026)](./kubernetes-138-the-lotus-of-the-heart-dec-2026-pod-level-resources-dra-partitionable-devices-was-beta-dynamic-containers-and-30-removed-gates-for-talos-and-fleet-2026.md)
- [Kubernetes 1.36 Security GA Primitives (Pod User Namespaces & OCI VolumeSource)](./kubernetes-136-security-ga-primitives-pod-user-namespaces-kep127-oci-volumesource-kep4639-kubelet-authz-kep2862-and-cve-2026-126533-1368-floor-on-talos-113-to-114-for-fleet-and-launchpad-2026.md)
- [BuildKit v0.35.0–v0.35.2 (Dec 2026 9-CVE Floor vs. Nix+R2 Cache)](./buildkit-0350-to-0352-dec-2026-nine-cve-floor-git-tag-cache-poisoning-state-dir-escape-remote-builders-and-vs-nix-r2-cache-for-fleet-and-launchpad-2026.md)

---

## 10. Primary Citations

1. Open Container Initiative — [`opencontainers/runc` Releases (`v1.6.1`, `v1.5.4`, `v1.4.5`, `v1.6.0`, `v1.5.3`)](https://github.com/opencontainers/runc/releases) & [`CHANGELOG.md`](https://github.com/opencontainers/runc/blob/main/CHANGELOG.md)
2. Containers Organization — [`containers/crun` Releases (`1.30`–`1.32`)](https://github.com/containers/crun/releases)
3. CVE / NVD / CIRCL Advisories — [`CVE-2026-115521`](https://www.cve.org/CVERecord?id=CVE-2026-115521), [`CVE-2026-115520` (CIRCL)](https://cve.circl.lu/cve/CVE-2026-115520), [`CVE-2026-88265` (NVD)](https://nvd.nist.gov/vuln/detail/CVE-2026-88265), [`CVE-2026-151720` (Alpine Security Tracker)](https://security.alpinelinux.org/vuln/CVE-2026-151720)
4. Youki Project — [`youki-dev/youki` Releases (`v0.8.0`)](https://github.com/containers/youki/releases) & [Basic Setup Documentation](https://youki-dev.github.io/youki/user/basic_setup.html)
5. Sidero Labs — [`siderolabs/talos` Releases (`v1.15.0` / `runc 1.6.1`)](https://github.com/siderolabs/talos/releases)
6. Kiri — [crun vs runc vs youki (and krun): the OCI runtimes compared (Dec 7, 2026)](https://runkiri.com/blog/posts/crun-vs-runc-vs-youki/)
7. OneUptime — [How to Configure Containerd Runtime in Talos Linux (2026)](https://oneuptime.com/blog/post/2026-03-03-configure-containerd-runtime-in-talos-linux/view)
