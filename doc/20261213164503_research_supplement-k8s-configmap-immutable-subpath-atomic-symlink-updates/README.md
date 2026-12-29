# Research Supplement: Kubernetes `ConfigMap` -- `immutable: true`, `subPath` & Projection Updates

- **Batch**: `21513-b118` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F154`-`F156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes `v1` `ConfigMap` volume-projection update mechanics, `subPath` and environment-variable update limitations, and `immutable: true` cluster-scaling benefits from [Kubernetes Concepts: ConfigMaps](https://kubernetes.io/docs/concepts/configuration/configmap/), [Updating Configuration via a ConfigMap](https://kubernetes.io/docs/tutorials/configuration/updating-configuration-via-a-configmap/), and the [Kubernetes `ConfigMap` v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/config-map-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Automatic Volume Updates, Cache Delay & `subPath` / `env` Limitations

- **Eventual Volume Projection Updates**: When a `ConfigMap` mounted as a normal directory volume is updated, kubelet eventually projects the new keys atomically via symlink swaps. The total propagation delay can be as long as the **kubelet sync period + cache propagation delay**, where the cache strategy is configured by `configMapAndSecretChangeDetectionStrategy` (`Watch` default, `TTL`, or `Get` directly from the API server).
- **Environment Variables Do Not Auto-Update**: `ConfigMap` keys injected into container environment variables (`env[].valueFrom.configMapKeyRef` or `envFrom`) are evaluated only at container startup and require a pod restart to pick up changes.
- **`subPath` Volume Mounts Never Receive Updates**: A container mounting a single file from a `ConfigMap` using `volumeMounts[].subPath` **will not receive automatic ConfigMap updates** because the container bind-mounts the underlying file inode directly rather than following the volume directory's atomic symlink swap.

### 2.2 `immutable: true` & `optional` References

- **Immutable `ConfigMap`s**: Setting `immutable: true` locks `data` and `binaryData` permanently against edits (only object metadata can be modified) and cannot be reverted back to mutable without deleting and recreating the `ConfigMap`.
- **Control-Plane Performance Benefit**: Marking a `ConfigMap` immutable allows kubelet to stop watching it for changes, substantially reducing API-server watch load on large clusters while preventing accidental in-place config drift. Updating configuration then follows an immutable rollout pattern (creating a new versioned `ConfigMap` name and rolling the Deployment).
- **`optional` References**: Marking a `ConfigMap` volume or key reference `optional: true` allows the Pod to start even if the `ConfigMap` or key does not yet exist (mounting an empty directory or omitting the absent key until it is created).

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                 | Guardrail                                                                                                                |
| ----------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Live config reload silently never triggers inside container | Mounting a `ConfigMap` file with `volumeMounts[].subPath`                  | Mount the entire `ConfigMap` directory (without `subPath`) when expecting live kubelet updates, or trigger a pod rollout |
| API-server watch pressure and accidental live config drift  | Leaving thousands of static `ConfigMap`s mutable across large clusters     | Set `immutable: true` and roll out versioned `ConfigMap` names (e.g., content-hashed names via Kustomize/Helm)           |
| Stale configuration in running pods after `ConfigMap` edit  | Consuming `ConfigMap` values via `env` / `envFrom` without restarting pods | Use content-hashed `ConfigMap` names in Pod specs so every config change triggers a controlled Deployment rolling update |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [ConfigMaps -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/configuration/configmap/)
- [Updating Configuration via a ConfigMap -- Kubernetes Documentation](https://kubernetes.io/docs/tutorials/configuration/updating-configuration-via-a-configmap/)
- [`ConfigMap` v1 API Reference -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/core/config-map-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Live config reload silently never triggers inside container | Mounting a `ConfigMap` file with `volumeMounts[].subPath` | Mount the entire `ConfigMap` directory (without `subPath`) when expecting live kubelet updates, or trigger a pod rollout |
  | API-server watch pressure and accidental live config drift | Leaving thousands of static `ConfigMap`s mutable across large clusters | Set `immutable: true` and roll out versioned `ConfigMap` names (e.g., content-hashed names via Kustomize/Helm) |
  | Stale configuration in running pods after `ConfigMap` edit | Consuming `ConfigMap` values via `env` / `envFrom` without restarting pods | Use content-hashed `ConfigMap` names in Pod specs so every config change triggers a controlled Deployment rolling update |
