# Mirantis k0s (v1.35–v1.37.4, 2025–2026): CNCF Sandbox Single-Binary Kubernetes, Konnectivity Control-Plane Isolation, k0smotron 2.x, CPLB, and Comparison vs. Talos Linux, RKE2, and k3s

- **Research lane:** Lane 4 — Databases, AuthZ & Infra (`developing-today/code`, `Refs #20785`)
- **Snapshot date:** 2027-01-02 (covering releases and disclosures through December 2026)
- **Primary repository:** [k0sproject/k0s](https://github.com/k0sproject/k0s)
- **License & governance:** Apache 2.0 (code), CC-BY-SA-4.0 (docs); joined **CNCF Sandbox** on January 19, 2025 ([FAUN](https://faun.dev/toolbox/k0s-vs-nokia-container-services/), [Nubenetes](https://nubenetes.com/kubernetes-on-premise/))
- **Conformance & supply-chain signals:** CNCF Kubernetes Conformance certified for every minor release from **1.24 through 1.37** ([k0sproject/k0s](https://github.com/k0sproject/k0s)); ~6,600 GitHub stars; OpenSSF Scorecard `v5.7.0` report generated `2026-11-23` ([Scorecard Viewer](https://scorecard.dev/viewer/?uri=github.com/k0sproject/k0s))

## 1. Executive Summary

**k0s** (originally built by Mirantis and contributed to the CNCF Sandbox in January 2025) packages an unmodified upstream Kubernetes control plane and worker runtime into a single statically linked binary with zero host-OS package dependencies ([k0sproject/k0s](https://github.com/k0sproject/k0s)). Across 2025–2026, the surrounding ecosystem—**`k0s`**, **`k0smotron` 2.x** (Cluster API control-plane provider with `v1beta2` API and in-place worker upgrades), and **`k0sctl`**—shipped **87 releases from 78 contributors (63 first-timers)** in the 12 months preceding December 2026 ([Seattle Kubernetes Meetup, Dec 16, 2026](https://www.meetup.com/seattle-kubernetes-meetup/events/317853351/?eventOrigin=group_upcoming_events)).

For `developing-today/code`'s `fleet` control-plane and homelab/edge infrastructure, k0s occupies the exact middle ground between **k3s** (more opinionated defaults, larger troubleshooting community) and **SUSE RKE2** (heavier CIS/FIPS/SELinux federal hardening) while remaining fundamentally distinct from **Talos Linux**, which replaces the host Linux OS altogether ([WZ-IT Comparison, Sep 2026](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/)). Where Talos Linux remains the primary recommendation for dedicated bare-metal and VM nodes, k0s is a compelling secondary target when a workload must run atop an existing Linux host OS (e.g., NixOS, Debian, or Ubuntu with vendor GPU/storage drivers) without giving up clean control-plane isolation or upstream Kubernetes parity.

## 2. Architecture & Design Differentiation

1. **Zero-host-dependency single binary:** `k0s` embeds its own `containerd`, `runc`, `etcd`, `kine`, and Kubernetes binaries, requiring only a compatible Linux kernel on `amd64` or `arm64` (plus experimental Windows worker support across `k0s`, `k0smotron`, and `k0sctl`) ([Seattle Kubernetes Meetup, Dec 16, 2026](https://www.meetup.com/seattle-kubernetes-meetup/events/317853351/?eventOrigin=group_upcoming_events)).
2. **Controller isolation without a kubelet (Konnectivity):** Unlike `kubeadm` or default `k3s` server nodes, k0s controllers run **without a local kubelet** and communicate with workers over **Konnectivity** (`konnectivity v0.37.2-k0s.0` in `v1.37.4`). Control-plane nodes never schedule tenant pods by default, preventing control-plane overhead from competing with GPU or latency-sensitive worker capacity and reducing blast radius if a worker is compromised ([k0s Releases](https://github.com/k0sproject/k0s/releases), [Seattle Kubernetes Meetup, Dec 16, 2026](https://www.meetup.com/seattle-kubernetes-meetup/events/317853351/?eventOrigin=group_upcoming_events)).
3. **Unmodified upstream Kubernetes & pluggable dataplane:** Rather than stripping in-tree components or locking operators into a single CNI/ingress bundle, k0s keeps upstream Kubernetes intact and supports pluggable CNIs (`kube-router`, `Calico`, or custom CNIs such as `Cilium`), drop-in `containerd` configurations, air-gap image bundles, and Helm-based extensions ([WZ-IT Comparison, Sep 2026](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/)).
4. **Datastore flexibility (`etcd` and `kine`):** Production HA clusters use embedded `etcd` (`v3.7.4` on `release-1.37`, `v3.6.17` on `release-1.36`), while single-node or SQL-backed deployments can switch to `k3s-io/kine` (`v0.17.9` on `release-1.37`, `v0.16.7` on `release-1.36`) ([k0s Releases](https://github.com/k0sproject/k0s/releases)).
5. **Control Plane Load Balancing (CPLB) & `k0smotron` 2.x:** Built-in CPLB avoids requiring an external hardware/cloud load balancer for HA control planes; December 2026's `release-1.37` added **DNAT of CPLB virtual IPs to the userspace proxy (`#8843`)** ([k0s Releases](https://github.com/k0sproject/k0s/releases)). For multi-cluster fleet topologies, **`k0smotron` 2.x** runs tenant k0s control planes as pods inside a management cluster via Cluster API (`v1beta2`) with in-place worker upgrades, making it a direct peer to Kamaji and vCluster Private Nodes ([Seattle Kubernetes Meetup, Dec 16, 2026](https://www.meetup.com/seattle-kubernetes-meetup/events/317853351/?eventOrigin=group_upcoming_events)).
6. **AI & GPU cluster readiness:** k0s tracks CNCF Kubernetes AI Conformance and integrates with the NVIDIA GPU Operator and AI Cluster Runtime while preserving air-gap bundle workflows and drop-in `containerd` runtime hooks ([Seattle Kubernetes Meetup, Dec 16, 2026](https://www.meetup.com/seattle-kubernetes-meetup/events/317853351/?eventOrigin=group_upcoming_events)).

## 3. December 2026 Release Matrix & Security Floor

Verified from [k0sproject/k0s releases](https://github.com/k0sproject/k0s/releases) (December 5–11, 2026) and the [CNCF SeeBOM SBOM for `v1.36.5+k0s.0`](https://seebom.cncf.io/sboms/8802de31-122e-5cdf-9cb7-6b1025551960):

| Component / Track | `release-1.36` (`v1.36.8`) | `release-1.37` (`v1.37.4`) | Notes & Upstream PRs |
| --- | --- | --- | --- |
| Kubernetes | `v1.36.8` (`#9068`) | `v1.37.4` (`#9110`) | CNCF Conformance certified through 1.37 |
| `etcd` | `v3.6.17` (`#8863`) | `v3.7.4` (`#8867`) | Compare against standalone `etcd v3.7.5` Dec 2026 fixes |
| `k3s-io/kine` | `v0.16.7` (`#8877`) | `v0.17.9` (`#9101`) | SQL/SQLite datastore shim |
| `opencontainers/runc` | `v1.4.4` (`#8809`) | `v1.5.3` (`#8808`) | Runtime security updates |
| `konnectivity` | `release-1.36` line | `v0.37.2-k0s.0` (`#8945`) | Controller-to-worker tunnel |
| Networking / Ingress | `kube-router v2.10.0-iptables1.8.13-k0s.5` (`#9077`), `CoreDNS v1.14.7-k0s.3` (`#9082`) | `Calico v3.32.4-k0s.1` (`#9114`), `Traefik v3.7.22` (`#9119`), `cni-node v1.9.1-k0s.3` (`#8989`) | DNAT CPLB virtual IPs to userspace proxy (`#8843`) |
| Toolchain / Air-Gap | `Go v1.26.11` (`#8786`), `metrics-server v0.9.1-k0s.1` (`#9108`) | `moby/buildkit v0.34.2` (`#8798`), `registry:3.1.2` (`#8802`) | Air-gap bundle & registry updates |

### Mandatory Security Floors & Hardening Gotchas

- **Pin `>= v1.36.8` or `>= v1.37.4`:** The CNCF SeeBOM SBOM for `v1.36.5+k0s.0` flags **`CVE-2026-116591` / `GHSA-fpmh-frq8-7rj8` (`GO-2026-6865`)**, a `compress/zstd` panic on two-block frames ([CNCF SeeBOM](https://seebom.cncf.io/sboms/8802de31-122e-5cdf-9cb7-6b1025551960)). Do not deploy `v1.36.5+k0s.0` or earlier unpatched builds.
- **Autopilot digest verification (`#8743`):** A December 2026 security documentation fix on `release-1.36` explicitly warns that **k0s Autopilot downloads are unverified without a digest** ([k0s Releases](https://github.com/k0sproject/k0s/releases)). Any automated `fleet` or homelab upgrade `Plan` using Autopilot must pin explicit SHA-256 digests on every binary and air-gap bundle URL rather than relying on floating version URLs.
- **Upstream `etcd` lag check:** `v1.37.4` ships `etcd v3.7.4` (`#8867`). Track the next patch bump for `etcd v3.7.5` December 2026 security fixes when evaluating exposure of the etcd peer/client surface.

## 4. Comparison: k0s vs. Talos Linux, SUSE RKE2, and k3s

Synthesized from [WZ-IT (Sep 2026)](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/) and [Sidero Labs' benchmark (Jul 2025)](https://www.siderolabs.com/blog/which-kubernetes-is-the-smallest):

| Dimension | Mirantis `k0s` | Talos Linux | SUSE `RKE2` | `k3s` |
| --- | --- | --- | --- | --- |
| **Host OS boundary** | Runs on existing Linux OS (operator patches host) | Immutable, API-only, shell-less OS (no SSH/package manager) | Runs on existing Linux OS (SLE/RHEL/Ubuntu) | Runs on existing Linux OS |
| **Control-plane isolation** | No kubelet on controllers by default; Konnectivity tunnel | OS-level isolation + gRPC API + TPM/UKI lock | Static pods via containerd; CIS/SELinux defaults | Integrated single binary; server runs kubelet by default |
| **Modularity** | Upstream K8s intact; pluggable CNI/CSI/extensions | Upstream K8s + immutable OS extensions | Opinionated compliance stack (Cilium/Canal, FIPS 140-3) | Opinionated lightweight defaults (Flannel, Traefik, SQLite/Kine) |
| **Footprint / Efficiency** | Single binary, zero host deps | Sidero vendor benchmark: 7% less RAM, 49% less disk I/O, 47% less disk storage vs. `kubeadm` on Ubuntu 24.04 | Heavier compliance footprint | Smallest traditional Linux-hosted binary |
| **Primary trade-off** | Smaller community/incident-troubleshooting footprint than `k3s`; host OS still needs patching | Requires immutable OS/API workflow; no ad-hoc SSH debugging | Heavier ops & compliance overhead when FIPS isn't required | Stripped/opinionated defaults diverge more from upstream `kubeadm` |

## 5. Fit for `developing-today/code` (`fleet`, Edge, and Homelab)

- **Keep Talos Linux as the primary bare-metal/VM node OS:** For dedicated Threadripper homelab nodes and managed `fleet` servers, Talos Linux's immutable OS boundary, UKI/TPM sealing, and lack of SSH/shell still beat any Linux-hosted distribution on security posture and patch simplicity.
- **Use `k0s` + `k0smotron 2.x` where host-OS coexistence or hosted control planes matter:**
  1. **Host-OS-constrained edge or GPU nodes** (e.g., existing NixOS/Debian hosts where custom kernel modules, ZFS/DRBD/LINSTOR storage daemons, or vendor GPU drivers are managed outside Talos).
  2. **Multi-tenant hosted control planes** via `k0smotron` 2.x (`v1beta2` CAPI) as an Apache-2.0 CNCF Sandbox alternative to Kamaji or vCluster Private Nodes when running tenant control planes as pods on a management cluster.
  3. **Air-gapped single-binary clusters** where drop-in `containerd` config, built-in CPLB (`#8843`), and digest-pinned Autopilot plans (`#8743`) eliminate external load balancers and host-package drift.

## 6. Related Research Catalog Entries

- [SUSE RKE2 (2025–2026): FIPS 140-3, CIS-Hardened Kubernetes, Static Pods, Cilium, Air-Gap, and Comparison vs. Talos Linux and k3s](./suse-rke2-2025-2026-fips-140-3-cis-hardened-kubernetes-static-pods-cilium-airgap-and-vs-talos-linux-and-k3s-for-fleet-and-homelab-2026.md)
- [Talos Linux 1.15 Hypervisor TPM Lock and Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- [Talos 1.16 Alpha and Omni 1.15.2 (Dec 2026): GHSA-F8W3, Image Pull Policy, UKI Disk GUIDs, KVM Isolation, and FIPS Revert](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [vCluster 0.38 Private Nodes Standalone and Kamaji 26.12 Hosted Control Planes (2025–2026)](./vcluster-038-private-nodes-standalone-and-kamaji-2612-hosted-control-planes-2025-2026-multi-tenant-k8s-etcd-kine-nats-and-foss-artifact-boundaries-for-talos-cozystack-and-fleet-2026.md)
- [Flatcar Container Linux 4757 and Kairos 4.x / Hadron (2025–2026): systemd-sysext, Ignition, Trusted Boot UKI, and Comparison vs. Talos Linux & IncusOS](./flatcar-container-linux-4757-and-kairos-4x-hadron-2025-2026-systemd-sysext-ignition-trusted-boot-uki-oci-os-and-vs-talos-linux-incusos-for-fleet-and-homelab-2026.md)
- [etcd v3.6 to v3.7.5 (2025–2026): RangeStream, v3store Bootstrap, bbolt 1.5.1, Dec 2026 Security Fixes, and Talos/K8s 1.37 Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)
