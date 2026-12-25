# Research Supplement: Kubernetes Kubelet Image Credential Provider (F490-F492)

- **Batch**: `21513-b370` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Documentation, _Configure a kubelet image credential provider_ (Stable since v1.26), https://kubernetes.io/docs/tasks/administer-cluster/kubelet-credential-provider/
  - Kubernetes API Reference, _Kubelet Configuration (v1)_ (`CredentialProviderConfig`), https://kubernetes.io/docs/reference/config-api/kubelet-config.v1/
  - Kubernetes API Reference, _Kubelet CredentialProvider (v1)_ (`CredentialProviderRequest` / `CredentialProviderResponse`), https://kubernetes.io/docs/reference/config-api/kubelet-credentialprovider.v1/

## 1. Architecture and Kubelet Flags

Kubelet image credential providers (beta in v1.24-v1.25, stable in v1.26) allow the kubelet to fetch short-lived container registry credentials dynamically via node-local exec plugins rather than persisting long-lived static credentials on disk or in `imagePullSecrets`.

Two kubelet flags activate the mechanism:

- `--image-credential-provider-config`: Path to the `CredentialProviderConfig` YAML/JSON file (`kubelet.config.k8s.io/v1`).
- `--image-credential-provider-bin-dir`: Directory containing the executable plugin binaries; each provider's `name` must match its executable filename in this directory and be unique across `providers`.

Communication between kubelet and the exec plugin occurs over `stdio` (`stdin` for `CredentialProviderRequest`, `stdout` for `CredentialProviderResponse`, `stderr` for diagnostics) using matching versioned API encodings (`credentialprovider.kubelet.k8s.io/v1`).

## 2. Image Matching (`matchImages`) and Response Ordering

Each provider declares a required `matchImages` list of registry patterns (domain plus optional port and URL path):

- **Glob Scope**: Globs (`*`) are permitted only in domain labels (e.g., `*.azurecr.io`, `k8s.*.io`, `app*.k8s.io`), never in ports or paths. Each glob matches a single domain segment (`*.io` does NOT match `*.k8s.io`).
- **Match Conditions**: An image matches a pattern iff (1) both have the same number of domain parts and every part matches, (2) the pattern's URL path is a prefix of the image's URL path, and (3) if the pattern specifies a port, the image port matches identically.
- **Multi-Provider & Multi-Key Resolution**: Multiple providers may match a single image; kubelet combines their returned credentials. Within `CredentialProviderResponse.auth` (`map[string]AuthConfig`), kubelet traverses keys in reverse specificity order so longer prefixes precede shorter ones and non-wildcard keys precede wildcard keys with the same prefix, stopping after the first authenticated pull.

## 3. Caching and Service Account Token Injection

| Field                  | API Object                   | Behavior                                                                                                                                                                                                                                                                              |
| ---------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `defaultCacheDuration` | `CredentialProviderConfig`   | Fallback in-memory TTL if plugin omits `cacheDuration`.                                                                                                                                                                                                                               |
| `cacheDuration`        | `CredentialProviderResponse` | Per-response TTL; `null` uses `defaultCacheDuration`; `0` disables caching.                                                                                                                                                                                                           |
| `cacheKeyType`         | `CredentialProviderResponse` | Required: `Image`, `Registry`, or `Global`; invalid values cause kubelet to discard the response.                                                                                                                                                                                     |
| `tokenAttributes`      | `CredentialProviderConfig`   | Opts into projected pod ServiceAccount tokens (`KubeletServiceAccountTokenForCredentialProviders`, v1.33+): configures non-empty `serviceAccountTokenAudience`, `cacheType` (`Token` for per-token isolation or `ServiceAccount` for shared SA caching), and `requireServiceAccount`. |

When `ServiceAccountNodeAudienceRestriction` is enabled, the `system:nodes` group must be granted the `request-serviceaccounts-token-audience` RBAC verb for the configured `serviceAccountTokenAudience`, otherwise kubelet will not invoke the plugin.

## 4. Operational Takeaways

1. **Prefer `cacheType: Token` when credentials encode pod-scoped claims** to avoid leaking pull credentials across pods sharing a ServiceAccount, reserving `ServiceAccount` for SA-scoped registry grants.
2. **Treat `AuthConfig` as username/password pairs** (empty username or password is valid for token-only registries) and return `auth: null` when a plugin cannot authenticate a matched image.
3. **Keep `matchImages` patterns tightly scoped** with explicit domain segment counts so unrelated registries do not trigger unnecessary exec-plugin forks on every image pull.

- Kubernetes Documentation, _Configure a kubelet image credential provider_ (Stable since v1.26), https://kubernetes.io/docs/tasks/administer-cluster/kubelet-credential-provider/
- Kubernetes API Reference, _Kubelet Configuration (v1)_ (`CredentialProviderConfig`), https://kubernetes.io/docs/reference/config-api/kubelet-config.v1/
- Kubernetes API Reference, _Kubelet CredentialProvider (v1)_ (`CredentialProviderRequest` / `CredentialProviderResponse`), https://kubernetes.io/docs/reference/config-api/kubelet-credentialprovider.v1/
  | Field | API Object | Behavior |
  | --- | --- | --- |
  | `defaultCacheDuration` | `CredentialProviderConfig` | Fallback in-memory TTL if plugin omits `cacheDuration`. |
  | `cacheDuration` | `CredentialProviderResponse` | Per-response TTL; `null` uses `defaultCacheDuration`; `0` disables caching. |
  | `cacheKeyType` | `CredentialProviderResponse` | Required: `Image`, `Registry`, or `Global`; invalid values cause kubelet to discard the response. |
  | `tokenAttributes` | `CredentialProviderConfig` | Opts into projected pod ServiceAccount tokens (`KubeletServiceAccountTokenForCredentialProviders`, v1.33+): configures non-empty `serviceAccountTokenAudience`, `cacheType` (`Token` for per-token isolation or `ServiceAccount` for shared SA caching), and `requireServiceAccount`. |
