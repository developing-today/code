# Research Supplement: Kubernetes KEP-4412 -- Projected Service Account Tokens for Kubelet Image Credential Providers

- **Batch**: `21513-b541` (`code-producer-seat`)
- **Track / Cells**: Track F (`F718-F720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-4412, _Projected Service Account Tokens for Kubelet Image Credential Providers_: <https://www.kubernetes.dev/resources/keps/4412/>
  - Tracking Enhancement Issue (`kubernetes/enhancements#4412`): <https://github.com/kubernetes/enhancements/issues/4412>
  - Kubernetes Blog, _Service Account Token Integration for Image Pulls Graduates to Beta_ (September 2025): <https://kubernetes.io/blog/2025/09/03/kubernetes-v1-34-sa-tokens-image-pulls-beta/>

## 1. Motivation and Security Model

Traditionally, private container registry pulls in Kubernetes relied either on long-lived static `imagePullSecrets` (high credential-rotation burden and blast radius) or on node-wide IAM/registry credentials (over-privileged: every pod on a node inherited the same pull scope). KEP-4412 lets `kubelet` request short-lived, audience-bound **Projected Service Account Tokens** (`TokenRequest`) on behalf of a pod's `ServiceAccount` and pass them to a kubelet image credential provider plugin (`CredentialProviderRequest.serviceAccountToken` and `serviceAccountAnnotations`), enabling per-pod workload-identity authentication to container registries with zero static registry passwords.

## 2. Feature Gates and API Server Audience Restriction

KEP-4412 coordinates two feature gates across the control plane and node:

1. **`KubeletServiceAccountTokenForCredentialProviders` (`kubelet`)**: Enables requesting projected ServiceAccount tokens and forwarding them to configured credential provider plugins (Alpha v1.33, Beta default-on v1.34, Stable/locked-on tracked in v1.39).
2. **`ServiceAccountNodeAudienceRestriction` (`kube-apiserver`)**: Restricts which token audiences `system:nodes` may request via RBAC (`request-serviceaccounts-token-audience` verb on the target audience) so a compromised node cannot mint arbitrary-audience tokens.

- **Critical API Server pitfall**: Operators MUST grant the registry audience via RBAC rather than adding it to `--api-audiences` on `kube-apiserver`; adding a registry audience to `--api-audiences` would make registry pull tokens valid credentials against the Kubernetes API server itself.

## 3. Caching, Image Verification, and Observability

- **Explicit Cache Scope (`cacheType`)**: Credential provider plugins opting into ServiceAccount tokens must declare an explicit `ServiceAccountTokenCacheType` (per-token or per-service-account), and kubelet's token cache is **UID-aware** (`kubernetes#132803`) so deleting and recreating a `ServiceAccount` with the same name cannot reuse stale cached tokens.
- **Cached Image Verification**: When an image is already present locally on the node, kubelet verifies that the requesting pod's `ServiceAccount` coordinates match the coordinates recorded for the cached image; on mismatch, kubelet performs a fresh credential check rather than granting unauthorized access to the cached layer.
- **Observability**: The `kubelet_credential_provider_config_info` metric exposes a hash of the active credential provider config so operators can detect configuration drift; removing a provider or disabling the feature requires restarting `kubelet` to flush the in-memory credential cache.

## 4. Operational Rollout Checklist

1. Apply the `ClusterRole` / `ClusterRoleBinding` granting `system:nodes` the `request-serviceaccounts-token-audience` permission for the registry audience **before** nodes join or opt in (otherwise node bootstrap image pulls fail).
2. Upgrade credential provider plugins to a version that consumes `CredentialProviderRequest.serviceAccountToken` and sets `cacheType`.
3. Verify `kubelet_credential_provider_config_info` across nodes after updating credential provider configurations.

## 5. Primary References

- Kubernetes Contributors, _KEP-4412: Projected Service Account Tokens for Kubelet Image Credential Providers_: <https://www.kubernetes.dev/resources/keps/4412/>
- GitHub, _kubernetes/enhancements #4412_: <https://github.com/kubernetes/enhancements/issues/4412>
- Kubernetes Blog, _Service Account Token Integration for Image Pulls Graduates to Beta_: <https://kubernetes.io/blog/2025/09/03/kubernetes-v1-34-sa-tokens-image-pulls-beta/>
