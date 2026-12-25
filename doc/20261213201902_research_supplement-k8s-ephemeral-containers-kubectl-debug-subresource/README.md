# Research Supplement: Kubernetes Ephemeral Containers -- `pods/ephemeralcontainers` & `kubectl debug`

- **Batch**: `21513-b125` (`code-producer-seat`)
- **Track / Cells**: Track F (`F163`-`F165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the lifecycle restrictions, namespace-targeting behavior, and RBAC isolation of Kubernetes ephemeral containers from [Kubernetes Documentation: Ephemeral Containers](https://kubernetes.io/docs/concepts/workloads/pods/ephemeral-containers/) and [Pod v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Subresource-Only Mutation & Spec Restrictions

- **Troubleshooting Distroless Pods**: Stable since Kubernetes v1.25, ephemeral containers run temporarily inside an existing Pod to support live troubleshooting (e.g., via `kubectl debug`) when production images omit shells or diagnostic tools.
- **Subresource Isolation**: Ephemeral containers cannot be declared at Pod creation time and cannot be added via standard `pod.spec` updates (`kubectl edit` cannot add them). They must be added through the dedicated `pods/ephemeralcontainers` subresource, and once added they cannot be modified or removed from the Pod.
- **Disallowed `ContainerSpec` Fields**: Because ephemeral containers are for interactive inspection rather than hosting workloads, they **may not define `ports`, `livenessProbe`, `readinessProbe`, or `resources`** (Pod resource allocations remain immutable after scheduling).

### 2.2 `targetContainerName` & Least-Privilege RBAC

- **Namespace Targeting**: Setting `targetContainerName` runs the ephemeral container inside the namespaces (PID, IPC, etc.) of the named container in `PodSpec` (when supported by the container runtime), allowing inspection of the target container's process tree and `/proc` filesystem without restarting the Pod. If omitted, the ephemeral container uses the Pod-level namespaces.
- **Dedicated Access Control**: Separating `pods/ephemeralcontainers` from `pods` is a deliberate security boundary -- cluster administrators must explicitly grant `patch` (and typically `update`) on `pods/ephemeralcontainers` rather than giving debuggers broad Pod-spec mutation rights.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                     | Guardrail                                                                                                                                             |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Privilege escalation via ad-hoc debug containers          | Granting unrestricted `pods/ephemeralcontainers` `patch`/`update` across production namespaces | Scope `pods/ephemeralcontainers` RBAC to break-glass roles and enforce Pod Security Admission / `ValidatingAdmissionPolicy` on debug image registries |
| Unbounded CPU/memory contention during incident debugging | Ephemeral containers cannot set `resources` limits and share the node/Pod cgroup envelope      | Keep debug sessions short-lived, avoid heavy profiling dumps into node rootfs, and recycle debugged Pods afterward                                    |
| Empty `ps` view when debugging a container                | Omitting `targetContainerName` (`--target`) on Pods without `shareProcessNamespace: true`      | Pass `--target=<container>` with `kubectl debug` so the runtime joins the target container's PID namespace                                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Ephemeral Containers -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/workloads/pods/ephemeral-containers/)
- [Pod v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Privilege escalation via ad-hoc debug containers | Granting unrestricted `pods/ephemeralcontainers` `patch`/`update` across production namespaces | Scope `pods/ephemeralcontainers` RBAC to break-glass roles and enforce Pod Security Admission / `ValidatingAdmissionPolicy` on debug image registries |
  | Unbounded CPU/memory contention during incident debugging | Ephemeral containers cannot set `resources` limits and share the node/Pod cgroup envelope | Keep debug sessions short-lived, avoid heavy profiling dumps into node rootfs, and recycle debugged Pods afterward |
  | Empty `ps` view when debugging a container | Omitting `targetContainerName` (`--target`) on Pods without `shareProcessNamespace: true` | Pass `--target=<container>` with `kubectl debug` so the runtime joins the target container's PID namespace |
