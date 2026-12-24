# Kubernetes KEP-3299 -- KMS v2 Improvements (Encryption at Rest)

- **Batch**: `21513-b535` (`offset-producer-seat`, Track F, cells `F709-F711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Enhancement Proposal KEP-3299 ("KMS v2 Improvements", SIG Auth), `https://github.com/kubernetes/enhancements/tree/master/keps/sig-auth/3299-kms-v2-improvements`

## 1. Overview and Problems Solved Over KMS v1

Kubernetes encrypts `etcd` resources (such as `Secret` objects) at rest via an external KMS plugin over a Unix domain socket gRPC interface. **KMS v1** suffered from three major operational limitations:

1. **Per-Write KMS Round-Trips**: KMS v1 generated a fresh Data Encryption Key (DEK) per encrypted write, creating high latency and rate-limit pressure against cloud KMS APIs during large cluster bootstraps or secret churn.
2. **Multi-Restart Key Rotation**: Rotating the Key Encryption Key (KEK) required multiple rolling restarts of every `kube-apiserver` instance to update configuration and flush DEK caches.
3. **Opaque Observability**: KMS v1 lacked request correlation IDs (`uid`), plugin-supplied metadata (`annotations`), and key-ID reporting on health checks.

**KEP-3299 (KMS v2)** -- Alpha in v1.25, Beta in v1.27, **GA in v1.29** -- replaces the `v1beta1` interface with `v2.KeyManagementService` (`apiserver.config.k8s.io/v1` `kms` `apiVersion: v2`).

## 2. Core Architectural Changes

| Feature               | KMS v1 Behavior                                            | KMS v2 (KEP-3299) Behavior                                                                                                                                                                                |
| --------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **DEK Lifecycle**     | Fresh DEK generated per write (cached in LRU for decrypt). | Single DEK seed generated per `kube-apiserver` start (and regenerated automatically when `key_id` rotates), using HKDF-SHA256 + 32-byte random nonce per write for AES-GCM/AES-CBC.                       |
| **Key Rotation**      | Manual config edits + multiple API server restarts.        | **Zero-restart rotation**: API server polls `Status()` (default every 1 minute); when `key_id` changes, it generates a new DEK seed, encrypts it via `Encrypt()`, and immediately uses it for new writes. |
| **Envelope Metadata** | Ciphertext blob only.                                      | Protobuf `EncryptedObject` envelope storing `encrypted_data`, `key_id`, `encrypted_dek_source`, and authenticated `annotations` (cryptographically bound via AAD).                                        |
| **Observability**     | No request tracing.                                        | Every `EncryptRequest` and `DecryptRequest` carries a `uid` string logged by both `kube-apiserver` and the KMS plugin for end-to-end audit correlation.                                                   |

## 3. gRPC `v2.KeyManagementService` Contract

The KMS v2 plugin implements three RPCs:

1. `Status(StatusRequest) -> StatusResponse`: Returns `version` (`"v2"`), `healthz` (`"ok"`), and the active `key_id` currently used for encryption.
2. `Encrypt(EncryptRequest) -> EncryptResponse`: Encrypts the API server's DEK seed (`plaintext`, `uid`) and returns `ciphertext`, `key_id`, and optional `annotations` (max 32 KiB, domain-prefixed keys).
3. `Decrypt(DecryptRequest) -> DecryptResponse`: Decrypts a stored DEK (`ciphertext`, `uid`, `key_id`, `annotations`) and returns `plaintext`.

### Authenticated Encryption & Key-ID Storage Invariant

- `kube-apiserver` stores `key_id` and `annotations` inside the etcd envelope and passes them back on `Decrypt()` so the plugin can route decryption to historical KEK versions without trial decryption.
- Because the DEK seed is encrypted once per API server start (or rotation), `kube-apiserver` can serve thousands of `Secret` writes per second with **zero** steady-state KMS API calls, and restarts cleanly as long as `Status()` returns `healthz: "ok"`.

## 4. Operational Migration Notes

- **Side-by-Side Migration**: Configure `kms` `apiVersion: v2` as the **first** provider in `EncryptionConfiguration` while retaining `v1` below it for decrypting legacy objects, then run a storage migration (`kubectl get secrets --all-namespaces -o json | kubectl replace -f -`) before removing `v1`.
- **Degraded KMS Resilience**: Once initialized, `kube-apiserver` can continue encrypting new objects with its in-memory DEK seed even during brief cloud KMS control-plane blips, while `Status()` health checks surface plugin degradation to `/healthz`.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify KEP-3299 URL (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-auth/3299-kms-v2-improvements`), and confirm GA release (v1.29) and `Status`/`Encrypt`/`Decrypt` RPC contract.
