# Research Supplement: Kubernetes KEP-24 -- AppArmor Support (`securityContext.appArmorProfile`)

- **Batch**: `21513-b472` (`code-producer-seat`, Track F, cells `F625-F627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Documentation, _Configure a Security Context for a Pod or Container_ (`https://kubernetes.io/docs/tasks/configure-pod-container/security-context/`)
  - Kubernetes v1.31 Release Blog, _Kubernetes v1.31: Elli_ (`https://kubernetes.io/blog/2024/08/13/kubernetes-v1-31-release/`)
- **Supporting Reference**: Kubernetes Well-Known Labels, Annotations and Taints (`https://v1-33.docs.kubernetes.io/docs/reference/labels-annotations-taints/`)

## 1. Overview and Lifecycle

Kubernetes KEP-24 (SIG Node) promoted AppArmor support from legacy pod annotations to a first-class API field (`securityContext.appArmorProfile`), introducing the field in Kubernetes v1.30 and graduating AppArmor support to **GA (stable) in Kubernetes v1.31**. AppArmor restricts individual program capabilities on Linux nodes using mandatory access control (MAC) profiles loaded into the kernel.

Before Kubernetes v1.30, AppArmor profiles were configured via container annotations; starting in v1.30, workloads are recommended to migrate to the typed `appArmorProfile` field on pod or container `securityContext`.

## 2. API Schema: `AppArmorProfile`

The `appArmorProfile` field accepts an `AppArmorProfile` object with two fields:

- **`type`** (required when `appArmorProfile` is specified):
  - `RuntimeDefault`: Applies the container runtime's default AppArmor profile.
  - `Unconfined`: Disables AppArmor confinement for the container.
  - `Localhost`: Applies a pre-loaded custom AppArmor profile on the node, named by `localhostProfile`.
- **`localhostProfile`** (conditional):
  - **MUST only be set** when `type` is `Localhost`.
  - Names the pre-configured profile loaded on every node where the Pod may be scheduled.

## 3. Admission and Node-Support Semantics

Kubernetes distinguishes between an **explicit** `RuntimeDefault` and an **omitted** `appArmorProfile`:

1. **Explicit `RuntimeDefault`**: If `containers[*].securityContext.appArmorProfile.type` is explicitly set to `RuntimeDefault`, the Pod **will not be admitted** onto a Node where AppArmor is disabled.
2. **Omitted `appArmorProfile`**: When `appArmorProfile.type` is unset, the effective default is still `RuntimeDefault` on AppArmor-enabled nodes, **but** if the scheduled Node has AppArmor disabled, the Pod is still admitted without AppArmor confinement.
3. **Custom `Localhost` profiles**: Because pods can be scheduled across eligible nodes, cluster operators must pre-load custom profiles onto all target nodes before scheduling pods referencing `localhostProfile`.

## 4. Relevance to Spec Generation and Policy Validation

For Kubernetes manifest schema and policy-engine tests (`developing-today/code`):

- Validate that `localhostProfile` is rejected whenever `type != Localhost` and required when `type == Localhost`.
- Model the admission difference between explicit `type: RuntimeDefault` (hard requirement on node AppArmor) and omitted `appArmorProfile` (best-effort default).
- Flag deprecated AppArmor annotations in favor of `securityContext.appArmorProfile` on clusters running Kubernetes v1.30+.
