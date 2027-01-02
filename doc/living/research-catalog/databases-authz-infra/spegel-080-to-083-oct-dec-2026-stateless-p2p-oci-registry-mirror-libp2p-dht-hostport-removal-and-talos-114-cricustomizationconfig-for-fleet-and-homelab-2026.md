# Spegel v0.8.0–v0.8.3 (Oct–Dec 2026): Stateless Cluster-Local P2P OCI Registry Mirror, libp2p Kademlia DHT, Host-Port Removal & Talos Linux `v1.14+` `CRICustomizationConfig` vs. Dragonfly, Harbor, Zot & GKE Image Streaming for `fleet` & Homelab

- **Status**: Living research catalog entry (Lane 4 — Databases, AuthZ & Infra, Batch `b246`)
- **Last verified**: 2027-01-02
- **Tracking issue**: `Refs #20785`
- **Primary references**: [`spegel-org/spegel` Releases (`v0.8.3`, Dec 8, 2026)](https://github.com/spegel-org/spegel/releases), [Spegel Docs](https://spegel.dev/docs/releases/), [Sidero Talos Linux Spegel Guide](https://docs.siderolabs.com/kubernetes-guides/advanced-guides/spegel), [CoreWeave CKS Spegel Deployment & Tuning Guide](https://docs.coreweave.com/products/cks/tutorials/deploy-spegel-mirror), [`k3s-io/k3s` Discussion #13844](https://github.com/k3s-io/k3s/discussions/13844)
- **Related catalog entries**:
  - [containerd 2.3 LTS & 2.4 (Dec 2026): CVEs, 1.7/2.0 EOL Cliff & Talos `fleet` Hardening](./containerd-23-lts-and-24-dec-2026-cve-2026-156993-156994-154489-floor-17-20-eol-cliff-proc-interrupts-masking-and-talos-fleet-hardening-2026.md)
  - [DirtyWrap (`CVE-2026-145930`) & Talos 1.15.0 GA Hardening](./dirtywrap-cve-2026-145930-linux-ktls-container-escape-and-talos-115-0-ga-hardening-2026.md)
  - [Cozystack 1.7–1.8: `blockstor-go`, LINSTOR, `talm` & Talos 1.14 Gotchas](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [Cilium 1.18–1.20 & Tetragon 1.8: eBPF Gateway API, Multi-Pool IPAM & Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
  - [GCP GKE 1.35–1.38 Autopilot, Image Streaming & Pricing vs. Talos Linux](./gcp-gke-135-to-138-autopilot-custom-computeclasses-dataplane-v2-image-streaming-and-pricing-2025-2026-vs-talos-linux-and-cloud-run-for-fleet-and-homelab-2026.md)
  - [Argo CD 3.6.7/3.7.0-rc1 vs. Flux 2.10 & GitOps for Talos `fleet`](./argo-cd-367-370-rc1-vs-flux-210-2025-2026-dec-2026-repo-server-cves-helm-433-ghsa-93vf-7wpc-3qjq-v1-api-stability-and-gitops-for-talos-fleet-2026.md)

## Executive Summary

**Spegel** ([`spegel-org/spegel`](https://github.com/spegel-org/spegel/releases)) is a stateless, cluster-local peer-to-peer (P2P) OCI registry mirror for Kubernetes that lets nodes share already-pulled `containerd` image layers over a cluster-internal **libp2p Kademlia DHT** with zero persistent storage. Instead of running a stateful pull-through cache (Harbor, Zot, or registry v2) backed by block/object storage, each node runs a lightweight Spegel DaemonSet pod (`~12–13 MB` Go binary) that serves blobs directly out of `containerd`'s existing content store.

In late 2026 (`v0.8.0` on Oct 16, 2026 through **`v0.8.3`** on Dec 8, 2026), Spegel crossed an important architectural threshold for **Talos Linux** and **`fleet`** Kubernetes clusters:

1. **Host-port removal (`v0.8.0`, `#1313`)**: Dropped `hostPort` binding in favor of Kubernetes node-local service routing (`preferSameNode` / `internalTrafficPolicy`), simplifying Cilium / strict-network-policy deployments (with `#1374` allowing opt-out of `internalTrafficPolicy` for older clusters) and adding an optional `NetworkPolicy` for the libp2p router (`#1449`).
2. **First-class Talos `v1.14+` configuration**: Official Sidero documentation ([Talos Spegel Guide](https://docs.siderolabs.com/kubernetes-guides/advanced-guides/spegel)) documents the mandatory `discard_unpacked_layers = false` `containerd` setting via Talos `v1.14+`'s declarative `CRICustomizationConfig` document (replacing legacy `/etc/cri/conf.d/20-customization.part` file patches), reconcilable natively via `talosctl` or Sidero Omni templates.
3. **Clear operational boundaries**: Spegel is ideal for eliminating redundant WAN pulls, Docker Hub/GHCR rate limits, and external-registry outage blast radius on multi-node Talos homelab and `fleet` clusters—**provided** operators account for its **silent upstream fallback** (which hides misconfigurations), **disk growth** from retaining unpacked layers, and **single-maintainer governance risk** (`k3s-io/k3s#13844`).

## Release Evolution (`v0.8.0` → `v0.8.3`, Oct–Dec 2026)

Spegel publishes standalone `amd64` (`13.4 MB`), `arm64` (`12.2 MB`), and `arm` (`12.7 MB`) Linux binaries, GHCR container images, and OCI Helm charts (`oci://ghcr.io/spegel-org/helm-charts/spegel`, [Artifact Hub](https://artifacthub.io/packages/helm/spegel/spegel)). Note that Spegel explicitly marks pre-`v1.0.0` releases as potentially breaking ([`spegel.dev/docs/releases/`](https://spegel.dev/docs/releases/)).

| Release      | Date         | Notable Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------ | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.8.0`** | Oct 16, 2026 | Removed `hostPort` in favor of `preferSameNode` service routing (`#1313`); added `containerd` connection option (`#1403`) & automatic `containerd` content-path discovery (`#1402`); added optional libp2p router `NetworkPolicy` (`#1449`); extended HTTP bootstrapper to accept external URLs (`#1250`); allowed `extraInitContainers` even when `containerdMirrorAdd=false` (`#1401`); reverted temporary K8s 1.33 compatibility workaround (`#1508`); removed bundled Grafana dashboard (`#1512`) |
| **`v0.8.1`** | Oct 28, 2026 | Fixed HTTP response double-wrapping (`#1581`); removed conflicting existing host mirror entries when prepending (`#1586`)                                                                                                                                                                                                                                                                                                                                                                             |
| **`v0.8.2`** | Nov 25, 2026 | Maintenance & stability fixes on `release/v0.8.x`                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **`v0.8.3`** | Dec 8, 2026  | Latest `0.8.x` patch release with signed checksums & multi-arch Linux artifacts                                                                                                                                                                                                                                                                                                                                                                                                                       |

## Architecture & Talos Linux Integration

### 1. How Spegel Works Inside `containerd`

- **DaemonSet + local mirror**: Spegel runs one pod per node and configures `containerd`'s `certs.d` mirror directory (`config_path = "/etc/containerd/certs.d"`).
- **Kademlia DHT advertisement**: Each node inspects `containerd`'s local content store and periodically advertises cached OCI digests/layers into the cluster-local libp2p Kademlia DHT.
- **Fast local intercept (`mirrorResolveTimeout`, default `20ms`)**: When `containerd` pulls an image, it queries the local Spegel endpoint first. If a peer holds the requested layer and responds within `mirrorResolveTimeout` (tunable, e.g., `50ms` on higher-latency WAN/multi-rack clusters), layers stream peer-to-peer over the cluster LAN.
- **Stateless fallback**: If no peer has the layer or Spegel is unreachable, `containerd` falls back seamlessly to the upstream registry (`docker.io`, `ghcr.io`, `quay.io`, etc.).

### 2. Mandatory Talos Linux `v1.14+` MachineConfig Patch

By default, Talos Linux sets `discard_unpacked_layers = true` in `containerd` to conserve ephemeral node disk space. With that default, Spegel has **zero local blobs to serve**. Sidero's official guide specifies disabling layer discarding via `CRICustomizationConfig` on Talos `v1.14+`:

```yaml
apiVersion: v1alpha1
kind: CRICustomizationConfig
name: spegel
content: |
  [plugins."io.containerd.cri.v1.images"]
    discard_unpacked_layers = false
```

For Talos `< v1.14`, the equivalent patch writes `/etc/cri/conf.d/20-customization.part` under `machine.files`. Applying the patch requires a rolling `talosctl reboot` (or Sidero Omni cluster-template reconciliation) so `containerd` reloads the setting before installing the Helm chart.

## Comparison Against OCI Caching & Distribution Alternatives

| Dimension                   | Spegel (`v0.8.3`)                                   | Harbor / Zot (Pull-Through Cache)                 | CNCF Dragonfly / Kraken                      | GKE Image Streaming                                 |
| --------------------------- | --------------------------------------------------- | ------------------------------------------------- | -------------------------------------------- | --------------------------------------------------- |
| **State & Storage**         | Stateless (reuses node `containerd` store)          | Stateful (needs PVC/LINSTOR or R2/S3 backend)     | Stateful schedulers/seed peers + local cache | Managed GCP Artifact Registry service               |
| **Operational footprint**   | Single DaemonSet (`~12–13 MB` binary; K3s default)  | Heavy (Harbor) or lightweight single binary (Zot) | Heavy multi-component control plane          | Zero ops on GKE; GCP-only                           |
| **Cold-cluster behavior**   | First pull hits upstream; subsequent nodes pull P2P | Persists across full cluster node wipes           | Seed peers can pre-warm                      | Lazy-streams chunks directly from Artifact Registry |
| **Private auth & scanning** | Mirrors `containerd` pulls (no CVE scanning/UI)     | Full RBAC, Cosign/Notary, Trivy scanning          | Enterprise P2P + auth plugins                | IAM-integrated Artifact Registry                    |
| **Governance / Maturity**   | Pre-1.0; single primary maintainer (`k3s#13844`)    | CNCF Graduated (Harbor) / CNCF Sandbox (Zot)      | CNCF Graduated (Dragonfly)                   | Google-managed SLA                                  |

## Failure Modes, Operational Risks & Verification Traps

1. **Silent fallback masks broken deployments**: Because `containerd` silently falls back to upstream registries when Spegel times out (`20ms`) or `discard_unpacked_layers` is still `true`, an entirely non-functional Spegel DaemonSet will **never fail a pod start** ([CoreWeave CKS guide](https://docs.coreweave.com/products/cks/tutorials/deploy-spegel-mirror)). Operators must actively verify P2P hits via the Spegel debug endpoint (`kubectl -n spegel port-forward <pod> 9090`) or `github.com/spegel-org/benchmark` (`generate` / `measure` / `suite` / `analyze` across `>= 3` nodes).
2. **Ephemeral disk pressure on Talos nodes**: Retaining unpacked layers (`discard_unpacked_layers = false`) increases `/var/lib/containerd` disk usage on every node; pair Spegel with explicit `kubelet` image garbage-collection thresholds (`imageGCHighThresholdPercent` / `imageGCLowThresholdPercent`).
3. **Cilium / `NetworkPolicy` blocking libp2p**: With `v0.8.0` removing `hostPort` and relying on node-local Service routing + optional libp2p `NetworkPolicy` (`#1449`), strict Cilium default-deny policies must explicitly allow the libp2p router port and local mirror service traffic.
4. **QoS interaction on mixed/Slurm GPU nodes**: Upstream Helm defaults set `requests == limits` (`Guaranteed` QoS); on specialized GPU/Slurm nodes (e.g., CoreWeave SUNK), switching to `Burstable` QoS (`requests.memory=128Mi`, `limits.memory=256Mi`) prevents thread-counter interference.
5. **Single-maintainer bus factor**: Highlighted in [`k3s-io/k3s#13844`](https://github.com/k3s-io/k3s/discussions/13844) (Mar 2026), Spegel's OSS velocity relies heavily on one maintainer (`@phillebaba`) who also works on an enterprise Spegel offering; pin exact Helm chart & image digests in GitOps (`Flux` / `Argo CD`) and avoid assuming API stability before `v1.0.0`.

## Actionable Recommendations for `developing-today/code`

- **Talos Linux `fleet` & homelab clusters (`>= 3` nodes)**: Roll out Talos `v1.14+` `CRICustomizationConfig` (`discard_unpacked_layers = false`) via Omni/GitOps and deploy **Spegel `v0.8.3`** pinned by digest via Flux/Argo CD with `NetworkPolicy` enabled for Cilium. Keep upstream registry fallbacks intact so Spegel is strictly a zero-SPOF accelerator.
- **Pair with a lightweight Zot or Cloudflare R2 mirror only if cold-start persistence is required**: Spegel cannot survive a simultaneous full-cluster node wipe; if homelab reboots need zero-WAN cold-boot pulls, place a small Zot pull-through cache (backed by LINSTOR or Cloudflare R2) upstream of Spegel.
- **Add a post-deploy P2P hit-rate smoke check**: Never treat `DaemonSet Ready` as proof that P2P mirroring is working; run `spegel-org/benchmark` or scrape Spegel's mirror-hit metrics after any Talos or `containerd` upgrade.

## Primary Sources

- [`spegel-org/spegel` GitHub Releases (`v0.8.0`–`v0.8.3`, Oct–Dec 2026)](https://github.com/spegel-org/spegel/releases)
- [Spegel Official Releases & SemVer Policy](https://spegel.dev/docs/releases/)
- [Spegel Artifact Hub Helm Chart (`0.8.3`, Dec 8, 2026)](https://artifacthub.io/packages/helm/spegel/spegel)
- [Sidero Labs — Run Spegel Image Mirroring on Talos (`CRICustomizationConfig` for Talos `v1.14+`)](https://docs.siderolabs.com/kubernetes-guides/advanced-guides/spegel)
- [CoreWeave Docs — Deploy Spegel P2P Registry Mirror on CKS (`mirrorResolveTimeout`, silent fallback & `spegel-org/benchmark`)](https://docs.coreweave.com/products/cks/tutorials/deploy-spegel-mirror)
- [`k3s-io/k3s` Discussion #13844 — Spegel Single-Maintainer Governance & Alternatives](https://github.com/k3s-io/k3s/discussions/13844)
- [OneUptime (Mar 2026) — Configuring Container Image Registries in Talos Linux](https://oneuptime.com/blog/post/2026-03-03-configure-container-image-registries-in-talos-linux/view)
