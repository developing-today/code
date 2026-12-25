# Kubernetes Init Containers: Sequential Execution, Effective Resources, and Restart Semantics

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track F (`F403`-`F405`)
- **Primary Sources**:
  - Kubernetes Documentation, _Init Containers_: https://kubernetes.io/docs/concepts/workloads/pods/init-containers/
  - Kubernetes API Reference, _Pod v1_: https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/

## 1. Execution Model & Distinction from Sidecars

`spec.initContainers` defines specialized initialization containers that run **before** any regular `spec.containers` (application containers) start:

- **Strict sequential completion**: Kubelet initializes Pod networking and volumes, then executes init containers one by one in array order. Each init container MUST exit with code `0` before the next init container begins. Only after all regular init containers succeed do application containers start in parallel.
- **Status reporting**: Progress is surfaced in `.status.initContainerStatuses` (e.g., `Init:0/2`, `PodInitializing`).
- **Immutability**: Init containers cannot be added or removed on a running Pod, and regular init containers do not support `livenessProbe`, `readinessProbe`, or `startupProbe` (unlike native sidecar init containers configured with `restartPolicy: Always`, which start before app containers and keep running alongside them).

## 2. Effective Pod Resource Requests & Limits

Because regular init containers run sequentially and terminate before application containers launch, Kubernetes does **not** add init container resources on top of application container sums:

- **Effective init request/limit**: For each resource type (`cpu`, `memory`, `ephemeral-storage`, etc.), Kubernetes takes the **maximum** request (and maximum limit) across all regular init containers.
- **Effective Pod request/limit**: For scheduling and quota accounting, the Pod's effective request (and limit) for each resource is `max(sum(app containers), max(init containers))` (plus any native sidecar init containers that stay running concurrently).
- This ensures a memory-intensive migration or artifact-unpack init container gets scheduled on a node with sufficient headroom without permanently reserving that peak on top of steady-state app containers.

## 3. Restart Semantics, Idempotency, and Security Isolation

- **Failure handling**: If an init container fails (non-zero exit), kubelet retries it according to the Pod's `restartPolicy` (repeatedly for `Always` or `OnFailure`; fails the Pod immediately for `Never`).
- **Idempotency requirement**: Because kubelet may re-run all init containers if the Pod sandbox is recreated or restarted, every init container MUST be **idempotent** (safe to run multiple times against shared `emptyDir` or PersistentVolumes).
- **Least-privilege separation**: Init containers can carry setup tooling (e.g., `pg_isready`, `git`, schema migrators) and mount setup-only volumes or security contexts to populate a shared volume, keeping the main application container image minimal and free of bootstrap privileges.

## 4. Verification Checklist for Pod & Workload Specs

- Ensure every init container script/binary is idempotent across retries and Pod restarts.
- Check whether a high-memory init container silently raises the Pod's effective scheduling request above the sum of its app containers.
- Confirm `restartPolicy: Never` Pods (such as Jobs) account for init container failures terminating the Pod rather than retrying indefinitely.
  - Kubernetes Documentation, _Init Containers_: https://kubernetes.io/docs/concepts/workloads/pods/init-containers/
  - Kubernetes API Reference, _Pod v1_: https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/
