# Kubernetes Tunable `CrashLoopBackOff` (KEP-4603 / KEP-5593)

- **Batch**: `21513-b253` (`Track F`, cells `F334`-`F336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - KEP-4603: Tune `CrashLoopBackOff`: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4603-tune-crashloopbackoff/README.md
  - Kubernetes `CrashLoopBackOff` Feature Gates & Operational Guide: https://ajayautade.com/blog/kubernetes-crashloopbackoff
  - Tunable `CrashLoopBackOff` in Managed Clusters & Legacy DaemonSet Risks: https://dev.to/googlecloud/tunable-crashloopbackoff-in-gke-accelerating-aiml-recovery-and-eliminating-risky-node-hacks-1o6k

## 1. Motivation: Replacing Hardcoded 5-Minute Caps & Risky Node Hacks

Historically, `kubelet` enforced a hardcoded exponential backoff for restarting crashed containers: starting at **10s**, doubling on each failure (`10s -> 20s -> 40s -> 80s -> 160s`), and capping at **300s (5 minutes)**. For rapid CI/debugging loops and expensive AI/ML accelerator workloads waiting on transient dependencies, sitting idle for up to 5 minutes per retry wasted substantial compute and developer time -- driving teams toward fragile workarounds such as privileged `hostPID` / `hostPath` DaemonSets that mutated `kubelet` config files directly on nodes.

**KEP-4603** (and follow-on per-node tracking in **KEP-5593**) brings native, declarative `CrashLoopBackOff` tuning into `KubeletConfiguration`.

## 2. Feature Gates & `KubeletConfiguration`

| Feature Gate                             | Maturity                                     | Behavior                                                                                                                       |
| ---------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **`KubeletCrashLoopBackOffMax`**         | Beta (on by default since Kubernetes 1.35)   | Enables configuring `crashLoopBackOff.maxContainerRestartPeriod` per node in `KubeletConfiguration` within **`1s` to `300s`**. |
| **`ReduceDefaultCrashLoopBackOffDecay`** | Alpha (off by default since Kubernetes 1.33) | Changes cluster-wide defaults from `(10s initial, 300s max)` to **`1s` initial delay and `60s` maximum cap**.                  |

### Example `KubeletConfiguration`

```yaml
apiVersion: kubelet.config.k8s.io/v1beta1
kind: KubeletConfiguration
crashLoopBackOff:
  maxContainerRestartPeriod: "100s"
```

## 3. Operational Guardrails When Lowering Backoff Caps

Because container restarts are relatively heavy operations for `kubelet` and the container runtime (CRI sandbox/container teardown, image mount setup, log rotation, and API status updates), lowering `maxContainerRestartPeriod` requires pairing with active node guardrails:

1. **Monitor restart rates & `kubelet` overhead**: Track container restart counts alongside node CPU/memory allocatable utilization so persistently crashing pods do not starve healthy workloads on the same node.
2. **Pair with realistic health probes**: Configure `startupProbe` and `livenessProbe` timeouts generously enough for slow-starting containers so probes do not amplify tight restart loops.
3. **Eliminate host-mutating DaemonSets**: Prefer managed node-pool or declarative `KubeletConfiguration` settings over host-filesystem scripts, especially on GPU/TPU nodes where unexpected `kubelet` restarts can disrupt device plugins and accelerator drivers.
