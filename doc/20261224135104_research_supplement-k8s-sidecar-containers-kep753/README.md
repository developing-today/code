# Research Supplement: Kubernetes KEP-753 -- Native Sidecar Containers

- **Track / Cells**: Track F (`F838-F840`)
- **Batch**: `21513-b634` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/753-sidecar-containers/README.md
- **Enhancement Tracking**: https://github.com/kubernetes/enhancements/issues/753

## Overview

Kubernetes KEP-753 (`SidecarContainers`, Alpha in v1.28, Beta in v1.29, GA/Stable in v1.33) introduces first-class lifecycle support for sidecar containers (such as service mesh proxies and telemetry/logging agents) declared alongside `initContainers` (`restartPolicy: Always`). Sidecar containers start during Pod initialization, remain running for the full lifetime of the Pod on a best-effort basis, and do not prevent batch Jobs from completing once primary containers exit.

## Startup Ordering and Resource Accounting

- Sidecar containers are interspersed with regular `initContainers`, allowing choreographed startup where a sidecar (for example a network proxy) becomes ready before subsequent init containers and main application containers start.
- A sidecar that never becomes ready blocks subsequent container startup in the same way an incomplete init container does.
- Because sidecars run concurrently with regular containers rather than exiting before them, Pod resource calculation accounts for running sidecars alongside regular containers instead of taking only `Max(Max(initContainers), Sum(containers))`.

## Termination Semantics

- When Pod termination begins, sidecars with `PreStop` hooks execute those hooks concurrently with regular containers as the Pod's termination grace period countdown starts.
- After the last primary container terminates, the kubelet sends `SIGTERM` to sidecar containers **serially in reverse startup order** (the last started sidecar receives `SIGTERM` first, and the first initialized sidecar terminates last), continuing as each exits.
- If the Pod's termination grace period expires before all sidecars exit, remaining containers receive `SIGTERM` followed by a fixed 2-second grace period before forced termination.
