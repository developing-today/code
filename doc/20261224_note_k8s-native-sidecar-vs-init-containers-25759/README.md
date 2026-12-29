# Note — Kubernetes native sidecar containers vs init containers (#25759)

Refs #25759, #21513. Primary source: Kubernetes docs, _Sidecar Containers_
(https://kubernetes.io/docs/concepts/workloads/pods/sidecar-containers/) and
_Init Containers_ (https://kubernetes.io/docs/concepts/workloads/pods/init-containers/).
Related in-tree supplement: `doc/20261218185403_research_supplement-k8s-sidecar-containers/`.

## Comparison

| Dimension         | Run-to-completion init container                                                                               | Native sidecar (`initContainers` + `restartPolicy: Always`)                                                                                                                                |
| ----------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Declaration       | `spec.initContainers`, no `restartPolicy`                                                                      | `spec.initContainers` with container-level `restartPolicy: Always` (beta 1.29, GA 1.33)                                                                                                    |
| Lifecycle         | Runs to exit 0, then never again; failure retries per Pod `restartPolicy`                                      | Long-running; restarted independently on exit/failure, regardless of Pod `restartPolicy: Never/OnFailure`                                                                                  |
| Start ordering    | Sequential in manifest order; each must complete before the next starts; all complete before `spec.containers` | Sequential in manifest order; only needs to reach _started_ (passing `startupProbe` if set) before the next init container / main containers start                                         |
| Probes            | No startup/readiness/liveness probes                                                                           | Full probe support; `readinessProbe` contributes to Pod readiness, `livenessProbe` restarts just the sidecar                                                                               |
| Completion / Jobs | Blocks Pod start until done; Pod cannot complete until it exits                                                | Does not block Pod/Job completion: once all regular containers exit, kubelet terminates sidecars so the Pod can reach `Succeeded`                                                          |
| Shutdown          | Already exited                                                                                                 | Terminated after regular containers, in **reverse** `initContainers` order, so proxies/log shippers stay up while the app flushes; force-killed if `terminationGracePeriodSeconds` expires |

## Shutdown behaviour in detail

1. Kubelet sends preStop + SIGTERM to regular `spec.containers` and waits.
2. Only after they exit does it terminate native sidecars, reverse-order.
3. Grace-period expiry force-terminates both classes.

This removes the two classic `spec.containers` sidecar defects: startup races
(app starts before its proxy) and Jobs hanging forever on a sidecar that
never exits.

## Selection guidance

- **Log/metric shippers, proxies (Envoy/Istio), service-mesh agents:** native
  sidecar. They must be up before the app, stay up while it drains, report
  readiness, and not block Job completion.
- **One-shot setup** (schema migration gate, config render, volume seeding,
  dependency wait): plain init container. Completion-before-start is exactly
  the guarantee wanted, and probes would be meaningless.
- **Neither:** a helper that must outlive the app or serve other Pods belongs
  in its own Deployment/Service, not in the Pod at all.
- Pre-1.29 clusters lack native sidecars; the fallback (sidecar in
  `spec.containers` + lifecycle hooks) reintroduces both defects above —
  prefer upgrading over emulating.
