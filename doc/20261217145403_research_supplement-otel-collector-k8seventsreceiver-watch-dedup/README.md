# OpenTelemetry Collector `k8seventsreceiver`: Watch Streams, Storage Checkpointing, and Deduplication

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track G (`G400`-`G402`)
- **Primary Source**:
  - OpenTelemetry Collector Contrib, _Kubernetes Events Receiver (`k8seventsreceiver`)_: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8seventsreceiver/README.md

## 1. Purpose & Deployment Topology

Kubernetes API servers retain cluster `Event` objects for only a short window (typically one hour) before garbage collection. `k8seventsreceiver` watches Kubernetes `Event` resources across configured namespaces and emits them into an OpenTelemetry **logs** pipeline for long-term retention, alerting, and correlation.

- **Single-active cluster collector**: Because Events are cluster-scoped/namespace-scoped rather than node-local, `k8seventsreceiver` should run as a single-replica Deployment (never a DaemonSet) or as a multi-replica Deployment coordinated by **`k8s_leader_elector`** so only one active collector watches the API server at a time.

## 2. Core Configuration Parameters

- **`auth_type`** (default `serviceAccount`): Supports `serviceAccount`, `kubeConfig`, or `none` for authenticating to the Kubernetes API server.
- **`namespaces`** (default all namespaces / empty list): Restricts watches to an explicit list of namespaces when cluster-wide event collection is not desired.
- **`kube_api_qps`** (default `5`) & **`kube_api_burst`** (default `10`): Client-side rate-limiting controls for Kubernetes API requests; raise together if collector logs report client-side throttling warnings.
- **`k8s_leader_elector`** (default none): References a `k8sleaderelector` extension to coordinate active-standby failover across replicas without duplicate event emission.
- **`storage`** (default none): References a storage extension (such as `file_storage`) to persist the latest processed `resourceVersion` after each watch event so restarts resume cleanly without re-emitting prior events.

### Storage Volume Semantics for Checkpointing

- **Network-attached `ReadWriteMany` volumes**: Recommended when pairing `storage` with `k8s_leader_elector`, allowing any rescheduled or newly elected replica on another node to resume from the persisted `resourceVersion`.
- **Block `ReadWriteOnce` volumes**: Suitable for single-replica graceful restarts, but not recommended with multi-node leader election because detach/reattach delays (30--90 seconds) impede failover.
- **Node-pinned `hostPath` / local PV**: Ties the collector pod to a single node; rescheduling elsewhere loses checkpoint state.

## 3. Event Deduplication (`dedup_interval`)

`dedup_interval` (default `0`) throttles noisy `MODIFIED` watch notifications per Event UID (for example, repeated `CrashLoopBackOff` or failing readiness probe updates) while preserving recurrence count in `k8s.event.count`:

- **`0` (default)**: No throttling; every `MODIFIED` event is emitted.
- **Positive duration (e.g., `5m`)**: Emits the first `MODIFIED` event per UID and drops subsequent `MODIFIED` updates until the interval elapses.
- **Negative duration (e.g., `-1s`)**: Drops all `MODIFIED` events.
- `ADDED` events are always emitted, `DELETED` watch events are excluded, and the dedup cache only tracks UIDs that have produced a `MODIFIED` event.

## 4. Verification Checklist for Telemetry Pipeline Reviews

- Confirm `k8seventsreceiver` is never deployed as a DaemonSet without namespace/node partitioning.
- Verify `storage` + `k8s_leader_elector` deployments use `ReadWriteMany` persistence rather than `hostPath` or `ReadWriteOnce`.
- Tune `dedup_interval` and `kube_api_qps`/`kube_api_burst` for high-churn clusters to prevent log-volume spikes and API client throttling.
  - OpenTelemetry Collector Contrib, *Kubernetes Events Receiver (`k8seventsreceiver`)*: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8seventsreceiver/README.md
