# Research Supplement: Kubernetes Native Sidecar Containers

- **Batch**: `21513-b359` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F475`-`F477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Sidecar Containers_ -- https://kubernetes.io/docs/concepts/workloads/pods/sidecar-containers/

## 1. Declaration and Startup Ordering (`initContainers` + `restartPolicy: Always`) (F475)

Kubernetes native sidecar containers (beta in v1.29, GA in v1.33) are declared inside `spec.initContainers` with container-level **`restartPolicy: Always`** (solving the historical startup-race and Job-hanging defects of placing sidecars in `spec.containers`):

- **Ordered Startup**: The `kubelet` starts `initContainers` sequentially in manifest order.
  - A regular init container (`restartPolicy` omitted) must run to **completion (exit 0)** before the next init container starts.
  - A **sidecar init container (`restartPolicy: Always`)** only needs to reach **started** (and pass its `startupProbe`, if defined) before the `kubelet` proceeds to the next init container and eventually to regular `spec.containers` -- guaranteeing proxies (Envoy/Istio) and log shippers are up BEFORE main app containers start.
- **Full Probe Support**: Unlike regular init containers, native sidecars support `startupProbe`, `readinessProbe` (contributing directly to overall Pod readiness), and `livenessProbe` (restarting the sidecar independently regardless of Pod-level `restartPolicy: Never` or `OnFailure`).

## 2. Reverse-Order Shutdown and Job Completion Semantics (F476)

- **Do Not Block Pod/Job Completion**: When all regular `spec.containers` exit cleanly (e.g., in a `Job` or `CronJob`), the `kubelet` automatically terminates all running native sidecar containers so the Pod transitions cleanly to `Succeeded` instead of running forever.
- **Graceful Reverse-Order Termination**:
  1. First, `kubelet` sends `PreStop` + `SIGTERM` to all regular `spec.containers` and waits for them to exit.
  2. Only **after** all regular containers have terminated does `kubelet` terminate native sidecars in **reverse** of their `spec.initContainers` order -- ensuring outbound networking proxies and log forwarders remain alive while the main application flushes final traffic and logs.
  3. If `terminationGracePeriodSeconds` expires while regular containers are still stopping, `kubelet` force-terminates both regular and sidecar containers.

## 3. Resource Accounting and Spec-Gen Invariants (F477)

- **Effective Pod Resource Requests/Limits**: Because a native sidecar runs concurrently with regular containers (and with later init containers), Kubernetes computes effective Pod requests/limits as the maximum of:
  - Sum of all regular `containers` + sum of all native sidecars (`initContainers` with `restartPolicy: Always`), versus
  - For each regular init container `i`, `requests(init_i) + sum(requests(preceding sidecars))`.
- **Sidecar Lifecycle Test Targets**:
  1. Verify a regular container does not start until a preceding native sidecar's `startupProbe` succeeds.
  2. Verify a `Job` Pod with `pod.spec.restartPolicy: Never` and a native sidecar (`initContainer.restartPolicy: Always`) reaches `Succeeded` automatically after the main container exits `0`.
  3. Verify during Pod deletion that `SIGTERM` is delivered to the main container BEFORE the native sidecar receives `SIGTERM`.
  4. Verify a failing `readinessProbe` on a native sidecar marks the Pod `Ready=False` and removes it from `EndpointSlice` traffic.
- **Primary Source**: Kubernetes Documentation, _Sidecar Containers_ -- https://kubernetes.io/docs/concepts/workloads/pods/sidecar-containers/
