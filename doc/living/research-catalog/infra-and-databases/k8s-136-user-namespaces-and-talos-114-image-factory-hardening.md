---
slug: k8s-136-user-namespaces-and-talos-114-image-factory-hardening
title: "Hardening Fleet & Homelab Clusters with Kubernetes 1.36 User Namespaces GA, CEL MutatingAdmissionPolicy & Talos 1.14 Image Factory"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md
---

# Hardening `Fleet` & Homelab Clusters with `Kubernetes 1.36` User Namespaces GA, CEL `MutatingAdmissionPolicy` & `Talos 1.14` Image Factory

- **Status**: `r2` (promoted from `r1` starter draft on `2026-12-27`)
- **Tracking**: `Refs #20785`
- **Related**:
  - [Talos Linux `1.14`–`1.15` Hypervisor & Kubernetes `1.36` DRA / User Namespaces GA](talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md)

## Executive Summary

**Kubernetes `v1.36` (Haru, April 22, 2026)** and **Talos Linux `v1.14`** close three long-standing operational and security gaps for lean homelab and `Fleet` Kubernetes clusters without adding external webhook daemons or heavy microVM sandboxes:

1. **Pod User Namespaces (`spec.hostUsers: false`) GA**: Enabled by default in `v1.36`. The kubelet allocates non-overlapping host UID/GID ranges per pod so a process running as UID `0` (root) inside a container maps to an unprivileged UID on the host—blocking host-root container escapes without gVisor or Kata overhead.
2. **CEL `MutatingAdmissionPolicy` GA (`admissionregistration.k8s.io/v1`)**: Evaluates declarative CEL mutations directly inside `kube-apiserver` (`ApplyConfiguration` or `JSONPatch`). Untrusted agent namespaces can now default `spec.hostUsers: false` cleanly in GitOps YAML with **zero webhook servers, zero webhook TLS certificates, and zero cascading admission outages**.
3. **Talos `v1.14` Content-Addressable Image Factory & Annual `talosconfig` Rotation**: `factory.talos.dev` turns declarative extension schematics into immutable content-addressable SHA-256 schematic IDs (`factory.talos.dev/metal-installer/<schematic_id>:v1.14.x`) with signed source verification. While Talos auto-rotates all server-side certificates (etcd, Kubernetes, Talos API), client **`talosconfig` and downloaded `kubeconfig` certificates expire after 1 year** and require automated monitoring and proactive `talosctl config new` rotation.

## Architecture, Policy Mechanics & State Model

### Defaulting `hostUsers: false` via `MutatingAdmissionPolicy` (Closing `r1` Question 1)

In Kubernetes `v1.36`, `MutatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`) pairs with `MutatingAdmissionPolicyBinding` to mutate pods in-process during `CREATE` before scheduling. Because `ApplyConfiguration` builds a declarative diff via `Object{...}` while `matchConditions` guards against overwriting pods that already explicitly set `hostUsers`, untrusted agent pods can be isolated automatically:

```yaml
apiVersion: admissionregistration.k8s.io/v1
kind: MutatingAdmissionPolicy
metadata:
  name: default-agent-user-namespaces
spec:
  matchConstraints:
    resourceRules:
      - apiGroups: [""]
        apiVersions: ["v1"]
        operations: ["CREATE"]
        resources: ["pods"]
  matchConditions:
    - name: host-users-unset
      expression: "!has(object.spec.hostUsers)"
  reinvocationPolicy: IfNeeded
  mutations:
    - patchType: ApplyConfiguration
      applyConfiguration:
        expression: >
          Object{
            spec: Object.spec{
              hostUsers: false
            }
          }
---
apiVersion: admissionregistration.k8s.io/v1
kind: MutatingAdmissionPolicyBinding
metadata:
  name: default-agent-user-namespaces-binding
spec:
  policyName: default-agent-user-namespaces
  matchResources:
    namespaceSelector:
      matchLabels:
        fleet.developing.today/isolation: untrusted-agent
```

Pairing this with a `ValidatingAdmissionPolicy` (GA since `v1.30`) that **rejects** `object.spec.hostUsers == true` in `untrusted-agent` namespaces prevents workloads from explicitly opting out of user-namespace isolation. Note that per AWS/Kubernetes `v1.36` guidance, `ApplyConfiguration` cannot mutate atomic structs, maps, or arrays; use `patchType: JSONPatch` if a policy must rewrite atomic list/map fields.

### Companion `Kubernetes v1.36` Security & Storage Upgrades

- **Fine-Grained Kubelet API Authorization (`KubeletFineGrainedAuthz` GA)**: Locked on by default; nodes can only read secrets bound to pods scheduled on that node, and kubelet endpoints (`/metrics`, `/healthz`, `/pods`, node logs) are individually RBAC-scopable.
- **OCI `VolumeSource` GA**: Mount standalone OCI artifacts (model weights, agent tools, read-only bundles) directly as volumes without bloating base images or init containers.
- **SELinux Volume Mount Contexts (`mount -o context=XYZ`) GA**: Eliminates recursive file-by-file relabeling delays on large volumes.
- **`gitRepo` Volume Permanently Disabled**: Removed permanently in `v1.36` (cannot be re-enabled).

### Talos `v1.14` Image Factory Schematic Pinning & PKI Lifecycle (Closing `r1` Question 2)

| Control Surface                                    | Mechanism in Talos `v1.14`                                                                                                                                                   | GitOps / Hardening Practice                                                                                                                                                                                                |
| :------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **OS Extension Pinning**                           | `POST https://factory.talos.dev/schematics` returns a content-addressable SHA-256 schematic ID (vanilla: `376567988ad370138ad8b2698212367b8edcb69b5fd68c80be1f2ec7d603b4ba`) | Commit `schematic.yaml` + derived ID in Git; reference `factory.talos.dev/metal-installer/<id>:v1.14.x`; audit live nodes via `talosctl get extensions`                                                                    |
| **Supply-Chain Signatures**                        | Image Factory verifies signatures of imager, extension catalogs, installer, and system extension images                                                                      | Self-host Image Factory on-prem (private schematic/cache OCI registries + public read-only installer registry + ECDSA P-256 signing key) for air-gapped or zero-external-dep upgrades                                      |
| **Server-Side PKI**                                | Talos automatically monitors and rotates etcd, Kubernetes, and Talos API server certs                                                                                        | Inspect via `talosctl get KubernetesDynamicCerts -o yaml` and back up `secrets.yaml` securely offline                                                                                                                      |
| **Client-Side PKI (`talosconfig` / `kubeconfig`)** | Valid for **1 year**; **not** auto-rotated on operator laptops or CI runners                                                                                                 | Renew before expiry via `talosctl -n <CP> config new <out> --roles os:admin --crt-ttl 8760h` (or short-lived `--roles os:reader --crt-ttl 24h` for CI) + 30-day expiry alert (`x509_cert_not_after - time() < 86400 * 30`) |

## Trade-Offs, Failure Modes & Operational Gotchas

### Failure Modes

1. **Kernel / Runtime Prerequisites for `hostUsers: false`**: Even though Pod User Namespaces are GA in `v1.36`, the underlying node kernel (idmapped mounts) and container runtime (`containerd`/`CRI-O`) must support user namespaces; Talos `v1.14` ships modern kernels, but third-party CSI drivers or host-path volumes without idmapped-mount support can fail pod startup when `hostUsers: false` is enforced. Always roll out via a labeled namespace (`fleet.developing.today/isolation: untrusted-agent`) before cluster-wide defaults.
2. **Installer Schematic Truncation Gotcha**: Per Talos `v1.14` Image Factory docs, **installer and initramfs images only honor `systemExtensions`**—extra kernel boot arguments and `META` partitions defined in `schematic.yaml` are ignored by installer upgrades and require ISO/UKI/disk-image or machine-config `extraKernelArgs` handling.
3. **Expired `talosconfig` Lockout**: If the last `os:admin` `talosconfig` expires after 1 year without rotation, `talosctl config new` against a control-plane node will fail auth; operators must fall back to regenerating client certs from the offline `secrets.yaml` bundle.
4. **CEL `ApplyConfiguration` Atomic Field Rejections**: Attempting to mutate atomic arrays/maps with `ApplyConfiguration` fails admission policy evaluation; switch those specific mutations to `JSONPatch`.

### Performance & Overhead Characteristics

- **Near-Zero Runtime Overhead for User Namespaces**: Because Linux user namespaces map UID/GID ranges in the kernel without hypervisor virtualization (unlike Kata) or syscall interception (unlike gVisor), CPU and I/O throughput match standard containers while isolating host root and cross-pod UIDs.
- **In-Process CEL Admission Latency**: Eliminating HTTPS webhook round-trips removes network jitter and webhook TLS failure modes from pod creation paths.

## Cross-Platform, Wasm & Android Implications

- **Server / Bare-Metal Linux (`amd64` / `arm64`)**: Applies directly to Talos Linux bare-metal and VM nodes (including Threadripper homelab nodes and ARM64 edge nodes; Image Factory generates both `amd64` and `arm64` models from the same schematic ID).
- **Wasm & Android**: No direct client runtime footprint; however, hardening `Fleet`'s agent execution pods (`hostUsers: false` + `KubeletFineGrainedAuthz`) directly secures the backend build runners, Nix caches, and preview environments serving `id`, `Roc`, and `Launchpad`.

## Epistemic Boundaries

- **Verified Facts**:
  - Kubernetes `v1.36` (released April 22, 2026) graduated Pod User Namespaces (`hostUsers: false`), CEL `MutatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`), Fine-Grained Kubelet API Authorization (`KubeletFineGrainedAuthz`), OCI `VolumeSource`, and SELinux mount-context labeling to GA, and permanently disabled `gitRepo` volumes.
  - Talos `v1.14` Image Factory documentation confirms content-addressable schematic IDs (vanilla `376567988ad370138ad8b2698212367b8edcb69b5fd68c80be1f2ec7d603b4ba`), signature verification across imager/extensions/installer images, `talosctl get extensions` inspection, installer/initramfs ignoring kernel args and `META`, and on-prem self-hosting requirements (3 OCI registries + ECDSA P-256 signing key).
  - Talos `v1.14` PKI documentation confirms automatic server-side cert rotation alongside 1-year validity for `talosconfig` and `kubeconfig`, renewable via `talosctl -n <CP> config new <file> --roles <role> --crt-ttl <ttl>`.
- **Vendor & Author Claims**:
  - "Dramatically faster" pod startup from SELinux `mount -o context=XYZ` and operational overhead reductions from replacing mutating webhooks with CEL policies are reported in release blogs without controlled homelab microbenchmarks.
- **Speculation & Open Questions**:
  - Exact compatibility of every CSI driver used in `Fleet` (e.g., Blockstor/LINSTOR or ZFS-localpv) with idmapped mounts under `hostUsers: false` must be verified in a staging namespace before defaulting it for stateful pods.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Homelab & Cluster Hardening)**: Enable `default-agent-user-namespaces` (`MutatingAdmissionPolicy`) + a companion `ValidatingAdmissionPolicy` on all untrusted AI-agent and CI namespaces immediately upon upgrading to Kubernetes `v1.36`. Commit every node group's `schematic.yaml` and derived Image Factory SHA-256 ID in Git so upgrades are 100% reproducible.
- **`Super` (Certificate & Drift Observability)**: Track `talosconfig` / `kubeconfig` expiry in `Super` with a 30-day alert (`x509_cert_not_after - time() < 86400 * 30`), issue short-lived `--roles os:reader --crt-ttl 24h` credentials for automated read-only audits, and verify live node schematic IDs against Git via `talosctl get extensions`.
- **`id`, `Roc` & `Launchpad` (Build & Artifact Distribution)**: Use `v1.36` **OCI `VolumeSource` GA** to mount immutable ROC Arcade cartridge packs, Nix toolchains, or AI model weights into pods without rebuilding application container images, while running untrusted cartridge/code builds inside `hostUsers: false` pods.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.36` Release (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
- [AWS Builder — Kubernetes `1.36` User Namespaces & CEL `MutatingAdmissionPolicy` Guide (Jun 14, 2026)](https://builder.aws.com/content/3F7xMMfym9HPoYxY8aYz7dMkY2w/amazon-eks-and-amazon-eks-distro-now-support-kubernetes-136)
- [CloudRaft — Kubernetes `v1.36` (Haru) Stable Features & Upgrade Guide (Apr 22, 2026)](https://www.cloudraft.io/blog/kubernetes-v1-36-haru-features-upgrade-guide)
- [Talos `v1.14` Docs — Image Factory & Content-Addressable Schematics](https://docs.siderolabs.com/talos/v1.14/learn-more/image-factory)
- [Talos `v1.14` Docs — PKI & Certificate Lifetimes (`talosconfig` Rotation)](https://docs.siderolabs.com/talos/v1.14/security/cert-management)
- [OneUptime — Configuring Certificate Rotation Policies & Alerts in Talos Linux (Mar 3, 2026)](https://oneuptime.com/blog/post/2026-03-03-configure-certificate-rotation-policies-in-talos-linux/view)
