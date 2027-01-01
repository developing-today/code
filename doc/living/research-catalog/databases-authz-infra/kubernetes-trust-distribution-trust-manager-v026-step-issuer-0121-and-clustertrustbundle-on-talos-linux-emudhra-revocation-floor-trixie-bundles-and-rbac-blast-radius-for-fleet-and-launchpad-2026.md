# Kubernetes Trust Distribution & Private CA Bridging (`trust-manager v0.21`–`v0.26.0`, `step-issuer 0.12.1` & `ClusterTrustBundle`) on Talos Linux: eMudhra Revocation Floor, Trixie Bundles & RBAC Blast Radius for `fleet` and `Launchpad`

- **Catalog lane**: Databases, AuthZ & Infra (Lane 4)
- **Batch**: `research-library-lane4-b206-v1`
- **Status**: `r2` deep-dive reference (verified against `cert-manager/trust-manager` `v0.21.0`–`v0.26.0` CyberArk/cert-manager release notes, `smallstep/step-issuer` `0.12.1` / chart `1.12.1` Dec 2026, and Kubernetes `1.33`–`1.34` `ClusterTrustBundle` docs as of December 2026)
- **Scope**: **`cert-manager/trust-manager` (`v0.21` → `v0.26.0`, Oct 2026)**, **`smallstep/step-issuer` (`0.12.1` / chart `1.12.1`, Dec 2026)**, and Kubernetes **`ClusterTrustBundle`** (`certificates.k8s.io`, Beta in K8s `1.33+`) — completing the private-CA-to-workload trust chain alongside [`cert-manager v1.18`–`v1.22` & `csi-driver-spiffe`](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md), [OpenBao `2.4`–`2.7.3`](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md), and [Keyfactor EJBCA `9.3`–`9.9`](./keyfactor-ejbca-93-to-99-and-community-96-2025-2026-composite-ml-dsa-chimera-pqc-certificates-wildfly-39-and-vs-openbao-cert-manager-step-ca-for-fleet-and-talos-2026.md) for **`fleet`**, **Talos Linux**, and **`Launchpad`**.

---

## 1. Executive Summary & Architectural Verdict

Issuing private certificates with `cert-manager` + `step-ca` or OpenBao PKI solves only half the problem on immutable **Talos Linux** clusters: every pod, sidecar, and internal HTTP/gRPC client also needs an automatically rotated, tamper-validated **root trust bundle** (combining public CAs + internal private CA roots) without baking certs into container images.

Across 2025–2026, three components define the production Kubernetes trust-distribution stack:

1. **`cert-manager/trust-manager` (`>= v0.26.0`, Oct 27, 2026 — MANDATORY FLOOR)**: Upgraded default trust packages from Debian Bookworm to **Debian Trixie (`trust-pkg-debian-trixie`, `v0.23.0`)**, dropped EOL Debian Bullseye (`v0.25.0`), added `.filterNonCACerts.enabled` (`v0.21.0`), and in **`v0.26.0`** shipped the critical trust-package update removing compromised **eMudhra intermediate CAs** for clusters using `useDefaultCAs: true` ([CyberArk Trust Manager Releases](https://docs.cyberark.com/mis-saas/vaas/k8s-components/c-tm-releases/); [`cert-manager/openshift-routes` eMudhra Advisory, Oct 26, 2026](https://github.com/cert-manager/openshift-routes/releases)).
2. **`smallstep/step-issuer` (`0.12.1` / Helm chart `1.12.1`, Dec 15, 2026)**: External `cert-manager` controller (`certmanager.step.sm`) bridging `CertificateRequest` resources to `step-ca >= 0.30.0` via `StepIssuer` and `StepClusterIssuer` ([Artifact Hub `step-issuer 1.12.1`](https://artifacthub.io/packages/helm/smallstep/step-issuer)).
3. **Kubernetes `ClusterTrustBundle` (`certificates.k8s.io`, Beta in K8s `1.33+`)**: Native cluster-scoped X.509 trust anchor object mountable via `clusterTrustBundle` projected volumes (still feature-gated / disabled by default in `1.34`, with `trust-manager` target support tracked in `#591`) ([Kubernetes `1.34` CSR/CTB Docs](https://v1-34.docs.kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/); [`trust-manager#591`](https://github.com/cert-manager/trust-manager/issues/591)).

For **`fleet`**, **Talos Linux**, and **`Launchpad`**:

- **Pin `trust-manager >= v0.26.0`** (with `trust-pkg-debian-trixie` and `filterNonCACerts.enabled: true`) and **sync public/private roots to ConfigMap targets—NOT Secrets** (unless Java/PKCS#12 strictly requires a Secret, in which case restrict via explicit `authorizedSecrets` to avoid granting `trust-manager` cluster-wide Secret read access).
- **Use `step-issuer 0.12.1` (`StepClusterIssuer`)** to connect `cert-manager v1.22` to `step-ca >= 0.30.0` for private homelab/Talos TLS, and **never use Helm-generated 10-year webhook certs** for `trust-manager` (always let `cert-manager` issue its webhook cert).

---

## 2. Operational Gotchas & Security Failure Modes (2026)

- **eMudhra Compromise (`v0.26.0` Patch Floor)**: Any cluster running `trust-manager < v0.26.0` with `useDefaultCAs: true` continues trusting compromised eMudhra intermediate CAs until upgraded ([CyberArk Trust Manager Releases](https://docs.cyberark.com/mis-saas/vaas/k8s-components/c-tm-releases/)).
- **`trust-manager` Secret-Target RBAC Blast Radius**: Setting `secretTargets.enabled: true` grants `trust-manager` read access to Secrets across the cluster; always keep `secretTargets.enabled: false` (default) for PEM ConfigMap bundles, or tightly scope `secretTargets.authorizedSecrets` ([Artifact Hub `trust-manager`](https://artifacthub.io/packages/helm/cert-manager/trust-manager/0.20.0)).
- **`step-issuer` Helm Naming & Ingress Annotation Trap**: When `stepClusterIssuer.create: true` is set in the `smallstep/step-issuer` chart, the created `StepClusterIssuer` is named `step-issuer` (not `step-cluster-issuer`), and Ingress resources must explicitly set `cert-manager.io/issuer-group: certmanager.step.sm` and `cert-manager.io/issuer-kind: StepClusterIssuer` ([Kubernetes CA Bootstrap Guide, Jan 2025](https://max-pfeiffer.github.io/how-to-bootstrap-a-certificate-authority-in-your-kubernetes-cluster.html)).

---

## 3. Comparison Matrix: Kubernetes Root Trust Distribution Mechanisms (2026)

| Mechanism                                         | Scope & Projection                                    | Default Public CAs                                   | RBAC Blast Radius                                             | Talos Linux / `fleet` Readiness (Dec 2026)                      |
| :------------------------------------------------ | :---------------------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------------ | :-------------------------------------------------------------- |
| **`trust-manager >= v0.26.0` (ConfigMap target)** | Syncs `Bundle` CRD → ConfigMap in matching namespaces | **Yes** (`trust-pkg-debian-trixie`, eMudhra removed) | **Low** (reads trust namespace only; writes ConfigMaps)       | **Production default** for `fleet` & Talos                      |
| **`trust-manager >= v0.26.0` (Secret target)**    | Syncs `Bundle` CRD → Secret (JKS/PKCS#12)             | Yes                                                  | **Elevated** (cluster Secret read; scope `authorizedSecrets`) | Use only for JVM/PKCS#12 workloads                              |
| **K8s `ClusterTrustBundle` (Beta, K8s `1.33+`)**  | Cluster-scoped object + projected pod volume          | No (private/signer-linked CAs)                       | **Minimal** (`attest` verb on signer; no ConfigMap fan-out)   | **Future default** once GA + `trust-manager#591` lands          |
| **Talos MachineConfig `acceptedCAs`**             | Node/host OS trust store (`/etc/ssl/certs`)           | Host OS only (not inside arbitrary pods)             | Cluster-admin machine config                                  | Complementary: use for containerd/registry pulls on Talos nodes |

---

## 4. Sources & References

1. [CyberArk Docs — `trust-manager` Releases (`v0.21.0`–`v0.26.0`, Feb–Oct 2026)](https://docs.cyberark.com/mis-saas/vaas/k8s-components/c-tm-releases/) — Verified `v0.26.0` (Oct 27, 2026) `useDefaultCAs` upgrade, `v0.25.0` Bullseye EOL drop, `v0.23.0` Debian Trixie default package, and `v0.21.0` `filterNonCACerts` + `CVE-2025-61729` fix.
2. [GitHub — `cert-manager/openshift-routes` Releases (Oct 26, 2026)](https://github.com/cert-manager/openshift-routes/releases) — Verified eMudhra intermediate CA compromise removal and `cert-manager` trust-manager advisory link.
3. [Artifact Hub — `smallstep/step-issuer` (`0.12.1` / chart `1.12.1`, Dec 15, 2026)](https://artifacthub.io/packages/helm/smallstep/step-issuer) — Verified `StepIssuer` / `StepClusterIssuer` Helm parameters, `cr.step.sm/smallstep/step-issuer` image, and leader-election defaults.
4. [Artifact Hub — `cert-manager/trust-manager` Helm Chart](https://artifacthub.io/packages/helm/cert-manager/trust-manager/0.20.0) — Verified `secretTargets` RBAC blast radius, `authorizedSecrets` scoping, and warning against Helm-issued 10-year webhook certs.
5. [Kubernetes `1.34` Docs — Certificates & `ClusterTrustBundle`](https://v1-34.docs.kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/) — Verified `ClusterTrustBundle` Beta status (`1.33+`, disabled by default in `1.34`), `attest` RBAC verb, and projected volume mounting.
6. [GitHub — `cert-manager/trust-manager#591`: `ClusterTrustBundle` as Target](https://github.com/cert-manager/trust-manager/issues/591) — Verified upstream `trust-manager` tracking for `ClusterTrustBundle` target support.

### Related Sibling Catalog References

- [`cert-manager v1.18`–`v1.22` (2025–2026): P-384 Default, ARI, ML-DSA Roadmap & `csi-driver-spiffe`](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
- [OpenBao `2.4`–`2.7.3` (2025–2026): Declarative Self-Init, Namespaces, CEL Policies & PostgreSQL HA](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)
- [Keyfactor EJBCA (`9.3` → `9.9` & `Community 9.6`, 2025–2026): Composite ML-DSA & Chimera PQC Certificates](./keyfactor-ejbca-93-to-99-and-community-96-2025-2026-composite-ml-dsa-chimera-pqc-certificates-wildfly-39-and-vs-openbao-cert-manager-step-ca-for-fleet-and-talos-2026.md)
