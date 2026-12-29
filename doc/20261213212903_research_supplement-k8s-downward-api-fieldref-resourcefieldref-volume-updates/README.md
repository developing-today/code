# Research Supplement: Kubernetes Downward API -- `fieldRef`, `resourceFieldRef` & Volume Updates

- **Batch**: `21513-b127` (`code-producer-seat`)
- **Track / Cells**: Track F (`F166`-`F168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes exposing Pod and container metadata without coupling workloads to the Kubernetes API server from [Kubernetes Documentation: Expose Pod Information to Containers Through Files](https://kubernetes.io/docs/tasks/inject-data-application/downward-api-volume-expose-pod-information/) and [Pod v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Environment Variables vs `downwardAPI` Volumes

- **Two Projection Channels**: Kubernetes exposes Pod/container metadata through the Downward API via either **environment variables** or **`downwardAPI` volume files** (or a `DownwardAPIProjection` inside a `projected` volume).
- **`fieldRef` (`ObjectFieldSelector`)**: Projects Pod-level metadata such as `metadata.name`, `metadata.namespace`, `metadata.labels`, and `metadata.annotations` into files (e.g., `/etc/podinfo/labels` formatted as `key="value"` lines). Unlike environment variables (which are frozen at container startup), `downwardAPI` volume files reflect live updates when Pod labels or annotations change.
- **`resourceFieldRef` (`ResourceFieldSelector`)**: Projects container resource requests/limits (e.g., `limits.cpu`, `limits.memory`, `requests.cpu`) formatted with an optional `divisor` (default `1`, meaning whole CPU cores or bytes; e.g., `divisor: 1m` outputs millicores).

### 2.2 The `subPath` Live-Update Restriction

- **No Updates Under `subPath`**: As Kubernetes explicitly warns, **a container mounting a Downward API volume using `subPath` will NOT receive Downward API updates** when Pod metadata changes, because kubelet atomic symlink swaps on the volume directory do not propagate through bind-mounted `subPath` files.

## 3. Architecture & Operational Guardrails

| Hazard                                                                      | Root Cause                                                                                           | Guardrail                                                                                                                  |
| --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Stale Pod labels/annotations never refreshing inside running containers     | Mounting a `downwardAPI` volume with `volumeMounts[].subPath` or reading metadata only from env vars | Mount the `downwardAPI` volume as a directory (without `subPath`) and re-read or watch the mounted files for live metadata |
| Application thread-pool / JVM / Go `GOMAXPROCS` over-sizing on shared nodes | Reading host `/proc/cpuinfo` instead of container cgroup/Downward API limits                         | Project `limits.cpu` via `resourceFieldRef` (or read cgroup v2 CPU quota) so worker pools match allocated Pod limits       |
| Unnecessary Kubernetes API server RBAC surface                              | Granting Pods `get`/`watch` on `pods` just to read their own labels, namespace, or resource limits   | Use the Downward API to inject self-metadata locally with zero API server credentials or client coupling                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Expose Pod Information to Containers Through Files -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/inject-data-application/downward-api-volume-expose-pod-information/)
- [Pod v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Stale Pod labels/annotations never refreshing inside running containers | Mounting a `downwardAPI` volume with `volumeMounts[].subPath` or reading metadata only from env vars | Mount the `downwardAPI` volume as a directory (without `subPath`) and re-read or watch the mounted files for live metadata |
  | Application thread-pool / JVM / Go `GOMAXPROCS` over-sizing on shared nodes | Reading host `/proc/cpuinfo` instead of container cgroup/Downward API limits | Project `limits.cpu` via `resourceFieldRef` (or read cgroup v2 CPU quota) so worker pools match allocated Pod limits |
  | Unnecessary Kubernetes API server RBAC surface | Granting Pods `get`/`watch` on `pods` just to read their own labels, namespace, or resource limits | Use the Downward API to inject self-metadata locally with zero API server credentials or client coupling |
