# Google Kubernetes Engine (GKE) 1.35–1.38 (2025–2026): Autopilot Custom ComputeClasses, Dataplane V2, Image Streaming, Security Advisories & Pricing vs. Talos Linux and Cloud Run

- **Status**: Researched (2026-12-27)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Program Alignment**: Research Library (`Refs #20785`), `fleet`, `launchpad`, GCP credit budgeting & Talos Linux homelab hybrid topology
- **Next Refresh**: 2027-06-27

## 1. Executive Summary & Verdict for `fleet`, `launchpad`, and Homelab

By **December 2026**, **Google Kubernetes Engine (GKE)** runs Kubernetes **`1.34` through `1.37`** across its Regular/Rapid release channels—with **`1.38.0-gke.6087000+preview`** live for Rapid alpha clusters—and has converged Autopilot and Standard around declarative **Custom `ComputeClass` CRDs**, **eBPF Dataplane V2**, **Image Streaming**, and **DNS-based control-plane access by default**.

- **Standout 2025–2026 Capabilities**:
  - **Custom `ComputeClass` (`computeclasses.cloud.google.com`, GA)**: Declarative fallback priority hierarchies (e.g., Reservation -> DWS FlexStart -> Spot VM -> On-Demand; N4 -> C3), active migration back to higher-priority capacity, custom consolidation thresholds, capacity buffers, and TPU Trillium (`v6e`) collections across both Autopilot and Standard.
  - **GKE Dataplane V2 (Cilium eBPF) Agent-Scale Networking (Oct 2026)**: Moving high-cardinality sandbox metadata from Pod labels to annotations avoids Cilium's **65,536 network identity limit**, enabling **300 isolated sandboxes/sec** and **30,000+ concurrent agent sandboxes** on a single cluster.
  - **Image Streaming + Secondary Boot Disks (GA)**: Eliminates cold container-pull bottlenecks on Container-Optimized OS (COS) nodes (`1.34+` with Dataplane V2).
  - **Cluster Economics**: One Autopilot or zonal cluster per billing account is effectively **$0/month management fee** (covered by the **$74.40/mo free-tier credit** against the `$0.10/hr` fee), and Autopilot Scale-Out Arm (`$0.0356/vCPU-hr`; `$0.0107` Spot) undercuts general-purpose x86 (`$0.0445/vCPU-hr`) by 20%.

**Verdict for `developing-today/code`**: Use **Talos Linux + Sidero Omni + LINSTOR/DRBD** on homelab Threadripper nodes for stateful, zero-egress, always-on `fleet` infrastructure, and use **Cloud Run** for bursty HTTP/worker-pool services that scale to zero. Reach for **GKE Autopilot (single free-tier cluster + Scale-Out Arm / Spot Custom ComputeClass)** specifically when workloads need full Kubernetes CRDs (e.g., CloudNativePG, SpiceDB/OpenFGA, Gateway API Inference Extension, or high-density gVisor Agent Substrate sandboxes) backed by GCP credits without managing control-plane upgrades.

## 2. Release Channels, Versions & Control-Plane Evolution (Dec 2026)

| Channel / Component        | Verified State (Dec 2026)                                                                          | Key Architectural Notes                                                                                                                   |
| -------------------------- | -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **Regular Channel**        | `1.34.13`, `1.35.11`, `1.36.6`, `1.37.3-gke.1094000`                                               | Multi-day zonal rollouts; `ServiceAttachment` `reconcileConnections` GA in `1.36.0-gke.2459000+`.                                         |
| **Rapid Channel**          | `1.37.3-gke.1094000` default; `1.37.3-gke.1303000` patched; **`1.38.0-gke.6087000+preview`** alpha | Earliest access to K8s 1.38 DRA / workload scheduling previews.                                                                           |
| **Control-Plane Endpoint** | **DNS-based access default** (IP-based disabled by default on new clusters)                        | Requires IAM `container.clusters.*` permissions; reduces public-IP attack surface.                                                        |
| **Node OS & Runtime**      | Container-Optimized OS (COS) + Image Streaming + Secondary Boot Disks                              | `k8s-dns-node-cache` upgraded to CoreDNS `1.14.7`, Go `1.26.8`, `dnsmasq 2.93`; dedicated `kube-dns` node-pool affinity/toleration added. |

## 3. Core Architecture: Custom ComputeClasses & Dataplane V2

### 3.1 Custom `ComputeClass` (`computeclasses.cloud.google.com`)

Historically, GKE Autopilot forced coarse compute classes while Standard required imperative node-pool management. Custom ComputeClasses unify both modes under a Kubernetes CRD:

- **Fallback Priority Chains**: Teams define ordered `spec.priorities` (e.g., Specific Reservation -> Dynamic Workload Scheduler FlexStart -> Spot VM -> On-Demand, or `N4` -> `C3`) so scheduling degrades gracefully under regional stockouts.
- **Active Migration & Consolidation**: When higher-priority hardware (or cheaper Spot capacity) becomes available, GKE automatically migrates Pods back to the preferred tier and drains underutilized nodes below custom consolidation thresholds.
- **Declarative Minimum Capacity & Buffers**: Keeps warm capacity ready for latency-sensitive `fleet` or AI inference scale-up events without maintaining hand-tuned placeholder Deployments.

### 3.2 GKE Dataplane V2 & Avoiding Cilium's 65,536 Identity Ceiling

GKE Dataplane V2 builds on Cilium eBPF for kube-proxy replacement and network policy enforcement. In October 2026, Google published its **Agent Substrate** scaling architecture on GKE: because Cilium derives numeric security identities from Pod labels (capped at **65,536** cluster-wide), assigning unique per-sandbox labels exhausts the identity table under bursty AI agent workloads. Shifting high-cardinality sandbox identifiers to **Pod annotations** (excluded from identity calculation) allowed GKE Dataplane V2 to sustain **300 sandboxes/sec** and **30,000+ concurrent isolated sandboxes** per cluster—a lesson equally critical for self-hosted Cilium `1.20` on Talos Linux.

## 4. Real-World Failure Modes & December 2026 Security Bulletins

Managed Kubernetes reduces toil but does not eliminate kernel, CSI, or IAM failure modes:

1. **`GCP-2026-097` (Dec 11, 2026 — IAM Privilege Escalation)**: A GKE vulnerability allowed a principal with limited permissions to obtain permissions of a more privileged IAM service account within the same GCP project. **Mitigation**: Enforce strict project isolation (separate prod/dev/sandbox GCP projects) and least-privilege Workload Identity Federation bindings rather than sharing high-privilege service accounts in one project.
2. **GKE 1.37 COS Hardware GRO TCP Forwarding Regression (Dec 2026)**: Multi-packet TCP traffic forwarded off Container-Optimized OS nodes on `1.37.1-gke.*` suffered packet corruption/drops. Fixed in `1.37.3-gke.1303000+`; interim workaround required a privileged DaemonSet running `ethtool -K eth0 rx-gro-hw off` (impossible on locked-down Autopilot nodes, highlighting Autopilot's escape-hatch trade-off).
3. **Cloud Storage FUSE CSI Driver + `auditd` Mount Deadlock (Nov–Dec 15, 2026)**: Enabling Linux syscall auditing (`auditd`) caused GCS FUSE CSI volume mounts to deadlock until patched in `1.36.6-gke.1258000+` and `1.37.2-gke.1325000+`.
4. **Control-Plane / Addon CVE Churn (Dec 16, 2026)**: GKE `1.37` required coordinated patches across `kuberay-operator` (`CVE-2026-128085`, `CVE-2026-128086`), `k8s-dns-node-cache` (CoreDNS/gRPC/Go stdlib/`dnsmasq`), and an S2A credentials `bbolt` concurrent-read slice-copy bug in `gke-metadata-server`.

## 5. 2026 Pricing & Economics Breakdown (USD, US Regions)

- **Cluster Management Fee**: `$0.10/cluster-hour` (`~$74.40/month`). **Free tier**: `$74.40/month` credit per billing account covers **1 Autopilot or zonal cluster** completely; regional Standard clusters consume the same credit for the first cluster.
- **GKE Autopilot Pod Compute Pricing (per hour)**:

| Autopilot Compute Tier           | Default (On-Demand) | 1-Year Flex CUD         | 3-Year Flex CUD          | Spot VM      |
| -------------------------------- | ------------------- | ----------------------- | ------------------------ | ------------ |
| **General-Purpose vCPU**         | `$0.0445`           | `$0.03204`              | `$0.02403`               | `$0.0133`    |
| **General-Purpose Memory (GiB)** | `$0.0049225`        | `$0.0035442`            | `$0.00265815`            | `$0.0014767` |
| **Scale-Out Arm vCPU**           | `$0.0356`           | `$0.02848` (K8s CUD)    | `$0.01958` (K8s CUD)     | `$0.0107`    |
| **Scale-Out Arm Memory (GiB)**   | `$0.003938`         | `$0.0031504` (K8s CUD)  | `$0.0021659` (K8s CUD)   | `$0.0011814` |
| **Scale-Out x86 vCPU**           | `$0.0561`           | `$0.04488` (K8s CUD)    | `$0.030855` (K8s CUD)    | `$0.0168`    |
| **Ephemeral SSD (GiB)**          | `$0.0001389`        | `$0.00011112` (K8s CUD) | `$0.000076395` (K8s CUD) | —            |

- **Autopilot Accelerator Premiums (on top of base compute)**: T4 `+$0.042/hr`, L4 `+$0.067/hr`, A100 40 GiB `+$0.35/hr`, A100 80 GiB `+$0.47/hr`, H100 `+$1.17/hr`, TPU v5e `+$0.15/hr`.

## 6. Architectural Comparison: GKE Autopilot vs. Talos Linux / Omni & Cloud Run

| Dimension                               | GKE Autopilot (`1.37`)                                      | Talos Linux `1.15` + Sidero Omni (Homelab)               | GCP Cloud Run (2026)                      |
| --------------------------------------- | ----------------------------------------------------------- | -------------------------------------------------------- | ----------------------------------------- |
| **Control Plane & Upgrades**            | Managed by Google (`$0` for 1st cluster)                    | Self-managed immutable OS + Omni API                     | Fully serverless (no cluster)             |
| **Kernel / Privileged Access**          | Locked down (no privileged DaemonSets)                      | Full declarative MachineConfig / sysctls                 | None (gVisor sandbox)                     |
| **Networking**                          | Dataplane V2 (Cilium eBPF) + DNS endpoint                   | Self-hosted Cilium `1.20` + Cloudflare Tunnel            | Managed HTTPS / Direct VPC                |
| **Scale-to-Zero**                       | Pod-level (cold start via Image Streaming)                  | Manual / KEDA / Kueue                                    | Native sub-second scale-to-zero           |
| **Best Fit in `developing-today/code`** | Credit-backed K8s CRDs, gVisor agent bursts, Arm Spot batch | Stateful `fleet` DBs (LINSTOR/CNPG), zero-egress homelab | Bursty `launchpad` APIs, GPU worker pools |

## 7. Actionable Recommendations for `developing-today/code`

1. **Apply the Cilium Identity-Label Discipline on Talos Homelab**: Mirror GKE Dataplane V2's Oct 2026 rule in our own `fleet` / Talos Cilium `1.20` clusters—never put high-cardinality run IDs, commit SHAs, or per-job UUIDs into Pod **labels** (use **annotations** instead) so Cilium never approaches its 65,536 identity ceiling.
2. **Enforce Project-Level IAM Blast-Radius Isolation**: Given `GCP-2026-097`, never co-locate experimental agent sandboxes or CI runners in the same GCP project as production service accounts.
3. **Default GCP Credit Workloads to Single-Cluster Autopilot + Scale-Out Arm Spot**: Stay within the `$74.40/mo` free-tier cluster fee and use a Custom `ComputeClass` prioritizing `Scale-Out Arm` Spot (`$0.0107/vCPU-hr`) with fallback to On-Demand for non-stateful Rust/Nix/agent jobs.

## 8. Fact vs. Claim vs. Speculation Audit

- **Verified Facts**: GKE `1.34`–`1.37` Regular/Rapid versions, `1.38.0-gke.6087000+preview` alpha, DNS-based endpoint default, `GCP-2026-097` (Dec 11, 2026), COS hardware GRO bug & `ethtool` mitigation, GCS FUSE `auditd` deadlock fix (Dec 15, 2026), `kuberay-operator`/`k8s-dns-node-cache` CVE fixes (Dec 16, 2026), Custom `ComputeClass` CRD features, and exact 2026 GKE pricing tables from `cloud.google.com`.
- **Vendor Claims**: Google Cloud's Oct 28, 2026 blog cites a customer running 30,000+ agent sandboxes at 300 sandboxes/sec with sub-second latency on GKE Dataplane V2; real-world latency depends on image size, Image Streaming cache warmth, and VPC IPAM allocation.
- **Speculation / Forward-Looking**: GKE `1.38` GA in early 2027 is expected to bring upstream Kubernetes `1.38` DRA and `CompositePodGroup` enhancements into Autopilot ComputeClasses.

## 9. Related Research Catalog Articles

- [GCP Cloud Run (2025–2026): Worker Pools GA, Blackwell GPUs & Direct VPC](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)
- [Kubernetes 1.36–1.38: DRA, CGO-Free Kubelet & Gateway API](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Kubernetes Gateway API Inference Extension v1 & GKE Inference Gateway](./kubernetes-gateway-api-inference-extension-v1-inferencepool-llm-d-epp-and-gke-inference-gateway-vs-envoy-ai-gateway-on-talos-2026.md)
- [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- [Cilium 1.18–1.20 & Tetragon 1.8 eBPF Gateway API & Multi-Pool IPAM](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [GCP AlloyDB for PostgreSQL & AlloyDB Express (2025–2026)](./gcp-alloydb-for-postgresql-and-alloydb-express-2025-2026-pg19-preview-z4d-scann-memory-estimator-omni-operator-190-and-vs-cloud-sql-and-cloudnativepg-for-fleet-and-launchpad-2026.md)

## 10. Primary Sources

- [GKE Release Notes (`1.34`–`1.38-alpha`, `GCP-2026-097`, Dec 2026)](https://docs.cloud.google.com/kubernetes-engine/docs/release-notes)
- [GKE 1.37 Changelog (Dec 16, 2026)](https://docs.cloud.google.com/kubernetes-engine/docs/changelogs/1.37)
- [GKE 1.35 Changelog (Dec 23, 2026)](https://docs.cloud.google.com/kubernetes-engine/docs/changelogs/1.35)
- [GKE Release Notes — New Features (Image Streaming & Dataplane V2)](https://docs.cloud.google.com/kubernetes-engine/docs/release-notes-new-features)
- [About Custom ComputeClasses | GKE Documentation](https://docs.cloud.google.com/kubernetes-engine/docs/concepts/about-custom-compute-classes)
- [Optimizing GKE Workloads with Custom Compute Classes (GoogleCloudPlatform/accelerated-platforms)](https://github.com/GoogleCloudPlatform/accelerated-platforms/blob/main/docs/guides/optimizing-gke-workloads-with-custom-compute-classes/README.md)
- [GKE Networking Dataplane for Large Agentic AI Workloads (Oct 28, 2026)](https://cloud.google.com/blog/products/networking/gke-networking-dataplane-for-large-agentic-ai-workloads)
- [Google Kubernetes Engine Pricing (2026)](https://cloud.google.com/kubernetes-engine/pricing)
