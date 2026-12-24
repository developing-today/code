# Research Supplement: Kubernetes KEP-3902 -- Decouple Taint-Based Pod Eviction from Node Lifecycle Controller

- **Batch**: `21513-b397` (Track F, cells `F526-F528`)
- **Primary Source**: SIG Scheduling KEP-3902 specification (_Decouple Taint-based Pod Eviction from Node Lifecycle Controller_): <https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/3902-decoupled-taint-manager/README.md>

## 1. Architectural Split in `kube-controller-manager`

Through Kubernetes v1.27, `NodeLifecycleController` combined two distinct responsibilities: monitoring node conditions to apply `NoExecute` taints (`NotReady`, `Unreachable`) and executing `NoExecute` taint-based pod evictions via an embedded `NoExecuteTaintManager`. KEP-3902 refactors this into two independent controllers managed by `kube-controller-manager`:

- **`NodeLifecycleController`**: Monitors node health and applies `NotReady` and `Unreachable` taints.
- **`TaintEvictionController`**: Independently watches node and pod updates and executes `NoExecute` taint-based pod evictions (enabled as a separate controller starting in Kubernetes v1.29).

## 2. Feature Gating, Operations, and Trade-Offs

- **Feature Gate & Controller Selection**: Controlled by the `SeparateTaintEvictionController` feature gate in `kube-controller-manager`; operators can also disable `TaintEvictionController` independently via `--controllers` to plug in custom taint-eviction controllers.
- **Upgrade/Downgrade & Trade-Offs**: Because only `kube-controller-manager` is affected and a single leader runs eviction at a time, HA upgrades/downgrades do not introduce cross-component version skew. Decoupling introduces a small communication latency between taint application and pod eviction, which operators monitor via eviction latency and count metrics.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Kubernetes KEP-3902 URL resolves.
