# `cert-manager` v1.22 & `csi-driver-spiffe` vs. SPIRE on Talos Kubernetes for `fleet` & `launchpad`

- **Slug**: `cert-manager-v122-and-csi-driver-spiffe-vs-spire-on-talos-kubernetes-for-fleet-and-launchpad-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r2` (Promoted Deep Research)
- **Last Researched**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: `Refs #20785`
- **Primary Citations**:
  - [`cert-manager` `csi-driver-spiffe` Documentation](https://cert-manager.io/docs/usage/csi-driver-spiffe/)
  - [`cert-manager` `csi-driver` Documentation](https://cert-manager.io/docs/usage/csi-driver/)
  - [SPIFFE / SPIRE Helm Charts Hardened Overview](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/)
  - [SPIFFE / SPIRE Helm Charts Service Selection & Recommendations](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/service-selection/)
  - [SPIFFE Ecosystem Directory](https://spiffe.io/docs/latest/spiffe-about/ecosystem/)
- **Related Catalog Items**:
  - [`cert-manager` (`v1.18`–`v1.22.0`, 2025–Dec 2026) Deep Dive](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
  - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
  - [SPIFFE Federation & Nested SPIRE Homelab Starter](./spiffe-federation-and-nested-spire-homelab-starter.md)

## 1. Executive Summary & Decision Framing

Both **`cert-manager v1.22` + `csi-driver-spiffe`** and **SPIRE (`v1.15`–`v1.17.0` via `helm-charts-hardened`)** eliminate long-lived TLS private keys in Kubernetes `Secret`s (etcd) by issuing short-lived, auto-rotated SPIFFE X.509 SVIDs directly to pods on the node. However, they represent fundamentally different trust and operational boundaries on **Talos Linux**:

- **`cert-manager` + `csi-driver-spiffe`** extends an existing `cert-manager` deployment (already required for public ACME / Cloudflare DNS-01 / Gateway API TLS) with a lightweight CSI DaemonSet and an in-cluster Approver, binding pod identity strictly to Kubernetes ServiceAccount tokens (`spiffe://<trust-domain>/ns/<ns>/sa/<sa>`).
- **SPIRE** deploys a dedicated identity control plane (SPIRE Server, datastore, SPIRE Agent DaemonSet, SPIRE Controller Manager, SPIFFE CSI Driver, and SPIFFE OIDC Discovery Provider) capable of hardware node attestation (`tpm_devid`), kernel-level process attestation (`SO_PEERPIDFD`), JWT-SVID / experimental WIT-SVID issuance, Envoy SDS v3 streaming, and multi-cluster / bare-metal trust-domain federation.

## 2. Architecture, Issuance Mechanics & Protocol Differences

### 2.1 `cert-manager v1.22` + `csi-driver-spiffe`

Per the [`csi-driver-spiffe` documentation](https://cert-manager.io/docs/usage/csi-driver-spiffe/), the system splits into two components:

1. **CSI Driver DaemonSet (`spiffe.csi.cert-manager.io`)**:
   - Manages an in-memory `tmpfs` directory on each node so private keys **never leave the node's virtual memory** and are destroyed on pod termination.
   - Uses **Kubernetes CSI Token Requests** to receive the mounting pod's ServiceAccount token, derives the SPIFFE ID (`spiffe://<trust-domain>/ns/<namespace>/sa/<service-account>`), generates a local keypair, and creates a `cert-manager` `CertificateRequest` in the pod's namespace _impersonating the pod's ServiceAccount_.
   - Watches certificate expiry and rotates both key and certificate automatically; supports runtime issuer switching via `app.runtimeIssuanceConfigMap` (`issuer-name`, `issuer-kind`, `issuer-group`) and non-root container readability via `spiffe.csi.cert-manager.io/fs-group`.
   - For trust-bundle distribution, upstream explicitly recommends **`trust-manager`** rather than `csi-driver-spiffe`'s static `sourceCABundle` volume option.
2. **Approver Deployment**:
   - Evaluates only `CertificateRequest` resources annotated with `spiffe.csi.cert-manager.io/identity`.
   - Enforces five strict invariants: acceptable key usages (`Key Encipherment`, `Digital Signature`, `Client Auth`, `Server Auth`), exact enforced duration (**default 1 hour**), **zero SANs or identifiable attributes other than a single URI SAN**, URI SAN matching the requesting ServiceAccount's SPIFFE identity, and Trust Domain matching the startup configuration.

### 2.2 SPIRE (`helm-charts-hardened` + SPIRE `v1.15`–`v1.17.0`)

Per [SPIRE Helm Charts Hardened](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/) and the sibling [SPIFFE/SPIRE `r2` deep dive](./spiffe-spire-workload-identity-k8s-talos-2026.md):

- **Out-of-the-Box Topology**: Deploys `spire-server` and `spiffe-oidc-discovery-provider` in a Server namespace and `spire-agent` + `spiffe-csi-driver` in a System namespace, with `spire-controller-manager` reconciling Kubernetes CRDs into SPIRE registration entries and federation relationships ([Service Selection](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/service-selection/), [SPIFFE Ecosystem](https://spiffe.io/docs/latest/spiffe-about/ecosystem/)).
- **Two-Stage Attestation & Push API**: Rather than mounting static files via a Kubernetes `CertificateRequest`, `spiffe-csi-driver` bind-mounts the node's **SPIFFE Workload API Unix domain socket** into pods. Workloads (or Envoy sidecars via SDS v3) fetch X.509-SVIDs, JWT-SVIDs (`ES384` default in `v1.17.0`), and experimental WIT-SVIDs on demand while `spire-agent` verifies callers via kernel `SO_PEERPIDFD` (`v1.17.0`), cgroups, and OCI Sigstore referrers.
- **Cryptographic Agility**: Both stacks moved default ECDSA keys from P-256 to **P-384** in late 2026 (`cert-manager v1.22` `#9685`; SPIRE `v1.17.0`) and have active **ML-DSA** post-quantum support/roadmaps.

## 3. Comparative Matrix on Talos Linux

| Dimension                                 | `cert-manager v1.22` + `csi-driver-spiffe`                                                                                                                  | SPIRE Server + Agent (`helm-charts-hardened`)                                                                                                                            |
| :---------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Operational Footprint**                 | Minimal: reuses existing `cert-manager` + 1 CSI DaemonSet + 1 Approver Deployment                                                                           | Higher: `spire-server`, datastore, `spire-agent` DaemonSet, `spire-controller-manager`, `spiffe-csi-driver`, OIDC Discovery                                              |
| **Credential Delivery**                   | Ephemeral `tmpfs` files (`tls.crt`, `tls.key`) rotated on disk/RAM                                                                                          | Unix domain socket (Workload API / Envoy SDS v3) + optional `spiffe-helper` file writer                                                                                  |
| **SVID Types**                            | X.509-SVID only                                                                                                                                             | X.509-SVID, JWT-SVID (cloud IAM OIDC), experimental WIT-SVID                                                                                                             |
| **Public Ingress / ACME TLS**             | Native (Cloudflare DNS-01, Gateway API, ARI mass-revocation)                                                                                                | Not a public ACME issuer (`cert-manager` is still required at the edge)                                                                                                  |
| **Multi-Cluster & Bare-Metal Federation** | Limited to Kubernetes pods backed by `cert-manager` issuers                                                                                                 | Native SPIFFE bundle federation + nested SPIRE across bare-metal, VMs, and clusters                                                                                      |
| **Talos Linux Caveats**                   | Requires `rshared` mount propagation for `Bidirectional` CSI mounts; do not co-install generic `csi-driver` (`#668`); `fs-group` required for non-root pods | Requires Privileged/restricted-adjusted pod security for `spire-agent` + `spiffe-csi-driver` socket mount; supports `tpm_devid` hardware attestation on bare-metal Talos |

## 4. Security Threat Model & Operational Failure Modes

1. **RBAC / Approver Overlap Hazard in `csi-driver-spiffe` (High Severity)**: Because `csi-driver-spiffe` impersonates the mounting pod's ServiceAccount to create `CertificateRequest` objects, **every pod using `csi-driver-spiffe` must hold RBAC permission to `create` `CertificateRequest` resources** ([`csi-driver-spiffe` Security Considerations](https://cert-manager.io/docs/usage/csi-driver-spiffe/)). If a compromised pod has that permission AND another cluster approver (such as a permissive `approver-policy` `CertificateRequestPolicy` or the default `cert-manager` auto-approver) allows arbitrary issuers, the compromised pod can mint **publicly trusted ACME/Let's Encrypt certificates** for any domain the cluster controls. **Mitigation**: Disable `cert-manager`'s built-in default auto-approver, scope `approver-policy` explicitly away from `spiffe.csi.cert-manager.io` and away from pod ServiceAccounts, and restrict ACME issuers to dedicated controller ServiceAccounts.
2. **Pod Startup Blocking on Issuer Outage**: With `csi-driver-spiffe`, a pod remains `Pending` until its `CertificateRequest` is approved and signed; if the runtime `ConfigMap` (`app.runtimeIssuanceConfigMap`) is deleted with no fallback default issuer, **all new pod creation stalls** ([`csi-driver-spiffe` Runtime Configuration](https://cert-manager.io/docs/usage/csi-driver-spiffe/)).
3. **File-Reload vs. Socket-Streaming Rotation**: Applications consuming `csi-driver-spiffe`'s `/var/run/secrets/spiffe.io/tls.{crt,key}` must actively watch and hot-reload files before the 1-hour SVID expires, whereas SPIRE Workload API / Envoy SDS v3 pushes rotations over gRPC without file-watcher races.
4. **Co-Installing `csi-driver` vs. `csi-driver-spiffe`**: Generic [`csi-driver`](https://cert-manager.io/docs/usage/csi-driver/) writes keys to node disk (not `tmpfs`) and targets general DNS/IP SANs; avoid co-installing both on the same Talos node without isolating driver names and mount paths (`#668`).

## 5. Cross-Platform, WebAssembly & Android Implications

- **WebAssembly / Edge Workers (`id` / Cloudflare Workers)**: Neither CSI driver runs inside browser or Cloudflare Worker Wasm sandboxes. However, **SPIRE's OIDC Discovery Provider + JWT-SVIDs** can bridge Kubernetes/Talos workloads directly to Cloudflare Access, AWS IAM, or Wasm edge verifiers using standard JWKS validation—something X.509-only `csi-driver-spiffe` cannot do natively.
- **Android / Client Devices (`id` / Launchpad)**: Mobile clients do not participate in cluster SPIFFE trust domains directly; they terminate TLS at the `cert-manager`-managed Gateway API edge (Cloudflare DNS-01 + P-384 + ARI) and exchange user credentials (`id` passkeys/OIDC) rather than workload SVIDs.
- **Non-Kubernetes Linux/macOS Nodes**: SPIRE agents run natively on bare-metal Linux, XCP-ng/IncusOS VMs, and macOS builders, whereas `csi-driver-spiffe` is strictly Kubernetes-only.

## 6. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs)**:
  - `csi-driver-spiffe` runs a CSI DaemonSet (`tmpfs` keys) + Approver Deployment, uses CSI Token Requests to impersonate the pod's ServiceAccount when creating `CertificateRequest`s, enforces a 1-hour default duration and single URI SAN, supports `app.runtimeIssuanceConfigMap` and `spiffe.csi.cert-manager.io/fs-group`, and recommends `trust-manager` over `sourceCABundle` ([`csi-driver-spiffe`](https://cert-manager.io/docs/usage/csi-driver-spiffe/)).
  - `csi-driver-spiffe` docs explicitly warn that overlapping `approver-policy` rules can let a compromised pod mint ACME certificates ([`csi-driver-spiffe`](https://cert-manager.io/docs/usage/csi-driver-spiffe/)).
  - `helm-charts-hardened` deploys SPIRE Server, SPIRE Agent, SPIRE Controller Manager, SPIFFE CSI Driver, and SPIFFE OIDC Discovery Provider across Server and System namespaces ([SPIRE Helm Charts Hardened](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/), [Service Selection](https://spiffe.io/docs/latest/spire-helm-charts-hardened-about/service-selection/)).
- **Vendor / Maintainer Claims**:
  - `cert-manager` docs describe `csi-driver-spiffe` as delivering SPIFFE SVIDs with "minimal configuration" while SPIRE docs describe `helm-charts-hardened` as an "easy and supported way" to deploy a complete SPIRE stack; real operational effort on Talos depends on PodSecurity Admission, `rshared` mount config, and approver hardening.
- **Speculation / Open Engineering Hypotheses**:
  - Migrating an existing single-cluster `csi-driver-spiffe` deployment to SPIRE later should be non-breaking at the application TLS layer if workloads already validate standard SPIFFE URI SANs (`spiffe://<trust-domain>/ns/<ns>/sa/<sa>`) and trust bundles are distributed via `trust-manager` / `ClusterTrustBundle`, though file-reloading apps will need either `spiffe-helper` or native Workload API clients.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (AuthN/AuthZ & SpiceDB/CockroachDB Backends)**: `id` services running inside a single Talos cluster can adopt `csi-driver-spiffe` immediately for mTLS between `id` API pods, SpiceDB, and CockroachDB, provided `id` implements file-watch TLS hot-reload for 1-hour SVID rotation and `cert-manager` default auto-approval is disabled.
- **Roc (Build & Arcade Execution Sandboxes)**: Ephemeral Roc build or game-server pods should never receive broad `CertificateRequest` RBAC without strict `csi-driver-spiffe` Approver isolation; keep untrusted Roc runner pods off `csi-driver-spiffe` unless explicitly isolated from ACME issuers.
- **Launchpad (Single-Cluster Edge & App Hosting)**: **Standardize on `cert-manager v1.22` + `csi-driver-spiffe` + `trust-manager`** on single-cluster Talos deployments—reusing one control plane for public Cloudflare DNS-01 / Gateway API TLS and internal pod mTLS.
- **Super (Multi-Service Core Platform)**: Use `app.runtimeIssuanceConfigMap` for zero-downtime intermediate CA rotation across Super services, and pin ECDSA P-384 across internal issuers to match `cert-manager v1.22` defaults.
- **Fleet (Multi-Cluster & Hybrid Bare-Metal Homelab + Cloud)**: Keep `cert-manager v1.22` at every cluster's public ingress boundary, and **graduate workload identity to federated SPIRE** (`helm-charts-hardened` + `tpm_devid` on bare-metal Threadripper Talos nodes + `/spiffe/bundle` OIDC federation) as soon as Fleet spans multiple Kubernetes clusters or non-Kubernetes XCP-ng/IncusOS hosts.
