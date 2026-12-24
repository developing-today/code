# Research Supplement: Kubernetes KEP-4317 -- Pod Certificates and `PodCertificateRequest`

- **Batch / Track / Cells**: `21513-b438` / Track F / `F580-F582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Blog, "Kubernetes v1.37: Pod Certificates and Cluster Trust Bundles", August 28, 2026 (`https://kubernetes.io/blog/2026/08/28/kubernetes-v1-37-pod-certificates-and-cluster-trust-bundles/`)
  - Kubernetes API Reference, `PodCertificateRequest` (`certificates.k8s.io/v1`) (`https://kubernetes.io/docs/reference/kubernetes-api/certificates/pod-certificate-request-v1/`)
  - Kubernetes Docs, "Certificates and Certificate Signing Requests" (`https://kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/`)

## 1. Overview and Lifecycle Graduation

KEP-4317 ("Pod Certificates") brings built-in X.509 workload certificate provisioning and automatic rotation directly into core Kubernetes, graduating from Alpha in v1.34 through Beta to Stable (GA) in Kubernetes v1.37 alongside `ClusterTrustBundle`.

Instead of deploying custom sidecar agents or CSI drivers solely to mint TLS/mTLS leaf certificates for pods, kubelet natively creates `PodCertificateRequest` objects (`certificates.k8s.io/v1`), retrieves signed certificate chains from a signer controller, and projects the private key and certificate chain into the container filesystem via a `podCertificate` projected volume source before the workload starts.

## 2. `PodCertificateRequest` API Structure and Constraints

Key `spec` fields:

- `signerName`: Identifies the target signer controller.
- `podName` and `podUID`: Bind the request to the specific pod scheduled on the requesting node.
- `stubPKCS10Request`: A minimal PKCS#10 CSR carrying the public key; `kube-apiserver` verifies the CSR signature.
- `maxExpirationSeconds`: Maximum permitted certificate lifetime. Defaults to `86400` (24 hours) if omitted; `kube-apiserver` enforces a minimum of `3600` (1 hour) and a maximum of `7862400` (91 days).
- `unverifiedUserAnnotations`: Optional domain-prefixed metadata passed by pod authors; signers must validate or reject unrecognized keys rather than trusting them implicitly.

Key `status` semantics (immutable once finalized):

- Mutually exclusive terminal conditions (`status: "True"`): `Issued`, `Denied` (e.g., reason `UnsupportedKeyType`), or `Failed`.
- On issuance, the signer populates `status.certificateChain`, denormalized `status.notBefore` / `status.notAfter` timestamps matching the leaf certificate, and `status.beginRefreshAt` telling kubelet when to initiate rotation.

## 3. Security Model and Trust Bundle Distribution

- **Node Isolation**: The built-in `NodeRestriction` admission plugin ensures a kubelet can request certificates only for pods actually scheduled to its node, preventing lateral credential theft from a compromised node.
- **Trust Distribution**: Kubelet reads matching `ClusterTrustBundle` objects, unifies and stably reorders the root/intermediate certificates (avoiding accidental ordering dependencies in applications), and writes the bundle into the pod's projected volume.
- **Automatic Rotation**: Kubelet monitors `beginRefreshAt` and refreshes certificates transparently on disk; workloads must reload updated certificate files when rotated.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
