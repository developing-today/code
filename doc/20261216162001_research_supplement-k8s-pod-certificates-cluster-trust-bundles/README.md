# Kubernetes Pod Certificates (`PodCertificateRequest`) and `ClusterTrustBundle` (v1.37 GA)

- **Batch**: `21513-b258` (`Track F`, cells `F340`-`F342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Motivation and Graduation Timeline

While projected ServiceAccount JWTs work well for bearer authentication, mutual TLS (mTLS) and TLS server workloads require short-lived X.509 certificates paired with node-local private keys. **Pod Certificates** (`PodCertificateRequest`) and **Cluster Trust Bundles** (`ClusterTrustBundle`) build native X.509 certificate issuance and trust distribution directly into core Kubernetes:

- **v1.34**: Introduced as Alpha (`PodCertificateRequest` for kubelet-managed X.509 issuance).
- **v1.35**: Continued maturation of kubelet key generation and filesystem projection.
- **v1.37 (August 2026)**: Foundations graduated to **GA** for production TLS and mTLS workload identity.

## 2. Core Components and Issuance Lifecycle

| Component / Field                   | Responsibility                                                                                                                                                                                                                                      |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Kubelet**                         | Generates the private key locally on the node (never transmitting the private key off-node), creates a `PodCertificateRequest` targeting the requested `signerName` (with `podName` and `podUID`), and reads matching `ClusterTrustBundle` objects. |
| **Signer Controller**               | Evaluates the `PodCertificateRequest`, decides whether to issue, populates `status.certificateChain`, and sets `status.beginRefreshAt` to tell kubelet when to initiate rotation.                                                                   |
| **Projected Pod Filesystem**        | Kubelet writes the private key and issued certificate chain to the container filesystem before workload startup and updates them automatically on refresh.                                                                                          |
| **`ClusterTrustBundle` Projection** | Kubelet unifies certificates from all matching `ClusterTrustBundle` objects, stably reorders them (so workloads cannot accidentally depend on incidental ordering), and writes the resulting trust bundle to the configured file path.              |

## 3. Rotation Lifetimes and Security Boundaries

- **Automatic Rotation**: Kubelet watches `status.beginRefreshAt` and rotates certificates transparently on disk; applications **must** reload rotated key/certificate files without requiring container restarts.
- **Maximum Certificate Lifetimes**: Core Kubernetes built-in signers issue certificates with a maximum lifetime of **24 hours**, while external/custom signers are capped at a maximum lifetime of **91 days**.
- **Least-Privilege Node Isolation**: The built-in `NodeRestriction` admission plugin enforces node isolation so a compromised node can only request certificates for Pods actually scheduled to that node.
- **Target Built-In Signer Roles**: Designed to support both server TLS certificates for Kubernetes Service DNS names and SPIFFE client certificates complementing ServiceAccount JWTs.

## 4. Primary References

- Kubernetes Blog -- _Kubernetes v1.37: Pod Certificates and Cluster Trust Bundles_ (August 28, 2026): https://kubernetes.io/blog/2026/08/28/kubernetes-v1-37-pod-certificates-and-cluster-trust-bundles/
- Kubernetes v1.35 Reference -- _Certificates and Certificate Signing Requests_: https://v1-35.docs.kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/
