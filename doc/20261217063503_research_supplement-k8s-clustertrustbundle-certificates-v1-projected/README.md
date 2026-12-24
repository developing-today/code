# Research Supplement: Kubernetes `ClusterTrustBundle` (`certificates.k8s.io/v1`)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b287` / `offset-producer-seat` / Track F (`F379`-`F381`)
- **Primary Sources**:
  - [ClusterTrustBundle - Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/certificates/cluster-trust-bundle-v1/)
  - [Certificates and Certificate Signing Requests - Kubernetes](https://kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/)

## 1. Resource Model and Lifecycle

`ClusterTrustBundle` (`apiVersion: certificates.k8s.io/v1`, Stable since Kubernetes v1.37; first introduced in v1.27) is a **cluster-scoped** API object for distributing X.509 trust anchors (root CA certificates) to cluster workloads, replacing per-namespace `ConfigMap` fan-out patterns such as `kube-root-ca.crt`.

### Two Operating Modes

1. **Signer-Linked (`spec.signerName` set)**:
   - Associates the bundle with a specific signer (for example, `example.com/mysigner` or `kubernetes.io/kube-apiserver-serving`).
   - **Naming Rule**: `metadata.name` MUST carry a prefix derived from `spec.signerName` with `/` replaced by `:` and a trailing `:`, followed by an arbitrary suffix (for example, `example.com:mysigner:bundle-a`).
   - **Authorization (`attest` verb)**: Creating or updating a signer-linked `ClusterTrustBundle` requires cluster-scoped RBAC permission on API group `certificates.k8s.io`, resource `signers`, `resourceName` matching `<domain>/<path>` or `<domain>/*`, and custom verb **`attest`**.
   - **Selection**: Workloads and controllers filter signer-linked bundles via the `spec.signerName=<NAME>` field selector combined with a `labelSelector`.

2. **Signer-Unlinked (`spec.signerName` omitted/empty)**:
   - Independent cluster configuration trust bundles managed through standard RBAC on `clustertrustbundles` (no `attest` verb required).
   - **Naming Rule**: `metadata.name` MUST NOT contain a colon (`:`) so it cannot collide with signer-linked prefixes.

## 2. Strict `spec.trustBundle` Validation and Visibility

- **Validation**: `spec.trustBundle` MUST be non-empty and contain only PEM-wrapped, DER-encoded X.509 certificate blocks that parse as valid X.509 certificates, each carrying a **Basic Constraints** extension with the **CA bit set**. The API server rejects duplicate certificates and PEM block headers.
- **Cluster-Wide Readability**: All `ServiceAccount` identities have default read (`get`/`list`/`watch`) access to `ClusterTrustBundle` objects because any pod can mount them via `clusterTrustBundle` projected volumes. Never place private keys or non-public data in a `ClusterTrustBundle`.

## 3. `clusterTrustBundle` Projected Volume Semantics

Stable since Kubernetes v1.37 (first available in v1.29), pods mount trust bundles via the `clusterTrustBundle` projected volume source in two modes:

- **By `name`**: Selects a single signer-unlinked bundle by exact object name.
- **By `signerName` + `labelSelector`**: Collects all matching signer-linked bundles.

During mount and periodic refresh, Kubelet parses individual certificates from `spec.trustBundle`, strips PEM headers and inter-block data, **deduplicates** certificates, writes them in an arbitrary but **stable** order into the target PEM file, and fails the pod mount if zero certificates match (unless `optional: true` is set).

## 4. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify both Kubernetes documentation URLs resolve and match the `certificates.k8s.io/v1` contract.
