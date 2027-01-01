# Talos Linux GitOps After `talhelper` EOL (Aug 2026): `postfinance/topf`, `mirceanton/talstomize`, `cozystack/talm`, and `terraform-provider-talos` `v0.13` vs. Sidero Omni BSL for Fleet and Homelab

- **Category**: Databases, AuthZ & Infra (`databases-authz-infra`, Research Library Lane 4)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane4-b208-v1`
- **Refs**: `#20785`

---

## Executive Summary

On **August 25–26, 2026**, `budimanjojo/talhelper` shipped its final release (`v3.1.17`, BSD-3) and was **archived read-only**, ending four years as the default homelab and small-fleet declarative GitOps wrapper for Talos Linux (`talconfig.yaml` + SOPS) ([budimanjojo/talhelper](https://github.com/budimanjojo/talhelper), [talhelper releases](https://github.com/budimanjojo/talhelper/releases)). The maintainer explicitly pointed downstream users to two active successors: **[postfinance/topf](https://github.com/postfinance/topf)** (MIT, enterprise-backed by PostFinance) and **[mirceanton/talstomize](https://github.com/mirceanton/talstomize)** (Kustomize-style single-manifest renderer and live diff tool). Alongside them, **[cozystack/talm](https://github.com/cozystack/talm)** (Apache-2.0 with two MPL-2.0 ported Talos 1.14 helper files) and Sidero's official **[terraform-provider-talos](https://github.com/siderolabs/terraform-provider-talos/blob/main/CHANGELOG.md)** (`v0.12.0` / `v0.13.0-beta.1` for Talos 1.15) define the FOSS GitOps alternatives to **[Sidero Omni](https://github.com/utkuozdemir/sidero-omni)**, whose server remains under BSL-1.1 (free self-hosted for non-production only; commercial license or SaaS starting at \$10/mo for up to 10 nodes in production).

For `developing-today/code`, **Fleet**, and Drew's **Threadripper homelab**, this inflection point matters immediately: Talos `v1.14` (released `2026-09-03`) and `v1.15` (Dec 2026) shifted machine configs heavily toward typed multi-document schemas (`HostnameConfig`, `UnattendedInstallConfig`, `KubeClusterConfig`, `KubeNodeConfig`, `KubeletConfig`, `KubeNetworkConfig`) and enforced a Kubernetes `1.33`–`1.38` floor on Talos 1.15. Frozen `talhelper v3.1.17` stopped at `talos/pkg/machinery v1.14.0-alpha.2` and will increasingly fail validation and schematic generation on Talos `1.14+` and `1.15+`.

---

## 1. Architecture & Evolution: Why `talhelper` Froze and How the 2026 Successors Diverged

`talosctl gen config` outputs full per-cluster YAML files (`controlplane.yaml`, `worker.yaml`) that embed raw cluster secrets and require manual `--config-patch` chains per node. From 2022 through mid-2026, `budimanjojo/talhelper` bridged that gap by combining a single `talconfig.yaml` with native SOPS decryption and `talosctl` command generation. However, Talos's rapid 2025–2026 schema migration—moving away from monolithic `v1alpha1` machine configs toward typed multi-document configs (`HostnameConfig` in 1.12, `UnattendedInstallConfig` and split `Kube*Config` documents in 1.14) plus Image Factory schematics—turned wrapper maintenance into a continuous schema-tracking treadmill.

After `talhelper` archived in August 2026, four distinct architectural patterns emerged across the Talos ecosystem:

| Tool                           | Maintainer & License                            | Primary Model                                                                                            | Secret Handling                                                                                          | Live Drift / Upgrade Safety                                                                                | Talos 1.14–1.15 / K8s Status (Dec 2026)                                                                                        |
| :----------------------------- | :---------------------------------------------- | :------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- |
| **`postfinance/topf`**         | PostFinance (MIT)                               | Layered Git folders (`topf.yaml`, `all/`, `control-plane/`, `worker/`, `class/<group>/`, `node/<node>/`) | SOPS + `# topf:redact` before diffing                                                                    | Single binary bootstraps, configures, upgrades, and resets cluster                                         | Explicitly tested with **Talos 1.14 & 1.15** and **K8s 1.37.4 / 1.38.0**                                                       |
| **`mirceanton/talstomize`**    | Community (`mirceanton`)                        | Single `talstomize.yaml` Kustomize-style patch stack                                                     | Reads external `talos-secrets.yaml` (supports SOPS); `.env` auto-load with strict unset-`${VAR}` failure | `talstomize diff -f .` diffs running vs. desired Talos/K8s/schematic/extensions/kernel args (exit `0`/`1`) | Built-in `talosctl validate` (`--mode metal`/`cloud`); auto-emits `HostnameConfig` (1.12+) & `UnattendedInstallConfig` (1.14+) |
| **`cozystack/talm`**           | Ænix / Cozystack (Apache-2.0 + 2 MPL-2.0 files) | Helm-like Go templates + bare-metal `lookup` auto-discovery                                              | Project-local `age` key (`talm.key`, `secrets.encrypted.yaml`, `talosconfig.encrypted`)                  | `talm upgrade` RPC pre-flight upgrade-path check (`#243`); library & preset drift warnings                 | Talos `1.14.2` typed `Kube*Config` documents; Cozystack DRBD/ZFS presets                                                       |
| **`terraform-provider-talos`** | Sidero Labs (MPL-2.0)                           | Declarative OpenTofu / Terraform state (`talos_machine_configuration_apply`, `talos_cluster_kubeconfig`) | State-encrypted secrets (OpenTofu state encryption / KMS)                                                | Plan/apply drift via Terraform state; HA `control_plane_nodes` bootstrap fix (`v0.12.0`)                   | `v0.12.0` (Talos 1.14) and `v0.13.0-beta.1` (Talos `1.15.0-beta.1`, Go 1.27, K8s `1.33`–`1.38`)                                |
| **Sidero Omni**                | Sidero Labs (BSL-1.1 server / MPL-2.0 client)   | Managed control plane + WireGuard `SideroLink` VPN                                                       | Omni-managed keys + `--trusted-roots-file` private CA delivery (`1.14+`)                                 | Per-machine staged upgrade progress + SMART/MD/LVM disk health (`1.14+`/`1.15`)                            | Commercial license or SaaS (\$10/mo up to 10 nodes) required for production                                                    |

_Verification note_: All version numbers, licenses, and archival dates above are verified directly from upstream GitHub repositories, release notes, and documentation as of December 2026 ([postfinance/topf](https://github.com/postfinance/topf), [mirceanton/talstomize](https://github.com/mirceanton/talstomize), [cozystack/talm](https://github.com/cozystack/talm), [terraform-provider-talos CHANGELOG](https://github.com/siderolabs/terraform-provider-talos/blob/main/CHANGELOG.md), [Sidero Omni 1.14](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)).

---

## 2. Deep Dive: Each Successor's Design & Trade-Offs

### 2.1 `postfinance/topf` (Talos Orchestrator by PostFinance)

- **Architecture**: Keeps a cluster in a small Git directory tree (`topf.yaml` plus `all/`, `control-plane/`, `worker/`, `class/<group>/`, and `node/<hostname>/` patch directories). A single Go binary (`brew install postfinance/tap/topf` or `ghcr.io/postfinance/topf`) orchestrates bootstrap, config rendering, upgrades, and resets ([postfinance/topf](https://github.com/postfinance/topf)).
- **Ecosystem momentum**: Adopted by `onedr0p/cluster-template` (`mise run //talos:render` and `mise run //talos:apply-node <node>`), replacing `talhelper` as the default `home-operations` GitOps pattern ([onedr0p/cluster-template](https://github.com/onedr0p/cluster-template)).
- **Security & CI polish (Dec 2026)**: Recent commits added `# topf:redact` field annotations and secret redaction _before_ generating diffs, plus non-Kubernetes node support (containers/VMs on Talos 1.15) and required-Kubernetes-version guards ([postfinance/topf](https://github.com/postfinance/topf)).
- **Trade-off**: Opinionated directory hierarchy; best suited when you want full lifecycle orchestration (including upgrades and node classes like `class/gpu/`) from Git without introducing OpenTofu state files.

### 2.2 `mirceanton/talstomize`

- **Architecture**: A lean Kustomize-like CLI (`brew tap mirceanton/taps && brew install talstomize` or `ghcr.io/mirceanton/talstomize`) driven by a single `talstomize.yaml`. Unknown fields fail loudly rather than being silently ignored ([mirceanton/talstomize](https://github.com/mirceanton/talstomize)).
- **Strict validation & zero secret generation**: `talstomize` deliberately never generates or rotates cluster secrets—you run `talosctl gen secrets -o talos-secrets.yaml` once (optionally SOPS-encrypted). Before writing rendered configs to `./_out`, it runs the same static checks as `talosctl validate` (`--mode metal` or `--mode cloud`), rejecting mixed legacy `v1alpha1` + Talos 1.14 document duplicates so partial/broken configs are never written.
- **Standout CI feature (`talstomize diff`)**: Queries live nodes and reports not just YAML diffs, but whether a previously applied `talosVersion`, `kubernetesVersion`, Image Factory schematic, system extension (e.g., `missing [qemu-guest-agent]`), or kernel arg (e.g., `missing [amdgpu.gttsize=40960]`) actually took effect on the running kernel, exiting `0` if clean and `1` on drift.
- **Trade-off**: Younger single-maintainer project compared to PostFinance-backed `topf`; `.env` variable expansion runs across the raw file including comments (`${...}` inside comments is expanded).

### 2.3 `cozystack/talm`

- **Architecture**: Helm-like Go-template engine (`Chart.yaml`, `templates/`, `values.yaml`, `nodes/<name>.yaml` modeline files) that queries bare-metal nodes via Talos API `lookup` functions to auto-discover heterogeneous disk and NIC topologies ([cozystack/talm](https://github.com/cozystack/talm), [Cozystack Talm docs](https://cozystack.io/docs/install/kubernetes/talm/)).
- **Talos 1.14 bare-metal lessons**: `talm`'s October 2026 releases (`v0.30`–`v0.32+`) surfaced two critical Talos `v1.14` storage failure modes that apply even if you do _not_ use `talm`: (1) `drbd_transport_tcp` must be loaded explicitly or DRBD volumes remain `Diskless` on Talos `1.14` (`#252`), and (2) ZFS pool export on shutdown hangs LINSTOR-on-ZFS nodes in `rebooting` unless disabled (`#251`) ([cozystack/talm releases](https://github.com/cozystack/talm/releases)).
- **Trade-off**: Strongest fit if you already run Cozystack or need Helm-style template logic across heterogeneous bare-metal hardware; heavier mental model than `topf` or `talstomize` for small homelab clusters.

### 2.4 `siderolabs/terraform-provider-talos` (`v0.12.0` / `v0.13.0-beta.1`)

- **Architecture**: Official Sidero Labs provider for OpenTofu/Terraform (`v0.12.0` released `2026-09-21`, `v0.13.0-beta.1` released `2026-12-04`) ([terraform-provider-talos CHANGELOG](https://github.com/siderolabs/terraform-provider-talos/blob/main/CHANGELOG.md), [OpenTofu Registry](https://search.opentofu.org/provider/siderolabs/talos/latest)).
- **Key 2026 detail**: `v0.13.0-beta.1` links Talos `v1.15.0-beta.1` (Go 1.27) and enforces Talos 1.15's Kubernetes `1.33`–`1.38` compatibility window—nodes reject configs pinned below `1.33`.
- **Trade-off**: Ideal when provisioning VM/bare-metal infrastructure (Proxmox, Hetzner, GCP, XCP-ng) and Talos configs in one dependency graph, but requires managing encrypted remote state (OpenTofu state encryption + R2/S3 backend) and offers weaker interactive day-2 drift diagnostics than `talstomize diff`.

---

## 3. Failure Modes & Migration Gotchas

1. **Silent schema rot on frozen `talhelper v3.1.17`**: Because `talhelper` stopped at `talos/pkg/machinery v1.14.0-alpha.2`, new Talos `1.14`/`1.15` typed documents (`UnattendedInstallConfig`, split `Kube*Config`) and post-quantum CA / CIS v2 fields cannot be validated natively.
2. **Mixed legacy `v1alpha1` + Talos 1.14 document collisions**: Declaring `machine.install.disk` in a legacy patch alongside an `UnattendedInstallConfig` document fails validation on Talos `1.14+`. Both `talstomize` and `topf` enforce clean separation, but migrating old `talconfig.yaml` inline patches requires auditing every `machine.network` and `machine.install` override.
3. **Applied config vs. running kernel drift**: Applying a new `installer.image` with extra extensions (`iscsi-tools`, `drbd`, `qemu-guest-agent`) or kernel args updates the machine config without rebooting or upgrading the running OS until `talosctl upgrade` completes. `talstomize diff` catches this automatically; `topf` and OpenTofu workflows need explicit post-apply upgrade checks.
4. **Sidero Omni license boundary**: Self-hosted Omni (BSL-1.1) is free for non-production/homelab evaluation, and SaaS starts at \$10/mo for 10 nodes ([enum.co Hetzner K8s guide](https://enum.co/guides/outgrowing-hetzner-kubernetes-options-comparison)), but production **Fleet** deployments require a commercial Omni license unless managed via FOSS GitOps (`topf`, `talstomize`, `talm`, or OpenTofu).
5. **Cross-platform / Wasm / Android implications**: All four FOSS orchestrators compile to static Go binaries for Linux/macOS/Windows (`amd64`/`arm64`) with no Wasm runtime requirement; they operate strictly as workstation/CI control-plane tools against Talos's gRPC API, which fits `mise` + Nix flake toolchains cleanly.

---

## 4. Relevance & Recommendations for `developing-today/code`, Fleet, and Homelab

- **Threadripper Homelab (non-production)**: Choose **`postfinance/topf`** (with `mise` tasks and SOPS, matching `onedr0p/cluster-template`) for full cluster lifecycle management (`class/gpu/`, `class/storage/`), or pair **`talstomize diff`** in CI to verify running schematics, extensions, and kernel args. If testing Talos `1.14+` with LINSTOR/DRBD/ZFS, carry over `talm`'s explicit `drbd_transport_tcp` module load and ZFS shutdown-export guard.
- **Fleet Production Control Plane**: Standardize on **`terraform-provider-talos` `v0.13+`** (OpenTofu with encrypted R2 state) where VM/bare-metal provisioning and Talos config belong in one graph, or **`postfinance/topf`** (MIT) for pure bare-metal GitOps without BSL-1.1 commercial licensing overhead—reserving **Sidero Omni** for edge fleets where outbound-only WireGuard `SideroLink` traversal through hostile NAT justifies the commercial/SaaS cost.
- **Launchpad / Nix CI**: Pin `topf` or `talstomize` via `mise.lock` / Nix flake and gate merges on static config validation (`talosctl validate --mode metal`) plus redacted secret diffs (`# topf:redact`).

---

## 5. Related Catalog Articles (Verified Siblings)

- [Sidero Omni 1.14–1.15.1: FIPS, etcd CA Rotation, Host Pools, and SideroLink PSK](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- [Talos 1.16-alpha & Omni 1.15.2 (Dec 2026): GHSA-f8w3, Image Pull Policy, UKI Disk GUIDs, and KVM Isolation](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [Talos Linux 1.15 Post-Quantum CA (P-384 / ML-DSA) and CIS v2 Refresh](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
- [Talos 1.14 Image Factory Lockdown and Omni Floor Runbook Starter](./talos-114-image-factory-lockdown-and-omni-floor-runbook-starter.md)
- [Cozystack 1.7–1.8: blockstor-go, LINSTOR, Talm, Talos 1.14 DRBD/ZFS Gotchas, and CNCF Incubation](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
- [Sidero Talos Director GA 2027, Talos Linux for AI, and Cupar Enterprise Linux](./sidero-talos-director-ga-2027-talos-linux-for-ai-cupar-enterprise-linux-and-yardi-10k-vm-migration-for-fleet-and-homelab-2026.md)
