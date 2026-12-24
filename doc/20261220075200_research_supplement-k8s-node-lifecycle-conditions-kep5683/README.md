# Research Supplement: Kubernetes Node Lifecycle Conditions (KEP-5683)

- **Batch**: `21513-b433` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F574-F576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://kubernetes.io/blog/2026/09/09/kubernetes-v1-37-node-lifecycle-conditions/ (Kubernetes v1.37, September 2026; KEP-5683, Node Lifecycle Working Group / SIG Node / SIG Apps)

## 1. Purpose and Scope

KEP-5683 introduces a standardized vocabulary of well-known `NodeConditionType` constants in Kubernetes v1.37 so cluster operators, node controllers, and external maintenance/autoscaling tools can communicate node lifecycle transitions consistently instead of relying on ad-hoc annotations or custom taints.

## 2. Well-Known Node Lifecycle Conditions

Kubernetes v1.37 reserves five well-known `NodeConditionType` names:

| Condition Type                   | Semantic Role                                               |
| -------------------------------- | ----------------------------------------------------------- |
| `DrainInProgress`                | Indicates the node is currently being drained of workloads. |
| `Drained`                        | Indicates the node drain has completed.                     |
| `MaintenancePlanned`             | Signals upcoming scheduled maintenance on the node.         |
| `MaintenanceInProgress`          | Signals active maintenance is underway on the node.         |
| `GracefulNodeShutdownInProgress` | Indicates graceful node shutdown is currently executing.    |

Each condition follows standard Kubernetes `NodeCondition` status semantics:

- `True`: the lifecycle state is currently observed.
- `False`: the lifecycle state is not currently observed.
- `Unknown`: Kubernetes cannot determine whether the lifecycle state is active.

## 3. Rollout State in Kubernetes v1.37

- **Feature Gate**: `NodeLifecycleConditions` (Alpha in v1.37, disabled by default).
- **Initial No-Op Boundary**: In v1.37, enabling the gate reserves the well-known `NodeConditionType` constants without restricting which actors can set them, and no core Kubernetes component reads or acts on them yet. This establishes a shared schema first so SIG Node, SIG Apps, and external node-lifecycle controllers can converge on conventions before core behavioral integration.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Kubernetes v1.37 blog URL resolves and verify the five condition names and feature gate status against KEP-5683.
