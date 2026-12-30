# Kubernetes KEP-5007: DRA Device Binding Conditions

- **Primary Source**: [Kubernetes KEP-5007](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5007-device-attach-before-pod-scheduled/README.md) and [Enhancement Tracking Issue #5007](https://github.com/kubernetes/enhancements/issues/5007) -- _DRA: Device Binding Conditions_ (SIG Scheduling; feature gate `DRADeviceBindingConditions`; Alpha in 1.35, Beta in 1.36, GA in Kubernetes 1.38)
- **Batch / Track**: `21513-b621` / Track F (`F820-F822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

Fabric-attached GPUs, dynamically reprogrammed FPGAs, and other disaggregated accelerators often require asynchronous hardware attachment or initialization before a Pod can run. Binding a Pod immediately before those devices are ready causes failed startups or stranded allocations. KEP-5007 introduces **readiness-aware binding** in Dynamic Resource Allocation (DRA) so `kube-scheduler` can defer Pod binding during the `PreBind` phase until an external device binding controller confirms the hardware is ready.

## 2. Core API and Scheduler Mechanics

1. **`BindingConditions` and `BindingFailureConditions`**:
   - DRA drivers declare `BindingConditions` and `BindingFailureConditions` on devices in `ResourceSlice` objects (propagated into `ResourceClaim` status), identifying which condition(s) signal readiness versus preparation failure.
2. **Readiness-Based Device Prioritization**:
   - When multiple candidate devices can satisfy a request, the scheduler prefers immediately usable devices (those with no `BindingConditions`, typically node-local hardware) over devices requiring asynchronous preparation (such as fabric-attached accelerators).
3. **`PreBind` Wait, Failure, and Timeout Handling**:
   - During `PreBind`, `kube-scheduler` waits for the external binding controller to update the `ResourceClaim` conditions (subject to configurable `BindingTimeout` plugin arguments).
   - If a `BindingFailureCondition` becomes true or the timeout expires, the scheduler aborts the binding cycle, clears the allocation on the `ResourceClaim` (releasing the device back to the `ResourceSlice` pool), and requeues the Pod for rescheduling.
4. **Rollout Ordering**:
   - Safe enablement activates `DRADeviceBindingConditions` first on `kube-apiserver`, then on `kube-scheduler`, followed by deploying the DRA driver publishing `BindingConditions` and the corresponding external binding controller.

## 3. Operational Takeaways

- **Hardware-Agnostic Async Attachment**: Decoupling scheduling commitment from hardware readiness via standard condition names supports FPGAs, fabric-attached GPUs, and deferred gang scheduling without hardcoding vendor logic into `kube-scheduler`.
- **Clean Failure Recovery**: Automatic allocation clearing on `BindingFailureCondition` or `BindingTimeout` prevents wedged Pods from holding scarce accelerators indefinitely.
