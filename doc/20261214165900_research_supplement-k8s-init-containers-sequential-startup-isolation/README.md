# Research Supplement: Kubernetes Init Containers -- Sequential Startup & Image Isolation

- **Batch**: `21513-b166` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F217`-`F219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Init Containers](https://kubernetes.io/docs/concepts/workloads/pods/init-containers/), detailing how init containers differ from regular application containers and sidecar containers, how kubelet schedules their sequential execution, and how separate images and filesystem views reduce application attack surface.

## 2. Sequential Run-to-Completion Lifecycle (`F217`)

- **Ordered initialization**: Init containers are declared under `.spec.initContainers` (with status tracked in `.status.initContainerStatuses`) and always run to completion before any application containers start.
- **Strict barrier semantics**: When a Pod specifies multiple init containers, kubelet runs them one by one in declaration order. Each init container must exit successfully before the next one begins; only after every init container completes does kubelet launch the Pod's application containers in parallel.
- **Distinction from sidecar containers**: Unlike sidecar containers (which start before main app containers and continue running alongside them), standard init containers terminate prior to main workload startup.

## 3. Resource Sharing, Volumes & Filesystem Isolation (`F218`)

- **Shared Pod environment, isolated images**: Init containers share the Pod's network namespace and CPU/memory envelope, and can exchange prepared configuration or artifacts with application containers via shared Pod volumes without interacting directly with running app processes.
- **Least-privilege filesystem views**: Because init containers use separate images and volume mounts, they can hold setup-only utilities (`sed`, `awk`, `python`, `dig`) or mount sensitive bootstrap configuration that the main application container image neither bundles nor mounts.

## 4. Startup Precondition Gating & Observability (`F219`)

- **Blocking app startup until dependencies are ready**: Init containers provide a declarative barrier to wait for upstream services or databases before starting the main container, avoiding brittle retry loops inside the application binary.
- **Pod status visibility**: During initialization, `kubectl get` surfaces incremental progress directly in the Pod status column (for example, `Init:0/2`), making stuck preconditions immediately distinguishable from application crash loops.

## 5. Actionable Engineering Takeaways

1. **Keep app images minimal by offloading setup tooling to init containers**: Avoid bloating production application images with shells or diagnostic CLI tools required only during bootstrap.
2. **Make init containers idempotent**: If a Pod restarts or an init container retries, re-running its setup step against a shared volume must leave state consistent.
3. **Separate bootstrap access from runtime access**: Mount bootstrap-only configuration strictly into the init container and write only the sanitized runtime output to a shared volume for the app container.

## 6. References

- [Kubernetes Documentation: Init Containers](https://kubernetes.io/docs/concepts/workloads/pods/init-containers/)
