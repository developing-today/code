# Track F Supplement (F82-F84): Kubernetes Pod Security Admission (PSA) -- Profiles, Modes & Version Pinning

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F82`, `F83`, `F84`
- **Created**: 2026-12-12T13:35:00Z

## 1. Scope & Motivation

Pod Security Admission (PSA -- GA since Kubernetes v1.25, replacing the removed
`PodSecurityPolicy` API) is a built-in admission controller that enforces the
three standardized Kubernetes Pod Security Standards (`privileged`, `baseline`,
and `restricted`) via simple namespace labels. Combining independent `enforce`,
`audit`, and `warn` modes with explicit minor-version pinning enables safe,
incremental workload hardening without surprise breakages during cluster
upgrades.

## 2. Security Profiles, Modes & Namespace Labels (`F82`)

| Dimension           | Values / Labels                                                                                                                                                                                                                                | Control-Plane Behavior                                                                                                |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **Security Levels** | `privileged` (unrestricted), `baseline` (blocks known privilege escalations), `restricted` (hardening best practices: `runAsNonRoot: true`, `allowPrivilegeEscalation: false`, `capabilities.drop: ["ALL"]`, `seccompProfile: RuntimeDefault`) | Applied to every Pod created in the labeled namespace                                                                 |
| **`enforce` Mode**  | `pod-security.kubernetes.io/enforce: <level>`                                                                                                                                                                                                  | Rejects violating **Pods** at admission                                                                               |
| **`audit` Mode**    | `pod-security.kubernetes.io/audit: <level>`                                                                                                                                                                                                    | Allows the resource but attaches an audit annotation to the API server audit log                                      |
| **`warn` Mode**     | `pod-security.kubernetes.io/warn: <level>`                                                                                                                                                                                                     | Allows the resource and returns a user-facing warning to clients (e.g., `kubectl`)                                    |
| **Version Pinning** | `pod-security.kubernetes.io/<mode>-version: v1.XX` (or `latest`)                                                                                                                                                                               | Pins policy checks to a specific Kubernetes minor version so cluster upgrades do not tighten enforcement unexpectedly |

Critical admission behavior:

- **Pods vs. Higher-Level Controllers (`Deployment`/`Job`)**: `warn` and
  `audit` evaluate workload controllers (`Deployment`, `StatefulSet`, `Job`) at
  submission time, whereas `enforce` rejects **only the Pod** objects created
  by the controller. Setting `warn` to at least the `enforce` level ensures
  `kubectl apply` surfaces violations immediately rather than silently failing
  inside the ReplicaSet's `FailedCreate` events.

Primary references:

- Kubernetes Official Docs -- Pod Security Admission: https://kubernetes.io/docs/concepts/security/pod-security-admission/
- Kubernetes Official Docs -- Enforce Pod Security Standards with Namespace Labels (`--dry-run=server`, version pinning): https://kubernetes.io/docs/tasks/configure-pod-container/enforce-standards-namespace-labels/
- Kubernetes Official Docs -- Apply Pod Security Standards at the Namespace Level: https://kubernetes.io/docs/tutorials/security/ns-level-pss/

## 3. Common Rollout Pitfalls (`F83`)

- **Leaving `enforce-version: latest` Across Cluster Upgrades**: Unpinned
  `latest` automatically adopts tighter rules on the next Kubernetes minor
  upgrade, potentially blocking Pod recreation during node drains.
- **Enabling `enforce` Without `warn` at the Same Level**: Violating
  Deployments succeed on `kubectl apply` and stall invisibly at the ReplicaSet
  layer until someone inspects `kubectl describe rs`.
- **Non-Numeric `USER app` Under `restricted`**: `runAsNonRoot: true` requires
  a numeric UID (in the image `USER` or Pod `runAsUser`); named-only users
  cannot be verified as non-root by the kubelet and fail container startup.

## 4. Namespace Hardening Guidelines for ID (`F84`)

1. **Preview Label Changes With `--dry-run=server` Before Enforcing**: Run
   `kubectl label --dry-run=server --overwrite ns <ns> pod-security.kubernetes.io/enforce=baseline`
   to list every existing non-compliant Pod without mutating cluster state.
2. **Enforce `baseline` While Warning & Auditing `restricted` (Pinned to Cluster
   Minor Version)**: Use `enforce: baseline` + `warn: restricted` + `audit:
restricted` with explicit `v1.XX` version labels as the migration bridge to
   full `restricted` enforcement.
3. **Standardize Container Images on Numeric Non-Root UIDs & `RuntimeDefault`
   Seccomp**: Bake numeric `USER` directives and drop `ALL` Linux capabilities
   in base images and Helm/Kustomize templates so new services pass `restricted`
   from day one.
   | Dimension | Values / Labels | Control-Plane Behavior |
   | --- | --- | --- |
   | **Security Levels** | `privileged` (unrestricted), `baseline` (blocks known privilege escalations), `restricted` (hardening best practices: `runAsNonRoot: true`, `allowPrivilegeEscalation: false`, `capabilities.drop: ["ALL"]`, `seccompProfile: RuntimeDefault`) | Applied to every Pod created in the labeled namespace |
   | **`enforce` Mode** | `pod-security.kubernetes.io/enforce: <level>` | Rejects violating **Pods** at admission |
   | **`audit` Mode** | `pod-security.kubernetes.io/audit: <level>` | Allows the resource but attaches an audit annotation to the API server audit log |
   | **`warn` Mode** | `pod-security.kubernetes.io/warn: <level>` | Allows the resource and returns a user-facing warning to clients (e.g., `kubectl`) |
   | **Version Pinning** | `pod-security.kubernetes.io/<mode>-version: v1.XX` (or `latest`) | Pins policy checks to a specific Kubernetes minor version so cluster upgrades do not tighten enforcement unexpectedly |
   restricted`with explicit`v1.XX` version labels as the migration bridge to
