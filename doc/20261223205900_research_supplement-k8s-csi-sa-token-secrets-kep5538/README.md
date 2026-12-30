# Kubernetes KEP-5538: CSI Driver Opt-In for Service Account Tokens via Secrets Field

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track F (`F793-F795`)
- **Batch**: `21513-b600` (`offset-producer-seat`)

## 1. Specification Summary

Kubernetes KEP-5538 (Beta in Kubernetes v1.35, Stable/GA in Kubernetes v1.36; feature gate `CSIServiceAccountTokenSecrets`) adds an explicit opt-in field `serviceAccountTokenInSecrets` to the `storage.k8s.io/v1` `CSIDriver` specification so CSI drivers can receive projected pod service account tokens through the `NodePublishVolumeRequest.Secrets` map instead of `NodePublishVolumeRequest.VolumeContext`.

Historically, when a `CSIDriver` declared `spec.tokenRequests`, the kubelet generated audience-scoped, time-bounded service account tokens and injected them into `VolumeContext` under the key `csi.storage.k8s.io/serviceAccount.tokens`. Because the CSI specification treats `VolumeContext` as non-sensitive metadata, standard gRPC logging sanitizers such as `protosanitizer` do not redact it, forcing each CSI driver to implement custom scrubbing logic to prevent credential leaks in logs.

## 2. Normative API & Runtime Behavior

1. **Opt-In Field (`CSIDriver.spec.serviceAccountTokenInSecrets`)**:
   - `false` (default): Preserves backward compatibility. The kubelet places tokens in `NodePublishVolumeRequest.VolumeContext["csi.storage.k8s.io/serviceAccount.tokens"]`.
   - `true`: The kubelet places tokens exclusively in `NodePublishVolumeRequest.Secrets["csi.storage.k8s.io/serviceAccount.tokens"]` and omits them from `VolumeContext`.
2. **Key Preservation**: The map key `csi.storage.k8s.io/serviceAccount.tokens` is unchanged across both fields, allowing CSI drivers to migrate by reading `Secrets` first with a fallback to `VolumeContext` during rolling upgrades.
3. **API Validation Invariants**:
   - Setting `serviceAccountTokenInSecrets: true` without declaring at least one entry in `spec.tokenRequests` is rejected by `kube-apiserver`.
   - When the `CSIServiceAccountTokenSecrets` feature gate is disabled, `kube-apiserver` rejects specs that set `serviceAccountTokenInSecrets`; operators must unset the field on all `CSIDriver` objects before downgrading a cluster where the gate is disabled.
4. **Rollout Sequencing**:
   - Upgrade `kube-apiserver` and all node `kubelet` instances to v1.35+ (or v1.36+ for GA).
   - Deploy a CSI driver DaemonSet release capable of reading `Secrets` with `VolumeContext` fallback.
   - Update the `CSIDriver` manifest to set `serviceAccountTokenInSecrets: true`.

## 3. Primary References

- Kubernetes Enhancements KEP-5538: https://github.com/kubernetes/enhancements/issues/5538
- Kubernetes KEP-5538 Specification: https://www.kubernetes.dev/resources/keps/5538/
- Kubernetes v1.35 Feature Blog (2026-01-07): https://kubernetes.io/blog/2026/01/07/kubernetes-v1-35-csi-sa-tokens-secrets-field-beta/
