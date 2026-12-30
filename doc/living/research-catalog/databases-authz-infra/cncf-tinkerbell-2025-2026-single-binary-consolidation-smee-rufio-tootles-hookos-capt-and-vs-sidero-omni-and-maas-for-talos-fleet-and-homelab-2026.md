# CNCF Tinkerbell (2025–2026): Single-Binary Consolidation, Smee, Rufio, Tootles, Tink Agent, CaptainOS/HookOS, CAPT, and Comparison vs. Sidero Omni & Canonical MAAS for Talos, Fleet, and Homelab

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Batch ID**: `research-library-lane4-b193-v1`
- **Program Refs**: `Refs #20785`
- **Last Verified**: 2026-12-30
- **Status**: Verified primary-source release & architectural synthesis (through November 2026)

## 1. Executive Summary

**Tinkerbell** is a Kubernetes-native, API-driven bare-metal provisioning engine originally built for cloud-scale automated physical infrastructure and maintained by the Tinkerbell community ([Tinkerbell Official Site](https://tinkerbell.org/)). Across **2025 and 2026**, the project underwent its most significant operational simplification since inception: consolidating its previously fragmented microservices—**Smee** (DHCP/TFTP/iPXE, formerly Boots), **Tootles** (EC2-style metadata, successor to Hegel), **Tink** (gRPC workflow server, controller, and agent), and **Rufio** (BMC power/boot controller)—into the unified `tinkerbell/tinkerbell` monorepo and shipping standalone embedded binaries (`tinkerbell-embedded-linux-amd64` and `tinkerbell-embedded-linux-arm64` with SPDX SBOMs as of November 13, 2026) ([Tinkerbell Releases — GitHub](https://github.com/tinkerbell/tinkerbell/releases); [FAUN.dev](https://faun.dev/toolbox/airship-vs-tinkerbell/)).

Alongside consolidation, 2026 releases introduced **CaptainOS** as the default in-memory Operating System Installation Environment (OSIE) replacing HookOS in the Helm chart (`#630`, `#1167`), **LLDP neighbor discovery** in `tink-agent` (`#944`, `#1104`), per-action **Linux network/PID namespace isolation** (`#655`), a **Kubernetes `RuntimeExecutor`** (`#893`, `#895`), single-port TFTP (`--tftp-single-port`, default `true`, `#489`), and `bmclib` VirtualMedia System path fallback in Rufio (`#605`) ([Tinkerbell Releases — GitHub](https://github.com/tinkerbell/tinkerbell/releases)). For **`fleet`**, **`launchpad`**, **Talos Linux**, and **Threadripper homelab** clusters, Tinkerbell fills a critical gap: unlike Talos-only Sidero Omni or Ubuntu-centric Canonical MAAS, Tinkerbell provides an OS-agnostic, declarative Kubernetes CRD control plane—including an **RPC webhook BMC provider** in Rufio (`providerOptions.rpc.consumerURL`) that can drive non-standard or custom out-of-band power hardware (such as ESP32-based ATX controllers) without needing proprietary IPMI/Redfish silicon ([Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/)).

## 2. Core Architecture & 2025–2026 Component Evolution

Tinkerbell treats bare-metal machines as Kubernetes Custom Resources (`Hardware`, `Template`, `Workflow` in Tink; `Machine`, `Job`, `Task` in `bmc.tinkerbell.org/v1alpha1` for Rufio) reconciled by Go controllers ([Tinkerbell Official Site](https://tinkerbell.org/); [Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/)).

| Component | Role in Provisioning Lifecycle | Key 2025–2026 Changes (Verified) |
| :--- | :--- | :--- |
| **Single Binary / Monorepo** | Hosts Smee, Tootles, Tink server/controller, and Rufio in one deployment or embedded binary | Consolidated into `tinkerbell/tinkerbell` in 2025; Nov 2026 ships `tinkerbell-embedded-linux-{amd64,arm64}` (149 MB / 138 MB) with `.spdx.json` SBOMs ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)) |
| **Smee** (formerly Boots) | DHCP server, TFTP server, and iPXE script/boot artifact delivery | Introduced `tftp-single-port` (bool, default `true`, Jan 2026 `#489`) eliminating ephemeral UDP port ranges; integrated directly into Cozystack `v0.24+` for automated Talos PXE ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases); [Cozystack Blog](https://cozystack.io/blog/2025/04/updates-to-the-open-source-platform-cozystack-0-24-0-29/)) |
| **Tink** (Server, Controller, Agent) | Reconciles `Hardware`, `Template`, and `Workflow` CRDs; streams actions over gRPC to in-memory `tink-agent` | Jul–Nov 2026: per-action Linux net/PID namespaces (`#655`), Kubernetes `RuntimeExecutor` (`#893`/`#895`), LLDP neighbor discovery (`#944`/`#1104`), and single-owner retries in `tink-agent` (`#1116`) ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)) |
| **Rufio** | Kubernetes controller (`bmc.tinkerbell.org/v1alpha1`) for BMC power, boot order, and VirtualMedia | Supports Redfish (443), `ipmitool` (623, `cipherSuite`), Intel AMT (16992), and `rpc` webhook (`consumerURL`); Mar–Nov 2026 added `MaxConcurrentReconciles` (`#550`), `bmclib` VirtualMedia fallback (`#605`), and `events.k8s.io` RBAC (`#1072`) ([Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/); [GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)) |
| **Tootles** (successor to Hegel) | EC2-compatible instance metadata service backed by `Hardware` CRDs | Nov 2026: serves `Hardware` `ssh_keys` at EC2 `meta-data/public-keys` (`#988`) ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)) |
| **CaptainOS / HookOS** | In-memory Linux OSIE booted over iPXE to run `tink-agent` workflows | Mar 2026 added CaptainOS support (`#630`); Nov 2026 made **CaptainOS** the default OSIE in the Helm chart (`#1167`) ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)) |
| **CAPT** | Cluster API Provider Tinkerbell for declarative bare-metal Kubernetes lifecycle | Consumes `Hardware`, `Workflow`, and Rufio `Machine`/`Job` APIs; used in AWS EKS Anywhere (through `v0.26.6`) and Kubermatic KKP ([EKS Anywhere Changelog](https://anywhere.eks.amazonaws.com/docs/whatsnew/changelog/); [Ankra 2026](https://ankra.ai/blog/rancher-alternatives-2026)) |

### 2.1 End-to-End Provisioning Flow & Bootstrap Pivot Pattern

A standard bare-metal provisioning cycle executes in four deterministic stages ([AWS EKS Anywhere — Tinkerbell Concepts](https://anywhere.eks.amazonaws.com/docs/getting-started/baremetal/tinkerbell-overview/); [Tinkerbell Smee Docs](https://tinkerbell.org/docs/v0.22/services/smee/)):

1. **Out-of-Band Power & PXE Trigger (Rufio)**: An operator or CAPT creates a Rufio `Job` targeting a `Machine` CRD (`bmc.tinkerbell.org/v1alpha1`). Rufio translates ordered actions (`OneTimeBootDeviceAction`, `PowerAction`) into individual `Task` CRDs, executes them via `bmclib` (Redfish, IPMI, Intel AMT, or custom RPC webhook), and verifies the post-action power state before marking the `Task` complete ([Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/)).
2. **DHCP, Single-Port TFTP & iPXE Chainloading (Smee)**: The target server broadcasts a DHCP request. Smee matches the MAC address against its `Hardware` CRD inventory, assigns the static IP, serves the iPXE binary over TFTP (now defaulting to a single UDP port via `tftp-single-port=true`), and hands off an iPXE script streaming the in-memory OSIE (`vmlinuz` + `initramfs`) with `SMEE_EXTRA_KERNEL_ARGS` ([Tinkerbell Smee Docs](https://tinkerbell.org/docs/v0.22/services/smee/); [GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)).
3. **In-Memory Workflow Execution (`tink-agent` inside CaptainOS/HookOS)**: Once the OSIE boots into RAM, `tink-agent` connects to the Tink gRPC server using its MAC/hardware ID, pulls the assigned `Workflow`, and executes container/runtime actions sequentially (disk wiping, streaming a Talos Linux or Linux raw image to NVMe, writing cloud-init/machine config, or reporting LLDP switch-port neighbors back into hardware attributes) ([AWS EKS Anywhere](https://anywhere.eks.amazonaws.com/docs/getting-started/baremetal/tinkerbell-overview/); [GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)).
4. **Control-Plane Pivot (Chicken-and-Egg Resolution)**: Because Tinkerbell itself runs on Kubernetes (or as the new `tinkerbell-embedded` single binary), greenfield deployments commonly start Tinkerbell on a temporary `kind` admin cluster, provision the first bare-metal Kubernetes control plane, and then pivot all Tinkerbell CRDs and controllers into the target cluster ([AWS EKS Anywhere](https://anywhere.eks.amazonaws.com/docs/getting-started/baremetal/tinkerbell-overview/)).

## 3. Design Trade-Offs, Failure Modes & Production Signals

### 3.1 Verified Production Adoption & Cost Context

- **AWS EKS Anywhere (v0.20–v0.26.6)**: Uses Tinkerbell as its primary bare-metal provider, relying on Smee, Rufio, and Tink for zero-touch node lifecycle and cluster upgrades ([EKS Anywhere Changelog](https://anywhere.eks.amazonaws.com/docs/whatsnew/changelog/)).
- **OneUptime AWS-to-Bare-Metal Case Study (Oct 2025, updated Feb 2026)**: Reported **over 76% infrastructure cost savings** compared to AWS (where Savings Plans did not offset S3, egress, or Direct Connect costs) by migrating colocated racks to **Tinkerbell PXE + Talos Linux + Flux + Terraform** with automated conformance checks before Kubernetes upgrades ([OneUptime Blog](https://oneuptime.com/blog/post/2025-10-29-aws-to-bare-metal-two-years-later/view)). *(Note: self-reported operator case study; savings depend heavily on egress volume and rack utilization.)*
- **Cozystack (Apr 2025+)**: Embedded Tinkerbell's `smee` component directly to provide zero-touch PXE provisioning of **Talos Linux** nodes inside an open-source bare-metal cloud platform ([Cozystack Blog](https://cozystack.io/blog/2025/04/updates-to-the-open-source-platform-cozystack-0-24-0-29/)).

### 3.2 Key Failure Modes & Operational Mitigations

1. **L2 Broadcast Domain & Rogue DHCP Conflicts**: Because Smee answers PXE/DHCP broadcasts, running it on a shared VLAN with an existing router DHCP server causes race conditions unless Smee is scoped strictly to known `Hardware` MACs or isolated on a dedicated provisioning VLAN / DHCP relay.
2. **BMC Firmware Fragility & TLS Drift**: Enterprise BMCs (iDRAC, iLO, Supermicro, ASRock Rack) frequently ship quirky Redfish paths or self-signed certificates. Rufio's `bmclib` VirtualMedia System path fallback (`#605`) and explicit per-`Machine` `providerOptions` (`redfish`, `ipmitool.cipherSuite`, `intelAMT`, `insecureTLS`) mitigate this, but operators must audit `insecureTLS` settings and isolate BMC traffic on a dedicated management VLAN ([Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/); [GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)).
3. **Firewall / NAT Breakage on Classic TFTP**: Legacy TFTP negotiated random high ephemeral UDP ports per transfer, breaking containerized/LoadBalancer deployments. Enabling `tftp-single-port` (default `true` as of Jan 2026, `#489`) and `LoadBalancer` Services without `NodePorts` (`#1127`) resolves most Kubernetes ingress friction ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)).
4. **Infinite Reboot Loops on Failed Workflows**: Historically, split retry logic between server and worker could leave nodes cycling between PXE and partial disk installs. Consolidating retries exclusively in `tink-agent` (`#1116`) and adding leftover-Job recovery in the Kubernetes `RuntimeExecutor` (`#895`) reduces stuck state transitions, though operators should still test workflows against libvirt/KVM VMs before touching physical racks ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases); [r/kubernetes Discussion](https://www.reddit.com/r/kubernetes/comments/1okejd9/provisioning_clusters_on_baremetal/)).

## 4. Comparison: Tinkerbell vs. Sidero Omni vs. Canonical MAAS

| Dimension | CNCF Tinkerbell (2025–2026) | Sidero Omni + Talos Linux | Canonical MAAS |
| :--- | :--- | :--- | :--- |
| **Target OS Scope** | **OS-agnostic** (Talos Linux, Debian/Ubuntu, NixOS, XCP-ng, Windows, custom images) | **Talos Linux only** (OS + Kubernetes managed as one unit) | Primarily Ubuntu/Debian (with custom Packer images for others) |
| **Control Plane & API** | Kubernetes CRDs (`Hardware`, `Template`, `Workflow`, Rufio `Machine`/`Job`/`Task`) + `tinkerbell-embedded` single binary | SaaS or Enterprise self-hosted Omni fleet manager + WireGuard-based SideroLink | Standalone PostgreSQL + Python/Go region & rack controllers |
| **Licensing & Self-Hosting** | Fully open-source (Apache-2.0) | Talos is MPL-2.0; Omni has a free Hobby tier, while self-hosting requires Enterprise ([Ankra 2026](https://ankra.ai/blog/rancher-alternatives-2026)) | Open-source (AGPL-3.0) |
| **Custom / Non-IPMI Power Control** | **Strong** — Rufio supports `rpc` webhook (`consumerURL`) alongside Redfish, IPMI, Intel AMT | Relies on Talos boot media/PXE + BMC or manual/Omni providers | Built-in IPMI/Redfish/AMT/webhook drivers |
| **Best Fit for Our Stack** | Heterogeneous bare metal (Talos + XCP-ng + NixOS + custom homelab ATX power) & GitOps/Cluster API | Fastest Day-1/Day-2 ops when 100% standardized on Talos Linux | Large Ubuntu bare-metal server farms outside Kubernetes |

Sources: [Tinkerbell Official Site](https://tinkerbell.org/), [Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/), [Ankra — Rancher Alternatives in 2026](https://ankra.ai/blog/rancher-alternatives-2026), and [r/kubernetes Bare-Metal Discussion](https://www.reddit.com/r/kubernetes/comments/1okejd9/provisioning_clusters_on_baremetal/).

## 5. Cross-Platform, ARM64 & Concrete Relevance to `fleet`, `launchpad`, Talos & Homelab

- **ARM64 & Edge Parity**: Official `tinkerbell-embedded-linux-arm64` binaries (138 MB, Nov 2026) mean a single low-power ARM64 board (e.g., Raspberry Pi or edge gateway on a management VLAN) can run the entire Tinkerbell provisioning plane for an x86_64 or ARM64 rack without needing a heavy bootstrap server ([GitHub Releases](https://github.com/tinkerbell/tinkerbell/releases)).
- **Homelab Threadripper + Custom ESP32 Raft ATX Power Control**: Rufio's `providerOptions.rpc.consumerURL` webhook interface (`bmc.tinkerbell.org/v1alpha1`) lets Tinkerbell issue declarative `PowerAction` (`on`/`off`/`cycle`) and boot tasks to a custom HTTP/JSON bridge in front of non-IPMI consumer/workstation motherboards or ESP32-based ATX power controllers—without requiring `authSecretRef` or proprietary BMC firmware ([Tinkerbell Rufio Docs](https://tinkerbell.org/docs/v0.22/services/rufio/)).
- **Automated Talos Linux & XCP-ng Re-Imaging (`fleet` & `homelab`)**: Following the Cozystack and OneUptime patterns, Smee can netboot Talos Linux Factory images (or XCP-ng / IncusOS installers) directly from declarative `Hardware` manifests stored in Git, while `tink-agent`'s new LLDP neighbor discovery (`#944`) validates physical switch-port cabling before nodes join a Cilium BGP or LINSTOR/DRBD storage cluster.
- **Launchpad / Multi-Tenant Isolation**: Per-action Linux network and PID namespaces in `tink-agent` (`#655`) and the Kubernetes `RuntimeExecutor` (`#893`) strengthen workflow isolation when running hardware burn-in, firmware updates, or disk-sanitization actions across multi-tenant bare-metal pools.

## 6. Related Catalog Entries

- [Sidero Omni Bare-Metal Providers & Agent Substrate (gVisor) on Talos 1.14 (2026)](./sidero-omni-bare-metal-providers-and-agent-substrate-gvisor-on-talos-114-2026.md)
- [Cozystack v0.31 to v1.60 (2025–2026): CNCF Sandbox Bare-Metal Cloud, Talos Tenant Workers, KubeVirt & LINSTOR](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)
- [Bare-Metal Kubernetes Load Balancing (2025–2026): Cilium BGP v2, L2 Announcements, MetalLB, FRR-K8s, kube-vip & Talos Native VIP](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)
- [IncusOS with LINSTOR vs. Talos Linux and XCP-ng for Threadripper Homelab (2026)](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
- [Harvester HCI v1.8.3–v1.10-rc6 vs. Talos/LINSTOR, XCP-ng & Proxmox (2026)](./harvester-hci-v183-to-v110-rc6-2026-kubevirt-longhorn-v2-spdk-lockups-third-party-csi-authz-cves-vs-talos-linstor-xcpng-and-proxmox-2026.md)

## 7. Sources

1. [Tinkerbell Official Documentation & Architecture](https://tinkerbell.org/)
2. [Tinkerbell Releases (`tinkerbell/tinkerbell`, 2025–Nov 2026)](https://github.com/tinkerbell/tinkerbell/releases)
3. [Tinkerbell v0.22 Docs — Rufio BMC Controller](https://tinkerbell.org/docs/v0.22/services/rufio/)
4. [Tinkerbell v0.22 Docs — Smee DHCP/TFTP/iPXE Server](https://tinkerbell.org/docs/v0.22/services/smee/)
5. [Tinkerbell v0.22 Docs — Install](https://tinkerbell.org/docs/v0.22/setup/install/)
6. [AWS EKS Anywhere — Tinkerbell Concepts](https://anywhere.eks.amazonaws.com/docs/getting-started/baremetal/tinkerbell-overview/)
7. [AWS EKS Anywhere — Changelog (through v0.26.6)](https://anywhere.eks.amazonaws.com/docs/whatsnew/changelog/)
8. [Cozystack Blog — Updates to Cozystack 0.24–0.29 (Smee + Talos PXE, Apr 2025)](https://cozystack.io/blog/2025/04/updates-to-the-open-source-platform-cozystack-0-24-0-29/)
9. [OneUptime — AWS to Bare Metal Two Years Later (Oct 2025, updated Feb 2026)](https://oneuptime.com/blog/post/2025-10-29-aws-to-bare-metal-two-years-later/view)
10. [Ankra — Rancher Alternatives in 2026 (Sidero Omni, KKP/Tinkerbell, k0rdent)](https://ankra.ai/blog/rancher-alternatives-2026)
11. [FAUN.dev — Airship vs. Tinkerbell (2025 Monorepo Consolidation)](https://faun.dev/toolbox/airship-vs-tinkerbell/)
12. [Kubebuddy Radar — Tinkerbell Product Summary](https://radar.kubebuddy.io/products/?id=799)
