# Kubernetes `APIService` (`apiregistration.k8s.io/v1`) and API Aggregation

- **Track / Cells**: Track F (`F262`, `F263`, `F264`)
- **Batch**: `21513-b199` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. API Aggregation Layer Architecture

The Kubernetes **API Aggregation Layer** runs in-process inside `kube-apiserver`, enabling cluster operators to extend the Kubernetes API with separate **extension API servers** (such as `metrics-server`) in addition to Custom Resource Definitions (CRDs):

- **URL claiming**: Registering an `APIService` object (`apiVersion: apiregistration.k8s.io/v1`, cluster-scoped, with `metadata.name` strictly formatted as `<version>.<group>`) claims that `GroupVersion` path in the Kubernetes API so `kube-apiserver` proxies matching requests to the backing extension server.
- **Local vs. proxied handling**: `spec.service` (`ServiceReference`) points to the in-cluster `Service` hosting the extension API server (communicating over HTTPS, defaulting to port `443`). If `spec.service` is `nil`, the `GroupVersion` is handled locally by `kube-apiserver`'s normal handler chain.
- **TLS verification**: Extension communication uses HTTPS only. `spec.caBundle` carries the PEM-encoded CA bundle used to verify the extension server's serving certificate (falling back to system roots if omitted); `spec.insecureSkipTLSVerify` disables verification and is strongly discouraged outside development.

## 2. Discovery Priority Ordering and Latency Contract

- **`spec.groupPriorityMinimum` (required `int32`)**: Controls the minimum priority of the API group during client discovery (higher values sort first; ties break alphabetically by object name). Other versions in the same group can raise the group's effective priority.
- **`spec.versionPriority` (required `int32`, `> 0`)**: Orders versions _within_ a group from highest to lowest (`20` before `10`), breaking ties using Kubernetes version ordering (`GA > beta > alpha`, then major/minor version).
- **Discovery latency requirement**: Extension API servers must maintain low-latency networking with `kube-apiserver`; discovery requests are required to round-trip in **5 seconds or less** so cluster-wide API discovery does not stall.
- **Health reporting**: `status.conditions` surfaces readiness (e.g., `Available`) derived from probing the backing service endpoints and TLS handshake.

## 3. Primary Sources

- Kubernetes API Reference -- `APIService` (`apiregistration.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/apiregistration/api-service-v1/
- Kubernetes Documentation -- Kubernetes API Aggregation Layer: https://kubernetes.io/docs/concepts/extend-kubernetes/api-extension/apiserver-aggregation/
- Kubernetes Tasks -- Configure the Aggregation Layer: https://kubernetes.io/docs/tasks/extend-kubernetes/configure-aggregation-layer/
- **`spec.versionPriority` (required `int32`, `> 0`)**: Orders versions *within* a group from highest to lowest (`20` before `10`), breaking ties using Kubernetes version ordering (`GA > beta > alpha`, then major/minor version).
