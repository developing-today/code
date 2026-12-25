# Research Supplement: Kubernetes KEP-3960 PreStop Sleep Action

- **Track / Cells**: Track F (`F541-F543`)
- **Batch**: `21513-b409` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [KEP-3960: Introducing Sleep Action for PreStop Hook](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/3960-pod-lifecycle-sleep-action/README.md)
  - [Kubernetes Enhancements Tracking Issue #3960](https://github.com/kubernetes/enhancements/issues/3960)
  - [Allow Zero Value for Sleep Action Tracking Issue #4818](https://github.com/kubernetes/enhancements/issues/4818)

## Overview

KEP-3960 introduces a native `Sleep` action (`PodLifecycleSleepAction`) for container `preStop` lifecycle hooks in Kubernetes. Before this enhancement, workloads needing a brief drain window during pod termination (while the Endpoint Controller removes the terminating pod from active service endpoints) commonly invoked `exec: ["sleep", "N"]`, which required a shell or `sleep` binary inside minimal or distroless container images.

## API Shape and Lifecycle Semantics

- **API Extension**: Extends `LifecycleHandler` with a `Sleep *SleepAction` field, where `SleepAction` specifies the sleep duration in seconds before container termination proceeds.
- **Execution Behavior**: When kubelet executes a `preStop` hook configured with `sleep`, the container continues running its application process while kubelet pauses termination for the configured number of seconds.
- **Early Container Exit**: If the container terminates or crashes before the sleep duration finishes, the sleep action is interrupted and pod deletion proceeds without waiting for the remaining sleep period.
- **Validation and Grace Period**: Validation rejects invalid negative durations and checks interaction with `terminationGracePeriodSeconds`; a duration of zero (graduated via `PodLifecycleSleepActionAllowZero`, issue #4818) returns immediately.

## Graduation Milestones

- **Alpha (v1.29)**: Opt-in via the `PodLifecycleSleepAction` feature gate on kubelet and kube-apiserver (code PR `kubernetes#119026`).
- **Beta (v1.30)**: Promoted to Beta via KEP PR `#4367` and code PR `kubernetes#122456`.
- **Stable / GA (v1.34)**: Graduated to GA via KEP PR `#5397` and code PR `kubernetes#132595` (after an initial v1.32 GA attempt was reverted due to a test flake).

## Specification and Design Takeaways

1. **Minimal-Image Portability**: Native lifecycle sleep removes the dependency on in-container binaries for graceful endpoint draining in distroless or scratch images.
2. **Bounded Termination Contracts**: Lifecycle hooks that defer shutdown must remain explicitly bounded by `terminationGracePeriodSeconds` and must abort cleanly if the target process exits early.
3. **Feature-Gate Compatibility**: Opt-in API fields that default to disabled preserve backward compatibility for existing `preStop` handlers during mixed-version cluster upgrades.
