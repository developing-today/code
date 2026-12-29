# Talos Linux `v1.16.0-alpha.0`, `v1.15.0`/`v1.14.9` & Sidero Omni `v1.15.2` (Dec 2026): `GHSA-f8w3-6xjc-xvf6` Image Pull Policy, UKI Disk GUIDs, `/dev/kvm` Isolation, `containerd` v4 & FIPS 140-3 Revert

> **Status**: Living Research Reference (`Lane 4 — Databases, AuthZ & Infra`)
> **Verified**: 2026-12-28
> **Primary Targets**: Threadripper homelab, `fleet`, `super`, Kubernetes/Talos bare-metal & hypervisor control plane, LINSTOR/DRBD & storage security
> **Related Catalog Entries**:
>
> - [Talos Linux `1.15` Hypervisor, TPM Lock & Sidero Omni `1.15` (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
> - [Talos Linux `1.15` Post-Quantum CA (`P-384` / `ML-DSA`) & CIS v2 Refresh (2026)](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
> - [Talos `1.15` Hypervisor & Omni `1.15` vs. IncusOS and KubeVirt for Homelab](./talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab.md)
> - [Talos `1.14` `sandboxd`, Image Factory Only & Bottlerocket TUF (2026)](./talos-114-sandboxd-image-factory-only-and-bottlerocket-tuf-2026.md)
> - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos (2026)](./spiffe-spire-workload-identity-k8s-talos-2026.md)
> - [XCP-ng `8.3 LTS` (Aug–Oct 2026) Live Leaf Coalesce, LINSTOR DB Backups & XCP-ng `9.0 Alpha` (Dec 2026)](./xcp-ng-83-lts-aug-oct-2026-live-leaf-coalesce-linstor-db-backups-and-xcp-ng-90-alpha-dec-2026-2026.md)

## Executive Summary

Between **December 15 and December 24, 2026**, Sidero Labs shipped a rapid security and architectural wave across both **Talos Linux** (`v1.14.9` on Dec 22, `v1.15.0` GA on Dec 23, and `v1.16.0-alpha.0` on Dec 24, [Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)) and **Sidero Omni** (`v1.15.0` on Dec 15, `v1.15.1` on Dec 17, and `v1.15.2` on Dec 23, [Releases · siderolabs/omni](https://github.com/siderolabs/omni/releases)). Collectively, these releases harden the bare-metal hypervisor and registry attack surface while exposing real-world upgrade pitfalls that directly impact our Threadripper homelab and `fleet` control planes:

1. **Talos `v1.16.0-alpha.0` Image Pull Destination Policy (`GHSA-f8w3-6xjc-xvf6`)**: Talos-native image pulls (`etcd`, `kubelet`, installer, `ContainerConfig`, `talosctl image pull`) now enforce SSRF and redirect-destination restrictions by default—blocking private/loopback/link-local redirects from public registries, banning HTTPS-to-HTTP downgrades, and requiring HTTPS + public IPs for cross-host manifest layer URLs ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)).
2. **Deterministic UKI-Derived Disk GUIDs & `/dev/kvm` Hypervisor Isolation (`v1.16.0-alpha.0`)**: Disk GUIDs, partition GUIDs, and filesystem UUIDs are now derived from the UKI digest (Talos version + kernel args + extensions) so a Talos hypervisor host can distinguish its own boot/system disk from Talos guest VM disks while preserving bit-for-bit reproducible images. Simultaneously, commit `c0f65e430` labels `/dev/kvm` and restricts it to the hypervisor stack, alongside new `StoragePoolService` VM image lifecycle APIs and `container bridge network mode` ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)).
3. **CRI TPM-Lock Gate Backported to `v1.14.9` & `v1.15.0` GA**: CRI (`containerd`) and `kubelet` now wait until `PCR 11` is extended (`start-the-world`, tracked via `PCRLockStatus`)—even on nodes without a hardware TPM—meaning a misconfigured volume selector for `STATE`, `EPHEMERAL`, or any TPM-encrypted volume stalls pod startup indefinitely ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)).
4. **Omni `v1.15.2` Emergency FIPS 140-3 Revert (`53dc3bda`)**: Omni `v1.15.0` built `omni` and `omnictl` in Go FIPS 140-3 mode (dropping plain X25519 key exchange), which broke connectivity to older **Talos `1.10.x`** clusters and forced an immediate revert in `v1.15.2` on Dec 23, 2026 ([Releases · siderolabs/omni](https://github.com/siderolabs/omni/releases)).

### Claim Classification

| Category                                                      | Grounding in This Report                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| :------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Primary Facts**                                    | Exact release dates, signed commit SHAs (`88a74ec`, `b56a020`, `94a941e`, `f807f1c`, `c70797c`, `0caa7c9`), component versions (Linux `7.3.10`, Kubernetes `1.38.0`, etcd `3.7.5`, containerd `2.3.9`, runc `1.6.1`, Flannel `0.29.0`, Go `1.27.5`), `GHSA-f8w3-6xjc-xvf6` policy rules, `containerd` config v4 table, `PCRLockStatus` gating, Omni `v1.15.2` FIPS revert commit `53dc3bda`, Host Pool (`FEATURE_STATE_DISABLED`) irreversibility, and `EtcdCAConfig` patch ban ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases); [Releases · siderolabs/omni](https://github.com/siderolabs/omni/releases)). |
| **Upstream Performance Claims**                               | Sidero reports in `v1.15.0` release notes that ECDSA `P-384` operations in Go are roughly **6x slower for signing** and **9x slower for verification** than `P-256` (due to `P-256`'s assembly-optimized path), and that `ML-DSA-65` / `ML-DSA-87` PEM CA certs grow from `0.5 KiB` to `~7.5 KiB` / `~10 KiB` (adding `~9 KiB` / `~12.5 KiB` base64-encoded to machine configs).                                                                                                                                                                                                                                                          |
| **Architectural Recommendations for `developing-today/code`** | Staying on Talos `v1.15.0` GA + Omni `v1.15.2` (skipping `v1.15.0`/`v1.15.1` Omni builds and holding `v1.16.0-alpha.0` to lab nodes only), auditing `CRICustomizationConfig` TOML paths before upgrading from `1.14.x`, and using `ImagePullConfig` log-only mode if homelab split-horizon registries mix public/private IPs.                                                                                                                                                                                                                                                                                                             |

## 1. Component & Release Matrix (Dec 2026)

| Release                     | Date       | Signed Commit | Linux     | Kubernetes | etcd    | containerd / runc | Go Toolchain | Key Headline                                                                                                                  |
| :-------------------------- | :--------- | :------------ | :-------- | :--------- | :------ | :---------------- | :----------- | :---------------------------------------------------------------------------------------------------------------------------- |
| **Talos `v1.16.0-alpha.0`** | 2026-12-24 | `88a74ec`     | `7.3.10`  | `1.38.0`   | `3.7.5` | `2.3.9` / `1.6.1` | `1.27.5`     | `GHSA-f8w3-6xjc-xvf6` pull policy, UKI disk GUIDs, `/dev/kvm` isolation, `trustd` bind narrowing, digest-pinned `upgrade-k8s` |
| **Talos `v1.15.0` GA**      | 2026-12-23 | `b56a020`     | `7.3.10`  | `1.38.0`   | `3.7.5` | `2.3.9` / `1.6.1` | `1.27.5`     | `P-384`/`ML-DSA` PKI, `PCRLockStatus` CRI gate, `containerd` v4, `syncfs` layer unpack, `bootdisk`/`systemdisk` detection     |
| **Talos `v1.14.9`**         | 2026-12-22 | `94a941e`     | `6.18.70` | `1.37.1`   | `3.7.5` | `2.3.8` / `1.5.4` | `1.26.12`    | Backported CRI TPM-lock gate, LUKS header validation hardening, key verification on open volumes                              |
| **Omni `v1.15.2`**          | 2026-12-23 | `f807f1c`     | —         | —          | —       | —                 | —            | Disables FIPS 140-3 build (`53dc3bda`) to restore Talos `1.10.x` compatibility                                                |
| **Omni `v1.15.1`**          | 2026-12-17 | `c70797c`     | —         | —          | —       | —                 | —            | 5-min CLI key approval timeout + consent warning; skips etcd/node audits on locked clusters                                   |
| **Omni `v1.15.0`**          | 2026-12-15 | `0caa7c9`     | —         | —          | —       | —                 | —            | Host Pools (no K8s/etcd), Talos VMs/Containers UI, SideroLink WG PSK, `DryRunStatus`, RBAC/audit hardening                    |

## 2. Talos `v1.16.0-alpha.0` Security & Hypervisor Architecture

### Image Pull Destination Policy (`GHSA-f8w3-6xjc-xvf6`)

Container registries routinely redirect layer downloads and OAuth token exchanges to separate hosts (CDNs, S3/R2 buckets, or internal token issuers). Prior to `v1.16.0-alpha.0`, a compromised or malicious registry could redirect Talos's privileged host-side image puller (`etcd`, `kubelet`, installer, `ContainerConfig`, `talosctl image pull`) to internal metadata services (`169.254.169.254`), loopback services (`127.0.0.1`), or downgrade HTTPS to plaintext HTTP ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)).

`v1.16.0-alpha.0` enforces three rules by default:

1. Redirect targets and token realms may resolve only to **public IPs** or **IPs in the same address class** (private, loopback, link-local) as the registry/mirror endpoint itself.
2. An HTTPS registry endpoint **cannot redirect to plain HTTP** (also enforced when requests traverse an HTTP proxy).
3. Cross-host layer URLs embedded in image manifests must use **HTTPS and public IPs**.

**Operational Escape Hatch & Scope Boundary**: Split-horizon environments where a registry sits on a public IP while its token server or blob store sits on a private RFC 1918 IP will fail pulls unless operators apply an `ImagePullConfig` document with `enforceDestinationPolicy: false` (logging violations instead of blocking). Crucially, this document applies **only to Talos-native pulls**, not to Kubernetes workload pods pulled via CRI (`containerd`).

### UKI-Derived Disk GUIDs, `/dev/kvm` Labeling & Native Hypervisor Maturity

Running Talos as a bare-metal hypervisor hosting Talos guest VMs previously suffered from **disk-identity collisions**: every Talos image shipped identical GPT disk GUIDs, partition GUIDs, and filesystem UUIDs, risking host/guest volume confusion during discovery. `v1.16.0-alpha.0` seeds all disk/partition GUIDs and filesystem UUIDs from the **UKI digest** (version + kernel arguments + system extensions)—keeping images deterministic/reproducible while giving host and guest disks distinct identities ([Releases · siderolabs/talos](https://github.com/siderolabs/talos/releases)).

Additional `v1.16.0-alpha.0` hypervisor and security commits include:

- **`/dev/kvm` SELinux/Security Confinement (`c0f65e430`)**: Labels `/dev/kvm` and restricts access strictly to the Talos hypervisor stack, preventing arbitrary privileged pods or extensions from touching KVM directly.
- **`StoragePoolService` (`18fbf5714`) & `VirtualMachineConfig` (`34c919e8e`)**: Adds API primitives to list/delete VM disk images and toggle `video.enabled` on VMs, alongside `container bridge network mode` (`d765f7433`) and `hypervisor-aws-arm64` release-gate coverage (`79742ee17`).
- **`trustd` Listener Lockdown (`f733c44f2`)**: Binds `trustd` solely to node addresses and `127.0.0.1` (dynamically reacting to address changes) while explicitly excluding the SideroLink tunnel IP and Kubernetes pod/service CIDRs.
- **Digest-Pinned Kubernetes Upgrades (`80387464a`)**: `talosctl upgrade-k8s` now accepts exact digest-pinned refs (`--apiserver-image-ref registry.example.com/kube-apiserver:v1.35.0@sha256:<digest>`), eliminating mutable-tag drift during control-plane upgrades.

## 3. Talos `v1.15.0` / `v1.14.9` Operational & Storage Trade-Offs

- **CRI Waits for TPM Lock (`PCR 11`, `PCRLockStatus`)**: Both `v1.15.0` and backported `v1.14.9` block `cri` (and therefore `kubelet` and all pods) until `STATE`, `EPHEMERAL`, and every TPM-encrypted volume are mounted and `STATE` key slots match machine config, extending `PCR 11` with `start-the-world`. **Failure mode**: This gate runs even on hardware without a TPM; a stale or non-matching disk selector in `ExistingVolumeConfig`/volume config leaves the node running with zero pods and a 5-minute warning loop until fixed (`talosctl get pcrlockstatus` / `talosctl service cri`).
- **`containerd` Config Version 4 Silent-Ignore Trap**: `v1.15.0` switches generated `containerd` config from `version = 3` to `version = 4`. Any custom `CRICustomizationConfig` still using top-level `[metrics]`, `[grpc]`, `[ttrpc]`, or `[debug]` sections is **silently ignored** (logging only `Ignoring unknown key in TOML`) unless migrated to `[plugins."io.containerd.server.v1.*"]` and `[plugins."io.containerd.metrics.v1.grpc-prometheus"]`. Moreover, `ttrpc` no longer inherits the `grpc` address automatically.
- **Crash-Consistent Image Unpacks (`syncfs`) vs. Pull Throughput**: CRI `containerd` now executes `syncfs` after unpacking each image layer before committing the snapshot, preventing zero-length files (`exec format error`) after sudden power loss. Because `syncfs` flushes all dirty data on the `EPHEMERAL` filesystem, write-heavy nodes experience higher I/O latency spikes during image pulls (overridable via `CRICustomizationConfig` if throughput outweighs power-loss safety).
- **PKI Performance & Cloud User-Data Limits**: Default CAs move from `Ed25519`/`P-256` to `ECDSA P-384` (upstream-reported ~6x slower signing / ~9x slower verification in Go), and optional `--with-pqc` enables `ML-DSA-65`/`ML-DSA-87` (FIPS 204) for the Talos API CA (requiring TLS 1.3 and Go `1.27+` clients). Because `ML-DSA` adds `~9–12.5 KiB` to base64 machine configs, AWS `16 KiB` user-data limits require `--with-docs=false --with-examples=false` plus gzip compression.
- **DRBD `9.3.5` Kernel Module Refresh**: Note that `siderolabs/pkgs` bumped DRBD to **`9.3.5`** (visible in `v1.14.7` / carried into `1.15+`), directly relevant for LINSTOR/DRBD storage pools on Talos.

## 4. Sidero Omni `v1.15.0` -> `v1.15.2` Control-Plane Hardening & Host Pools

1. **FIPS 140-3 Rollout & `v1.15.2` Revert**: Omni `v1.15.0` compiled `omni` and `omnictl` in Go FIPS 140-3 mode, disabling plain `X25519` key exchange and requiring >= 2048-bit RSA + TLS 1.2/1.3 approved suites. Because this broke legacy **Talos `1.10.x`** clusters, `v1.15.2` (Dec 23, 2026) disabled FIPS builds (`53dc3bda`). Operators running heterogeneous fleets should jump straight to **`v1.15.2`**, skipping `v1.15.0` and `v1.15.1`.
2. **Kubernetes-less "Host Pools"**: With a Talos config contract `>= 1.15`, Omni lets operators create a cluster (or individual `MachineSet` / `MachineSetNode`) with `features.kubernetes: FEATURE_STATE_DISABLED` and no Kubernetes version—hiding Kubernetes and etcd controls so Omni manages bare-metal Talos hypervisor VMs and Talos Containers directly. **Irreversibility caveat**: Kubernetes can only be disabled at resource creation time and cannot be re-enabled later; Host Pools cannot yet be created via cluster templates or exported/imported as templates ([Releases · siderolabs/omni](https://github.com/siderolabs/omni/releases)).
3. **Control-Plane Security Tightening (`v1.14.2`–`v1.15.2`)**:
   - **Breaking CLI/API Change**: `omnictl serviceaccount create` now requires `--role` (removing `--use-user-role`, which previously silently granted `Admin` unless `--use-user-role=false` was passed).
   - **etcd CA Secret Guard**: Omni rejects config patches containing `EtcdCAConfig` or `cluster.etcd.ca` so etcd private keys cannot leak through patch layers.
   - **SideroLink WireGuard PSK & LB Binding**: Omni provisions per-node WireGuard pre-shared keys on Talos `1.15+` and restricts each cluster's Kubernetes API load balancer strictly to Omni's SideroLink address and `127.0.0.1` instead of `0.0.0.0`.
   - **Locked-Cluster Dry Runs (`DryRunStatus`) & RBAC/Audit**: Locked clusters now run non-mutating Talos config dry runs automatically, while audit logs record kubeconfig/talosconfig issuance (and refusals), OIDC logins, and proxied `exec`/`attach`/`portforward` calls.

## 5. Failure Modes & Upgrade Checklist

| Hazard                                           | Trigger Condition                                                                                      | Mitigation                                                                                                          |
| :----------------------------------------------- | :----------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| **Stalled Node Boot (`cri` waiting)**            | Upgrading to Talos `v1.14.9` or `v1.15.0+` with a volume selector matching no disk                     | Check `talosctl get pcrlockstatus` and `talosctl service cri`; fix or remove stale volume configs before upgrading. |
| **Silent `containerd` Metrics/gRPC Loss**        | Upgrading to Talos `v1.15.0+` with `version = 3` `CRICustomizationConfig`                              | Rewrite `[metrics]`, `[grpc]`, `[ttrpc]`, `[debug]` under `[plugins."io.containerd.server.v1.*"]`.                  |
| **Flannel Port `8081` Collision**                | Generating new Talos `v1.16+` configs on nodes running a host-networked service on `:8081`             | Override Flannel `healthzPort` or relocate host-networked listeners.                                                |
| **Split-Horizon Registry Pull Failure**          | Upgrading to Talos `v1.16+` with a public-IP registry redirecting blobs/tokens to private RFC 1918 IPs | Align registry + blob store IP class, or set `ImagePullConfig` (`enforceDestinationPolicy: false`) while migrating. |
| **Omni `v1.15.0`/`v1.15.1` TLS Handshake Break** | Managing Talos `1.10.x` nodes from Omni `1.15.0`/`1.15.1`                                              | Deploy Omni **`v1.15.2`** (FIPS build disabled) and upgrade legacy nodes past Talos `1.10.x`.                       |

## 6. Concrete Relevance & Actionable Ideas for `developing-today/code`

- **Threadripper Homelab Hypervisor Strategy**: Talos `v1.16.0-alpha.0`'s UKI-derived disk GUIDs, `/dev/kvm` confinement, `StoragePoolService`, and Omni `v1.15.2`'s Kubernetes-less **Host Pools** directly close the main operational gaps that previously favored XCP-ng `8.3 LTS` or IncusOS for pure VM hosts. However, because `v1.16.0-alpha.0` is pre-release and Host Pools still lack cluster-template export/import, keep production homelab hypervisor workloads on **Talos `v1.15.0` GA + Omni `v1.15.2`** (or XCP-ng `8.3 LTS` until `v1.16.0` GA + template support land).
- **`fleet` Control-Plane Security Baseline**:
  1. Adopt **digest-pinned `talosctl upgrade-k8s`** (`--apiserver-image-ref ...@sha256:...`) once on Talos `1.16` so cluster upgrades match our hermetic Nix pin discipline.
  2. Audit all `CRICustomizationConfig` patches and Omni `serviceaccount create` automation scripts (`--role` required, zero `EtcdCAConfig` patches) before promoting `v1.15.0`/`v1.15.2`.
  3. Enable `DiskSMARTConfig` (default in new `1.15` configs; opt-in on upgraded clusters) on Threadripper NVMe/SATA pools to surface drive wear via `SMARTStatus` without spinning up standby rotational disks.
  4. Keep `P-384` as the default CA for `fleet` clusters today and defer `--with-pqc` (`ML-DSA`) until all external automation clients (`talosctl`, Terraform/Pulumi providers, CI runners) are built on Go `1.27+` with TLS 1.3.

## 7. Primary Sources & Further Reading

- [Releases · `siderolabs/talos` (`v1.16.0-alpha.0`, Dec 24, 2026; `v1.15.0`, Dec 23, 2026; `v1.14.9`, Dec 22, 2026)](https://github.com/siderolabs/talos/releases)
- [Releases · `siderolabs/omni` (`v1.15.2`, Dec 23, 2026; `v1.15.1`, Dec 17, 2026; `v1.15.0`, Dec 15, 2026)](https://github.com/siderolabs/omni/releases)
- [Releases · XCP-ng Documentation (`9.0 Alpha`, Dec 18, 2026; `8.3 LTS` EOL `2028-11-30`)](https://docs.xcp-ng.org/releases/)
