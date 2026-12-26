# Kubernetes CertificateSigningRequest (`certificates.k8s.io/v1`)

- **Batch**: `21513-b222` (`offset-producer-seat`, Track F `F292`-`F294`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Kubernetes API Reference, _CertificateSigningRequest v1_ (`https://kubernetes.io/docs/reference/kubernetes-api/certificates/certificate-signing-request-v1/`)
  - Kubernetes Documentation, _Certificates and Certificate Signing Requests_ (`https://kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/`)

## 1. Resource Model and Immutability

`CertificateSigningRequest` (`certificates.k8s.io/v1`, stable since Kubernetes v1.19) provides a cluster-scoped API for requesting X.509 certificates from a designated signer. Its `spec` is immutable after creation: clients may set only `request`, `signerName`, `usages`, and (since v1.22) `expirationSeconds`. The API server automatically populates and freezes requester metadata (`username`, `uid`, `groups`, `extra`) at creation time so approvers and signers can make authenticated policy decisions.

## 2. Core `spec` Fields and Signer Semantics

- **`request` (required)**: Base64-encoded PEM block (`CERTIFICATE REQUEST`) containing the PKCS#10 CSR.
- **`signerName` (required)**: Qualified signer identifier filterable via `fieldSelector` (`spec.signerName=NAME`). Built-in signers include:
  - `kubernetes.io/kube-apiserver-client`: Client certificates for authenticating to `kube-apiserver`; never auto-approved by `kube-controller-manager`.
  - `kubernetes.io/kube-apiserver-client-kubelet`: Kubelet client certificates; eligible for auto-approval by the `csrapproving` controller.
  - `kubernetes.io/kubelet-serving`: Kubelet TLS serving certificates; never auto-approved by `kube-controller-manager`.
  - `kubernetes.io/legacy-unknown` is disallowed in `certificates.k8s.io/v1`.
- **`expirationSeconds` (optional, v1.22+)**: Requested certificate lifetime in seconds, with a minimum valid value of `600` (10 minutes). In-tree signers cap the issued lifetime to `min(spec.expirationSeconds, --cluster-signing-duration)` (default 1 year). Clients must inspect `notBefore` and `notAfter` in the issued certificate rather than assuming the requested duration was granted.

## 3. Approval, Issuance, and Status State Machine

State transitions are separated across two distinct subresources for least-privilege RBAC:

1. **`/approval` subresource**: Approvers record either an `Approved` or `Denied` condition (`status: "True"`). `Approved` and `Denied` are mutually exclusive, cannot be removed once added, and only one condition of a given type is permitted.
2. **`/status` subresource**: Once `Approved` is present, the signing controller validates signer policy (subjects, SANs, key usages, CA bit restrictions) and either populates `status.certificate` with one or more PEM blocks (immutable once set) or appends a terminal `Failed` condition (`status: "True"`) leaving `status.certificate` empty.

## 4. Garbage Collection Windows

The built-in CSR garbage collector automatically deletes completed or stale requests on fixed retention windows:

| CSR State            | Automatic Deletion Window |
| -------------------- | ------------------------- |
| Approved             | 1 hour                    |
| Denied               | 1 hour                    |
| Failed               | 1 hour                    |
| Pending (unapproved) | 24 hours                  |

## 5. Operational Guardrails

- Scope RBAC separately for `certificatesigningrequests/approval` and `certificatesigningrequests/status`, and constrain signer access with `resourceNames` on `signers` (`approve` / `sign` verbs).
- Ensure certificate-requesting controllers watch and persist `status.certificate` well within the 1-hour post-approval garbage-collection window.
- Never assume `spec.expirationSeconds` is honored verbatim by custom or older signers; always compute renewal schedules from the parsed X.509 `notBefore`/`notAfter` timestamps.
  - Kubernetes API Reference, _CertificateSigningRequest v1_ (`https://kubernetes.io/docs/reference/kubernetes-api/certificates/certificate-signing-request-v1/`)
  - Kubernetes Documentation, _Certificates and Certificate Signing Requests_ (`https://kubernetes.io/docs/reference/access-authn-authz/certificate-signing-requests/`)
    | CSR State | Automatic Deletion Window |
    | --- | --- |
    | Approved | 1 hour |
    | Denied | 1 hour |
    | Failed | 1 hour |
    | Pending (unapproved) | 24 hours |
