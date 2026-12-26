# Research Supplement: Kubernetes `ServiceAccount` Bound Tokens & Projected Volumes (`TokenRequest`)

- **Batch**: `21513-b103` (`code-producer-seat`)
- **Track / Cells**: Track F (`F133`-`F135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes bound `ServiceAccount` token lifecycle, projected volume rotation, audience scoping, and revocation semantics from [Managing Service Accounts](https://kubernetes.io/docs/reference/access-authn-authz/service-accounts-admin/), [Configure Service Accounts for Pods](https://kubernetes.io/docs/tasks/configure-pod-container/configure-service-account/), and [Pod v1 Core API (`ServiceAccountTokenProjection`)](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Projected `serviceAccountToken` Volumes & Proactive Rotation

Modern Kubernetes Pods receive time-bound, object-bound, audience-bound JWTs via `projected` volumes rather than static non-expiring tokens:

- **`expirationSeconds`**: Defaults to **1 hour (`3600`s)** and must be at least **10 minutes (`600`s)**.
- **Proactive Kubelet Rotation**: The kubelet volume plugin automatically rotates the projected token file when the token is older than **80% of its TTL** or older than **24 hours**, whichever comes first. Workloads must re-read the mounted token file rather than caching it once at startup.
- **`audience`**: Defaults to the API server's identifier. Setting a distinct `audience` (e.g., `audience: vault`) prevents a token stolen by an external system from being replayed against the Kubernetes API server.
- **Opting Out of Default Mounts**: Setting `automountServiceAccountToken: false` on a `ServiceAccount` or `Pod` stops the ServiceAccount admission controller from injecting `/var/run/secrets/kubernetes.io/serviceaccount/token` into containers that do not call the Kubernetes API.

### 2.2 Object Binding & Token Invalidation

- **Pod Binding**: Tokens mounted into projected volumes are bound to the Pod API object. If the bound Pod or `ServiceAccount` is deleted -- or remains pending deletion (e.g., due to finalizers) for **60 seconds or more** past `metadata.deletionTimestamp` -- authentication with that token fails.
- **Revocation Semantics**: There is **no dedicated revocation API** for individual `TokenRequest` tokens. To revoke a compromised Pod-bound token immediately, delete the Pod; to invalidate all tokens issued for a `ServiceAccount`, delete and recreate the `ServiceAccount` (changing its UID).

## 3. Architecture & Operational Guardrails

| Hazard                                                              | Root Cause                                                                                       | Guardrail                                                                                                                    |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| Workloads fail with `401 Unauthorized` after 1 hour                 | Application reads the projected token once at process startup and ignores kubelet file rotations | Reload the projected token from disk periodically or on `401` responses                                                      |
| Third-party service replays workload token against `kube-apiserver` | Sharing the default API-server-audience token with external services                             | Project a separate `serviceAccountToken` volume with an explicit non-apiserver `audience` and short `expirationSeconds`      |
| Unnecessary API token exposure in non-cluster-admin Pods            | Default `automountServiceAccountToken` mounts a token into every Pod                             | Set `automountServiceAccountToken: false` on the `ServiceAccount` or `Pod` spec whenever Kubernetes API access is not needed |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Managing Service Accounts -- Kubernetes Documentation](https://kubernetes.io/docs/reference/access-authn-authz/service-accounts-admin/)
- [Configure Service Accounts for Pods -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/configure-pod-container/configure-service-account/)
- [Pod v1 Core API Reference (`ServiceAccountTokenProjection`) -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Workloads fail with `401 Unauthorized` after 1 hour | Application reads the projected token once at process startup and ignores kubelet file rotations | Reload the projected token from disk periodically or on `401` responses |
  | Third-party service replays workload token against `kube-apiserver` | Sharing the default API-server-audience token with external services | Project a separate `serviceAccountToken` volume with an explicit non-apiserver `audience` and short `expirationSeconds` |
  | Unnecessary API token exposure in non-cluster-admin Pods | Default `automountServiceAccountToken` mounts a token into every Pod | Set `automountServiceAccountToken: false` on the `ServiceAccount` or `Pod` spec whenever Kubernetes API access is not needed |
