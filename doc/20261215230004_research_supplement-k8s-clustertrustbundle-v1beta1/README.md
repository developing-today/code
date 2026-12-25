# Kubernetes `ClusterTrustBundle` (`certificates.k8s.io/v1` / `v1beta1`)

- **Batch**: `21513-b226` (`offset-producer-seat`, Track F `F298`-`F300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Kubernetes API Reference, _ClusterTrustBundle (`certificates.k8s.io/v1`)_ (`https://kubernetes.io/docs/reference/kubernetes-api/certificates/cluster-trust-bundle-v1/`)
  - Kubernetes Enhancements, _KEP-3257: Cluster Trust Bundles_ (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-auth/3257-cluster-trust-bundles/README.md`)

## 1. Purpose and Visibility Model

`ClusterTrustBundle` (introduced in `certificates.k8s.io/v1alpha1` -> `v1beta1` -> `v1`) is a cluster-scoped resource holding a PEM-encoded set of X.509 trust anchors (CA root certificates). Combined with the `clusterTrustBundle` projected volume source, it provides a cluster-wide, namespace-independent mechanism to distribute CA bundles to pods -- designed to replace per-namespace `kube-root-ca.crt` ConfigMap fan-out (including a built-in bundle for signer `kubernetes.io/kube-apiserver-serving`).

**World-readable within the cluster**: Because any pod can mount a `ClusterTrustBundle` via projected volumes and all service accounts have read access by default, `ClusterTrustBundle` objects MUST contain only public trust anchors -- never private keys or confidential data.

## 2. Schema and Validation Rules (`ClusterTrustBundleSpec`)

- **`signerName` (optional)**: Associates the bundle with a certificate signer (filterable via `fieldSelector` `spec.signerName=NAME`). A signer may have multiple independent `ClusterTrustBundle` objects.
  - **RBAC attestation guard**: Creating or updating a `ClusterTrustBundle` with a non-empty `signerName` requires the cluster-scoped RBAC permission `group=certificates.k8s.io`, `resource=signers`, `resourceName=<signerName>`, `verb=attest`.
  - If `signerName` is empty, the object name MUST NOT carry a signer-style prefix.
- **`trustBundle` (required, non-empty)**: PEM-encoded DER X.509 certificates. The API server enforces:
  1. Only valid X.509 PEM certificate blocks (no empty bundles).
  2. Every certificate MUST include a Basic Constraints extension with the **CA bit set**.
  3. No duplicate certificates and no PEM block headers.

## 3. Pod Projected Volume Selection and Kubelet Refresh

Pods consume trust anchors through the `clusterTrustBundle` projected volume source in two mutually exclusive modes:

1. **By `name`**: Selects a single signerless `ClusterTrustBundle` by object name.
2. **By `signerName` + `labelSelector`**: Selects the intersection of all `ClusterTrustBundle` objects matching both the signer name and label selector.

During volume generation and refresh, Kubelet strips PEM block headers and inter-block data, deduplicates all collected certificates, writes them in an arbitrary but stable order, and fails the mount if zero certificates are collected.
  - Kubernetes API Reference, *ClusterTrustBundle (`certificates.k8s.io/v1`)* (`https://kubernetes.io/docs/reference/kubernetes-api/certificates/cluster-trust-bundle-v1/`)
  - Kubernetes Enhancements, *KEP-3257: Cluster Trust Bundles* (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-auth/3257-cluster-trust-bundles/README.md`)
