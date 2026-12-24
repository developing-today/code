# Kubernetes KEP-2926 -- Job Mutable Scheduling Directives

- **Batch**: `21513-b532` (`code-producer-seat`, Track F, cells `F706-F708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Enhancement Proposal KEP-2926 ("Job Mutable Scheduling Directives", SIG Apps), `https://github.com/kubernetes/enhancements/tree/master/keps/sig-apps/2926-job-mutable-scheduling-directives`

## 1. Overview and Batch Queueing Motivation

Historically, Kubernetes `batch/v1` `Job` objects treated `spec.template` as strictly immutable after creation. While immutability protects running workloads from inconsistent Pod templates, it blocked higher-level batch queueing controllers (such as **Kueue**, Volcano, or custom multi-cluster admission controllers) from creating a `Job` in a suspended state (`spec.suspend: true`), waiting for quota or hardware availability (for example, specific GPU SKUs or spot-instance pools), and then injecting placement directives before unsuspending the Job.

**KEP-2926** (Alpha in v1.23, Beta in v1.24, GA in v1.27 via the `JobMutableNodeSchedulingDirectives` feature gate) relaxes this immutability rule strictly while a Job is suspended and has **never started** (`status.startTime == nil`).

## 2. Allowed Mutations and Preconditions

The API server validation allows mutating specific scheduling-related fields inside `job.spec.template` **only when both conditions hold**:

1. `job.spec.suspend == true` (both before and during the update, or transitioning from `true` to `false` in the same update request).
2. `job.status.startTime == nil` (the Job has never been unsuspended and started previously).

### Mutable `spec.template` Fields

| Field Path                                 | Purpose in Queueing / Batch Controllers                                                   |
| ------------------------------------------ | ----------------------------------------------------------------------------------------- |
| `spec.template.spec.nodeSelector`          | Pin admitted Job Pods to a selected node pool, architecture, or accelerator flavor.       |
| `spec.template.spec.affinity.nodeAffinity` | Inject dynamic zone/region or capacity-flavor node affinity rules.                        |
| `spec.template.spec.tolerations`           | Add taints/tolerations required to land on dedicated or preemptible batch nodes.          |
| `spec.template.metadata.labels`            | Attach admission metadata or topology labels (preserving Job controller selector labels). |
| `spec.template.metadata.annotations`       | Attach scheduler/autoscaler annotations (such as Cluster Autoscaler safe-to-evict hints). |
| `spec.template.spec.schedulingGates`       | Add or remove Pod scheduling gates prior to Job start (added alongside KEP-3521).         |

All other `spec.template.spec` fields (container images, resource requests/limits, command/args, volumes, serviceAccountName) remain **immutable**, and once `status.startTime` is set (even if the Job is later re-suspended), all scheduling directives become immutable again to prevent mixed-placement Pods within the same Job execution.

## 3. Atomic Admission Pattern (Suspend -> Mutate -> Unsuspend)

Queueing controllers such as Kueue combine mutation and unsuspension into a single optimistic-concurrency `UPDATE` or `PATCH` call:

1. User submits a `Job` with `spec.suspend: true` (or a mutating webhook sets `spec.suspend: true` on creation).
2. Controller evaluates cluster queues, cohorts, and flavor quotas, selecting a target capacity flavor (for example, `cloud.example.com/gpu-flavor: a100-spot`).
3. Controller updates `spec.template.spec.nodeSelector`, `tolerations`, and sets `spec.suspend: false` in one atomic API update against the Job's `resourceVersion`.
4. The `kube-controller-manager` Job controller observes `spec.suspend: false`, sets `status.startTime`, and creates Pods carrying the injected placement directives.

## 4. Operational Edge Cases

- **Re-Suspending After Start**: If a Job is unsuspended (creating Pods and populating `status.startTime`) and later suspended again (`spec.suspend: true`), subsequent attempts to mutate `nodeSelector` or `nodeAffinity` are rejected by API validation because `status.startTime != nil`.
- **Selector Integrity**: Mutating `spec.template.metadata.labels` must not remove or alter labels required by `job.spec.selector`, or API validation rejects the update.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify KEP-2926 URL (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-apps/2926-job-mutable-scheduling-directives`), and confirm GA release (v1.27) and mutable field list.
