# SUSE Rancher Government RKE2 (2025–2026, `v1.34`–`v1.37.X`): FIPS 140-2/140-3 & CIS 2.0 Hardening, Static Control-Plane Pods, Ingress-NGINX Retirement to Traefik, `nftables`/Cilium LRP, and Comparison vs. Talos Linux & K3s

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Batch ID**: `research-library-lane4-b194-v1`
- **Program Refs**: `Refs #20785`
- **Last Verified**: 2026-12-30
- **Status**: Verified primary-source release & security architecture synthesis (through December 2026)

## 1. Executive Summary

**RKE2** (Rancher Kubernetes Engine 2, also known as RKE Government) is SUSE/Rancher's fully open-source (Apache-2.0), CNCF-conformant Kubernetes distribution engineered specifically for security-sensitive, regulated, and air-gapped environments ([WZ-IT — 2026 Comparison](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/); [RKE2 FIPS Documentation](https://docs.rke2.io/security/fips_support)). It combines K3s's single-binary operational ergonomics (embedded supervisor, HelmChartConfig controller, simplified HA join tokens) with upstream-aligned **static control-plane pods**, **containerd**, **embedded etcd** (eliminating K3s's single-node SQLite default), **SELinux MCS enforcement**, **CIS Kubernetes Benchmark** defaults (up through CIS 2.0 and CIS 1.12), and **FIPS 140-2 / FIPS 140-3** cryptographic compliance ([SUSE RKE2 Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html); [WZ-IT — k3s vs. RKE2 vs. Talos, Oct 2026](https://wz-it.com/en/knowledge/kubernetes/k3s-vs-rke2-vs-talos/)).

Across **2025 and 2026** (advancing through **`v1.37.3+rke2r1` / `v1.37.4`** as of December 2026), RKE2 executed four pivotal platform shifts ([RKE2 `v1.37.X` Release Notes, Dec 28, 2026](https://docs.rke2.io/release-notes/v1.37.X); [SUSE RKE2 Networking Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)):

1. **Ingress-NGINX Retirement -> Traefik Default (`v1.36`–`v1.37`)**: Starting in **`v1.36`**, **Traefik** (`v3.7.16` in `v1.37.X`) replaced `ingress-nginx` as the default ingress controller; in **`v1.37`**, `ingress-nginx` is removed for new clusters, with Gateway API bumped to `1.6.3` (`#11384`).
2. **Modern Dataplane Parity (`nftables`, Calico eBPF, Cilium `v1.20.5` LRP)**: Added Calico eBPF dataplane support (Jan 2026), Kubernetes **`nftables`** support (Jul 2026, following upstream `v1.35` deprecation of `kube-proxy` IPVS mode), and **Cilium Local Redirect Policy (LRP)** + customizable NodeLocal DNSCache Corefiles (Sep 2026) ([RKE2 Network Options](https://docs.rke2.io/networking/basic_network_options); [SUSE RKE2 Networking Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)).
3. **FIPS 140-3 & Continuous CVE Scanning**: SUSE Rancher Prime RKE2 documentation added **FIPS 140-3 Enablement** alongside CIS 2.0 self-assessment guides, `rke2-security-responder`, hardened runtime/etcd images (`hardened-etcd:v3.7.4`), and automated public Trivy CVE scan reports ([SUSE RKE2 Scans](https://scans.rancher.com/rke2-v1.35-prerelease.html); [SUSE RKE2 Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)).
4. **Hardened Secrets Encryption Rotation**: Added `--secrets-encryption-provider` selection (Apr 2025+) and streamlined `rke2 secrets-encrypt rotate-keys` lifecycle tooling while explicitly bounding FIPS 140-2 compliance to `aescbc` ([RKE2 Secrets Encryption Docs, Dec 28, 2026](https://docs.rke2.io/security/secrets_encryption)).

## 2. Architecture & 2025–2026 Subsystem Evolution

Unlike K3s (which compiles Kubernetes control-plane components into a single Go process), RKE2 uses a lightweight supervisor binary (`rke2 server` / `rke2 agent`) to launch hardened, Trivy-scanned **static pods** (`kube-apiserver`, `kube-controller-manager`, `kube-scheduler`, `etcd`) on top of bundled `containerd` and `runc` ([WZ-IT, Oct 2026](https://wz-it.com/en/knowledge/kubernetes/k3s-vs-rke2-vs-talos/); [RKE2 FIPS Docs](https://docs.rke2.io/security/fips_support)).

| Subsystem | RKE2 Design & 2025–2026 State (Verified) | Key Operational / Compliance Caveat |
| :--- | :--- | :--- |
| **Control Plane & Runtime** | Hardened static pods + embedded `etcd` (`v3.7.4` in `v1.37.4`), `containerd`, `runc`, `crictl`, compiled with FIPS-validated Go BoringCrypto (`GoBoring`) | Static pods preserve upstream Kubernetes parity and CIS auditability, at higher RAM overhead than K3s ([RKE2 FIPS Docs](https://docs.rke2.io/security/fips_support)) |
| **CNI Plugins & Dataplane** | Bundles Canal (default), Cilium (`v1.20.5` / chart `1.20.400`), Calico (eBPF added Jan 2026), Flannel, and secondary Multus (`v4.3.102`); `nftables` added Jul 2026 | **Only Canal** is rebuilt for FIPS compliance in upstream RKE2 docs; only Calico and Flannel support Windows nodes ([RKE2 FIPS Docs](https://docs.rke2.io/security/fips_support); [RKE2 Network Options](https://docs.rke2.io/networking/basic_network_options)) |
| **Ingress & Gateway API** | Traefik (`v3.7.16`) default as of `v1.36`; `ingress-nginx` removed for new `v1.37` clusters; Gateway API `1.6.3` | Pre-Apr 2026 releases (`< v1.33.11`/`v1.34.7`/`v1.35.4`) deleted Gateway API CRDs if Traefik was disabled after being enabled ([SUSE Networking Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)) |
| **DNS & Cilium LRP** | Customizable NodeLocal DNSCache Corefile + `use_cilium_lrp: true` with Cilium `localRedirectPolicy: true` (Sep 2026+) | Requires `kubeProxyReplacement: true` when using Cilium LRP; IPVS mode deprecated in K8s `v1.35` ([SUSE Networking Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)) |
| **Secrets at Rest** | Automatic AES-CBC encryption config + `rke2 secrets-encrypt rotate-keys` (`start` -> `prepare` -> `rotate` -> `reencrypt_finished`) | FIPS 140-2 compliance requires `aescbc`; improper rotation without an etcd snapshot risks permanent data loss ([RKE2 Secrets Encryption](https://docs.rke2.io/security/secrets_encryption)) |
| **Add-ons & Isolation** | Air-gapped image tarballs, Windows agent + Windows BGP, GPU Operators, Kata Containers, `rke2-security-responder`, Harvester CSI (`v0.2.12`) | Conventional host OS (RHEL/SLES/Ubuntu/Debian) still requires separate OS patching, SSH hardening, and kernel maintenance ([SUSE Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)) |

## 3. Design Trade-Offs & Failure Modes

1. **Mutable Host OS Responsibility**: Because RKE2 is a Kubernetes distribution rather than an OS, the underlying Linux distribution (RHEL, SLES, Ubuntu, Debian) retains SSH, systemd, and package-manager drift surfaces. Compliance audits must therefore cover *both* host OS CIS benchmarks and RKE2 CIS profiles ([WZ-IT, Sep 2026](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/)).
2. **FIPS vs. Cilium eBPF Tension**: RKE2's upstream FIPS documentation explicitly notes that among its bundled CNIs, **only Canal** is rebuilt with FIPS-validated crypto modules ([RKE2 FIPS Docs](https://docs.rke2.io/security/fips_support)). Teams wanting strict FIPS 140-2/3 end-to-end compliance *and* Cilium eBPF / Hubble / kube-proxy replacement must verify SUSE Rancher Prime FIPS builds or accept a Canal compliance boundary.
3. **Gateway API CRD Deletion Hazard on Older 2026 Builds**: Prior to the April 2026 patch cycle (`v1.33.11+rke2r1`, `v1.34.7+rke2r1`, `v1.35.4+rke2r1`), disabling the bundled Traefik add-on after enabling it purged Gateway API CRDs cluster-wide—a high-impact failure mode if Cilium Gateway API or Envoy Gateway is running alongside RKE2 ([SUSE Networking Docs](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)).
4. **Secrets Key Rotation Sequencing**: On HA 3-server control planes, `rke2 secrets-encrypt` requires sequential `systemctl restart rke2-server.service` across `S1`, `S2`, and `S3` only after confirming `reencrypt_finished` status; interrupting or reordering restarts without a verified etcd snapshot can render Secrets unreadable ([RKE2 Secrets Encryption](https://docs.rke2.io/security/secrets_encryption)).

## 4. Comparison: SUSE RKE2 vs. Talos Linux vs. K3s

| Dimension | SUSE RKE2 (`v1.34`–`v1.37.X`) | Talos Linux (`1.12`–`1.14`) | SUSE K3s |
| :--- | :--- | :--- | :--- |
| **Operating Model** | Kubernetes distribution on mutable Linux (RHEL/SLES/Ubuntu/Debian) | Immutable, API-only Linux OS appliance (no SSH, no shell) | Lightweight single-binary K8s distribution on mutable Linux |
| **License** | Apache-2.0 | MPL-2.0 | Apache-2.0 |
| **Control Plane & Datastore** | Static pods + `containerd` + embedded `etcd` | Static pods + `containerd` + embedded `etcd` via `talosctl` / Omni | Single Go binary + SQLite default (embedded `etcd` for HA) |
| **Compliance & FIPS** | **Turnkey**: CIS 1.10–2.0 guides, FIPS 140-2/140-3, SELinux MCS, Trivy scans | Minimal attack surface by construction (read-only squashfs, mTLS API); FIPS requires custom/enterprise builds | Minimal defaults; requires manual CIS hardening and non-FIPS builds |
| **Windows / Legacy Host Fit** | Supports Windows agent nodes, Windows BGP, and existing enterprise Linux/RHEL estates | Linux-only bare metal / VM / cloud appliances | Linux-only; ideal for constrained edge/ARM/IoT nodes |
| **Best Fit for Our Stack** | Regulated/FIPS-mandated enterprise clusters or customer-mandated RHEL/SLES hosts | Primary default for `fleet`, `launchpad`, and Threadripper homelab (zero OS drift, declarative API) | Ultra-lightweight single-node/edge dev boxes |

Sources: [WZ-IT — k3s, k0s, RKE2 or Talos (Sep 2026)](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/), [WZ-IT — k3s vs. RKE2 vs. Talos (Oct 2026)](https://wz-it.com/en/knowledge/kubernetes/k3s-vs-rke2-vs-talos/), and [SUSE RKE2 Documentation](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html).

## 5. Concrete Relevance to `fleet`, `launchpad`, Talos & Homelab

- **Keep Talos Linux as Primary for `fleet` and Homelab**: For self-managed bare-metal clusters (`fleet`, Threadripper homelab, Cozystack/LINSTOR), Talos Linux eliminates host OS drift, SSH surfaces, and mutable Linux patching overhead that RKE2 still inherits.
- **Keep RKE2 as the Regulated / Customer-Linux Escape Hatch**: When a `fleet` or `launchpad` deployment must run on customer-mandated RHEL/SLES VMs, requires out-of-the-box **FIPS 140-2/140-3** and **CIS 2.0** self-assessment artifacts, or needs Windows worker nodes, RKE2 (`>= v1.36.5+rke2r1` or `v1.37.X`) is the cleanest upstream-aligned fallback.
- **Shared Cross-Distribution Lessons (`v1.35`–`v1.37`)**: RKE2's 2026 migration timeline reinforces two immediate hygiene checks for our own Talos/Kubernetes clusters: (1) complete any remaining `ingress-nginx` -> **Cilium Gateway API / Traefik** migrations before `v1.37`, and (2) use **Cilium `kubeProxyReplacement: true` + `nftables`** rather than deprecated IPVS mode.

## 6. Related Catalog Entries

- [Kubernetes 1.35 ("Timbernetes", 2025–2026): In-Place Pod Resize, Gang Scheduling & Ingress-NGINX / cgroup v1 Phaseout](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
- [Cilium 1.18–1.20 & Tetragon 1.8 (2025–2026): eBPF Gateway API, ExternalAuth, Multi-Pool IPAM & Stateful Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [CNCF Tinkerbell (2025–2026): Single-Binary Consolidation, Smee, Rufio, Tootles, CaptainOS/HookOS & CAPT vs. Sidero Omni & MAAS](./cncf-tinkerbell-2025-2026-single-binary-consolidation-smee-rufio-tootles-hookos-capt-and-vs-sidero-omni-and-maas-for-talos-fleet-and-homelab-2026.md)
- [Bare-Metal Kubernetes Load Balancing (2025–2026): Cilium BGP v2, L2 Announcements, MetalLB, FRR-K8s, kube-vip & Talos Native VIP](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)
- [Harvester HCI v1.8.3–v1.10-rc6 vs. Talos/LINSTOR, XCP-ng & Proxmox (2026)](./harvester-hci-v183-to-v110-rc6-2026-kubevirt-longhorn-v2-spdk-lockups-third-party-csi-authz-cves-vs-talos-linstor-xcpng-and-proxmox-2026.md)

## 7. Sources

1. [SUSE Documentation — RKE2 Networking Services (Traefik Default, `ingress-nginx` Removal, Cilium LRP, Gateway API CRD Caveat)](https://documentation.suse.com/cloudnative/rke2/latest/en/networking/networking_services.html)
2. [RKE2 Release Notes — `v1.37.X` (Dec 28, 2026)](https://docs.rke2.io/release-notes/v1.37.X)
3. [RKE2 Documentation — FIPS 140-2 Enablement & GoBoring Architecture](https://docs.rke2.io/security/fips_support)
4. [RKE2 Documentation — Network Options (Calico eBPF, `nftables`, Cilium, Multus)](https://docs.rke2.io/networking/basic_network_options)
5. [RKE2 Documentation — Secrets Encryption & Key Rotation (Dec 28, 2026)](https://docs.rke2.io/security/secrets_encryption)
6. [RKE2 Documentation — Certificate Management & CIS 2.0 / 1.12 Guides (Dec 21, 2026)](https://docs.rke2.io/security/certificates)
7. [SUSE Cloud Native CVE Scans — RKE2 `v1.35` / `v1.36.8` / `v1.37.4`](https://scans.rancher.com/rke2-v1.35-prerelease.html)
8. [WZ-IT — k3s, k0s, RKE2 or Talos: Kubernetes Distributions Compared (Sep 2026)](https://wz-it.com/en/blog/k3s-k0s-rke2-talos-kubernetes-distributions-comparison/)
9. [WZ-IT — k3s vs. RKE2 vs. Talos: Which Kubernetes Distribution? (Oct 2026)](https://wz-it.com/en/knowledge/kubernetes/k3s-vs-rke2-vs-talos/)
