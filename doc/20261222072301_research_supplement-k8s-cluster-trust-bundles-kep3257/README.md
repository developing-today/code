# Research Supplement: Kubernetes KEP-3257 -- `ClusterTrustBundles`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track F (`F700-F702`)
- **Primary Standard**: Kubernetes Enhancement Proposal KEP-3257 (_ClusterTrustBundles_), API Group `certificates.k8s.io` (`ClusterTrustBundle`), Feature Gate `ClusterTrustBundle` / `ClusterTrustBundleProjection`
- **Related Standards**: Kubernetes `CertificateSigningRequest` (`certificates.k8s.io/v1`), Projected Volumes (`projected.sources[].clusterTrustBundle`)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Prior to KEP-3257, distributing custom X.509 trust anchors (root/intermediate CA certificates) to pods across namespaces required operators to copy `ConfigMap`s into every namespace (e.g., via `trust-manager`) or bake CA bundles into container images. KEP-3257 introduces a cluster-scoped `ClusterTrustBundle` resource paired with a native `projected` volume source so kubelet can project and dynamically refresh PEM-encoded CA trust bundles into pods across all namespaces without per-namespace `ConfigMap` duplication.

## 2. `ClusterTrustBundle` API Schema

```yaml
apiVersion: certificates.k8s.io/v1beta1
kind: ClusterTrustBundle
metadata:
  name: example.com:mesh-signer:root-v1
spec:
  signerName: example.com/mesh-signer
  trustBundle: |
    -----BEGIN CERTIFICATE-----
    ...
    -----END CERTIFICATE-----
```

### 2.1 Normative Naming and Spec Rules

| Field                        | Constraints                                                                                                                                                                                                       |
| :--------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `spec.signerName`            | Optional. If set, must follow `<domain>/<name>` format (same as `CSR.spec.signerName`), and `metadata.name` MUST be prefixed with `<signerName with '/' replaced by ':'>:` (e.g., `example.com:mesh-signer:...`). |
| `spec.trustBundle`           | Required PEM-encoded X.509 certificate block(s); validated by API server to contain valid `CERTIFICATE` blocks only (no private keys, no arbitrary data), deduplicated and non-empty.                             |
| Immutability of `signerName` | `spec.signerName` is immutable after creation; `spec.trustBundle` is mutable to support seamless CA rotation.                                                                                                     |

## 3. Pod Projection (`projected.sources[].clusterTrustBundle`)

Pods consume trust bundles via projected volumes in two mutually exclusive modes:

1. **By Exact Name**: `name: <bundle-name>` projects a single `ClusterTrustBundle`.
2. **By Signer + Label Selector**: `signerName: <signer>` with `labelSelector` merges all matching `ClusterTrustBundle` objects for that signer into a single deduplicated PEM file at `path` (e.g., `ca-bundle.pem`), enabling zero-downtime multi-root CA rollovers.
3. **`optional: true`**: Prevents pod startup failure if no matching bundle exists yet (writes an empty file instead).

## 4. Security and RBAC Model

- **Attestation Permission**: Creating or updating a `ClusterTrustBundle` with a non-empty `spec.signerName` requires the `attest` verb on `signers` (`certificates.k8s.io`) for that specific `resourceName` (e.g., `example.com/mesh-signer`), preventing an unprivileged controller from poisoning another signer's trust roots.
- **Unscoped Bundles (`signerName == ""`)**: Restricted to cluster administrators via standard RBAC on `clustertrustbundles` without signer attestation.
- **Kubelet Sync**: Kubelet watches referenced `ClusterTrustBundle` objects and atomically updates the projected symlinked files inside running pods when `spec.trustBundle` changes or new matching labeled bundles appear.

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce the `<signer-with-colons>:` name prefix invariant whenever `spec.signerName` is non-empty.
- Validate `spec.trustBundle` contains strictly valid PEM `CERTIFICATE` blocks (reject private keys or malformed ASN.1).
- Enforce mutual exclusion between `name` and `signerName`/`labelSelector` in `ClusterTrustBundleProjection`.
- Require `attest` RBAC authorization on `certificates.k8s.io/signers` for signer-scoped bundle writes.
