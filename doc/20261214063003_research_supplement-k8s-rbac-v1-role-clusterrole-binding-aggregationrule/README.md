# Research Supplement: Kubernetes RBAC (`rbac.authorization.k8s.io/v1`) -- Bindings, Immutability & `aggregationRule`

- **Batch**: `21513-b145` (`code-producer-seat`)
- **Track / Cells**: Track F (`F190`-`F192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes Role-Based Access Control (`rbac.authorization.k8s.io/v1`) semantics -- additive rules, namespaced vs. cluster-wide binding scope, immutable `roleRef`, controller-managed `ClusterRole.aggregationRule`, and privilege-escalation prevention -- from the official [Kubernetes Using RBAC Authorization guide](https://kubernetes.io/docs/reference/access-authn-authz/rbac/) and [ClusterRole v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/rbac/cluster-role-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Four Additive Object Kinds & Binding Scope

- **Purely Additive Model**: RBAC rules grant permissions only; there are **no "deny" rules**.
- **`Role` vs. `ClusterRole`**: A `Role` always defines permissions within a single namespace. A `ClusterRole` is cluster-scoped and can cover cluster-scoped resources, non-resource URLs, or namespaced resources reusable across namespaces.
- **`RoleBinding` vs. `ClusterRoleBinding`**:
  - A `RoleBinding` can reference either a `Role` (in the same namespace) or a `ClusterRole` -- when referencing a `ClusterRole`, it grants those permissions **strictly within the `RoleBinding`'s namespace** (e.g., binding `cluster-admin` via a `RoleBinding` grants full control only inside that namespace).
  - A `ClusterRoleBinding` references a `ClusterRole` and grants permissions **across the entire cluster** (all namespaces).

### 2.2 Immutable `roleRef`, `aggregationRule` & Escalation Checks

- **Immutable `roleRef`**: Once a `RoleBinding` or `ClusterRoleBinding` is created, its `roleRef` cannot be changed; attempting to update `roleRef` fails validation and requires deleting and recreating the binding.
- **Aggregated `ClusterRole`s (`aggregationRule`)**: A control-plane controller watches `ClusterRole` objects that define `aggregationRule` label selectors and dynamically combines matching `ClusterRole`s into `.rules`. Any direct manual edits to `.rules` on an aggregated `ClusterRole` are **overwritten by the controller**.
- **Privilege-Escalation Guard**: A user can bind a `Role` or `ClusterRole` only if they already possess all permissions contained in that role (implicitly) or hold the explicit `bind` verb on that specific `Role`/`ClusterRole`.

## 3. Architecture & Operational Guardrails

| Hazard                                     | Root Cause                                                                                                                      | Guardrail                                                                                                                         |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Accidental cluster-wide admin grant        | Using `ClusterRoleBinding` instead of a namespaced `RoleBinding` when binding a reusable `ClusterRole` (like `edit` or `admin`) | Default to `RoleBinding` referencing a `ClusterRole` for namespace-scoped workloads; audit all `ClusterRoleBinding` objects in CI |
| GitOps apply failure on binding refactor   | Modifying `roleRef.name` or `roleRef.kind` in place on an existing `RoleBinding`/`ClusterRoleBinding`                           | Delete and recreate the binding (or use declarative replace/force-recreate hooks) whenever `roleRef` changes                      |
| Direct edits to `.rules` silently reverted | Patching `.rules` directly on a `ClusterRole` that has `aggregationRule` set (such as default `admin`/`edit`/`view`)            | Create a separate labeled `ClusterRole` matching the target's `aggregationRule` selector instead of editing `.rules` directly     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Using RBAC Authorization -- Kubernetes Documentation](https://kubernetes.io/docs/reference/access-authn-authz/rbac/)
- [ClusterRole (`rbac.authorization.k8s.io/v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/rbac/cluster-role-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Accidental cluster-wide admin grant | Using `ClusterRoleBinding` instead of a namespaced `RoleBinding` when binding a reusable `ClusterRole` (like `edit` or `admin`) | Default to `RoleBinding` referencing a `ClusterRole` for namespace-scoped workloads; audit all `ClusterRoleBinding` objects in CI |
  | GitOps apply failure on binding refactor | Modifying `roleRef.name` or `roleRef.kind` in place on an existing `RoleBinding`/`ClusterRoleBinding` | Delete and recreate the binding (or use declarative replace/force-recreate hooks) whenever `roleRef` changes |
  | Direct edits to `.rules` silently reverted | Patching `.rules` directly on a `ClusterRole` that has `aggregationRule` set (such as default `admin`/`edit`/`view`) | Create a separate labeled `ClusterRole` matching the target's `aggregationRule` selector instead of editing `.rules` directly |
