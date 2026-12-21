# Kubernetes `CertificateSigningRequest` (`certificates.k8s.io/v1`): Signer Routing, `expirationSeconds`, and Approval State Machine

- **Batch**: `21513-b208` (Track F, items `F274`-`F276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Kubernetes Documentation -- Certificates and Certificate Signing Requests](https://kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/)
  - [Kubernetes API Reference -- `CertificateSigningRequest` (`certificates.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/certificates/certificate-signing-request-v1/)

## 1. Immutable Spec Fields and `signerName` Routing (`F274`)

`CertificateSigningRequest` (`certificates.k8s.io/v1`, stable since Kubernetes v1.19) requests X.509 certificate issuance from a designated signer. Its `spec` is immutable after creation; clients may set only `request` (PEM-encoded PKCS#10 CSR), `signerName`, `expirationSeconds`, and `usages`, while requester identity fields (`username`, `uid`, `groups`, `extra`) are populated by the API server.

- **Mandatory `spec.signerName`**: Required in `certificates.k8s.io/v1`; list/watch consumers can filter on `spec.signerName`. Built-in signers include:
  - `kubernetes.io/kube-apiserver-client` (client certificates for `kube-apiserver`, never auto-approved by `kube-controller-manager`)
  - `kubernetes.io/kube-apiserver-client-kubelet` (kubelet client certificates)
  - `kubernetes.io/kubelet-serving` (kubelet TLS serving certificates)
- **Legacy signer rejection**: `certificates.k8s.io/v1` explicitly disallows `kubernetes.io/legacy-unknown`.

## 2. Certificate Lifetime via `spec.expirationSeconds` (`F275`)

Because PKCS#10 CSRs have no standard lifetime field, Kubernetes v1.22+ exposes `spec.expirationSeconds`:

- **Minimum value**: `600` seconds (10 minutes).
- **In-tree clamping**: Built-in `kube-controller-manager` signers default to `--cluster-signing-duration` (default 1 year) when `spec.expirationSeconds` is omitted, and otherwise issue the **minimum** of `spec.expirationSeconds` and `--cluster-signing-duration`.
- **Client verification**: Because a signer may enforce its own minimum or maximum lifetime (or ignore the field on older clusters prior to v1.22), clients must inspect `notBefore` and `notAfter` on the issued certificate to determine actual validity.

## 3. Approval, Denial, Failure, and Issuance State Machine (`F276`)

Certificate issuance follows a strict one-way status lifecycle updated via the `/status` and `/approval` subresources:

- **Approval gating**: A CSR must carry an `Approved` condition before the signer populates `status.certificate` (one or more PEM blocks). Once `status.certificate` is populated, it is immutable.
- **Mutual exclusion and permanence**: `Approved` and `Denied` conditions are mutually exclusive. Once added, `Approved`, `Denied`, and `Failed` conditions cannot be removed, and only one condition of each type is allowed.
- **Failure / denial**: On `Denied` or `Failed`, `status.certificate` remains empty.

## 4. Operational Audit Checklist

- Always specify an explicit `spec.signerName` and least-privilege `spec.usages` when submitting v1 CSRs.
- Inspect `notAfter - notBefore` on the returned `status.certificate` to schedule rotation rather than trusting `spec.expirationSeconds` alone.
