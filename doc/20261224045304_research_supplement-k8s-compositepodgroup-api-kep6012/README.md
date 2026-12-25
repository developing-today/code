# Kubernetes KEP-6012: CompositePodGroup API

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track F (`F814-F816`)
- Batch: `21513-b616` (`offset-producer-seat`)

## Overview

Kubernetes KEP-6012 (_CompositePodGroup API_, graduated to Beta in Kubernetes v1.38 under `scheduling.k8s.io/v1beta1`) extends Workload-Aware Scheduling (WAS) from flat single-level `PodGroup` objects to **multi-level hierarchical workloads** (such as `JobSet`, `LeaderWorkerSet`, or distributed AI training jobs with heterogeneous worker roles). Using a composite pattern, `CompositePodGroup` enables nested gang scheduling, multi-level topology constraints, and hierarchical preemption policies within `kube-scheduler`.

## API Structure & Lifecycle

1. **Hierarchy Representation**:
   - Extends the `Workload` API with `spec.compositePodGroupTemplates` alongside leaf `PodGroup` templates.
   - Replaces `PodGroupTemplateRef` with an optional `WorkloadRef` (naming the parent `Workload` and template) and introduces `ParentCompositePodGroupName` to link child `CompositePodGroup` or `PodGroup` objects to their parent `CompositePodGroup`.
   - Controllers (such as `JobSet`) compile the workload into a `Workload` object, instantiate the runtime hierarchy top-down from root `CompositePodGroup` to leaf `PodGroup` objects, and then create constituent Pods.
2. **Multi-Level Scheduling & Disruption Semantics**:
   - **Gang Quorum (`minGroupCount`)**: Supports composite gang scheduling where a mutable `minGroupCount` specifies the minimum number of child groups that must schedule together.
   - **Top-Down Topology Resolution**: Multi-level topology constraints are resolved top-down, ordered from least restrictive (broader domains like zone/block) at parent levels to most restrictive (tighter domains like rack/NVLink island) at child levels, confining child candidate placements within the parent's assumed domain.
   - **Disruption & Preemption (`disruptionMode`)**: Supports `single` (default; child groups may be preempted independently) and `all` (all-or-nothing eviction across the entire descendant subtree). Only lower-priority preemption units (Pods, `PodGroup`s, or `CompositePodGroup`s) can be chosen as victims.
3. **Runtime Validation & Garbage Collection**:
   - During scheduling cycles, `kube-scheduler` detects invalid hierarchy states (cycles, excessive depth, priority or `preemptionPolicy` divergence across the tree), immediately marks affected groups invalid via status `Conditions`, and skips scheduling their Pods to protect cluster stability.
   - The `PodGroupProtection` admission plugin adds a dedicated finalizer to newly created `CompositePodGroup`s, and the protection controller removes that finalizer only once a deletion timestamp is set and zero child groups remain.

## Engineering Takeaways

- Order hierarchical topology keys strictly from coarsest domain at the root `CompositePodGroup` to finest domain at leaf `PodGroup`s so top-down placement confinement succeeds without artificial unschedulability.
- Enforce uniform `priorityClassName` and `preemptionPolicy` across every node in a `CompositePodGroup` tree to pass both `kube-apiserver` / `workloadbuilder` validation and scheduler runtime checks.

## Primary Sources

- KEP-6012: CompositePodGroup API: https://www.kubernetes.dev/resources/keps/6012/
- Kubernetes Enhancements Tracking Issue #6012: https://github.com/kubernetes/enhancements/issues/6012
- Kubernetes v1.38 Blog -- Workload-Aware Scheduling Core Is Now Beta: https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/
