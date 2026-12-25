# OpenTelemetry Collector: Kubernetes Events Receiver (`k8seventsreceiver`)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b213` / Track G (`G280`-`G282`)
- **Primary Reference**: OpenTelemetry Collector Contrib, _Kubernetes Events Receiver README_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8seventsreceiver/README.md`).

## 1. Purpose and Core Watch Configuration

The `k8seventsreceiver` (`k8s_events`) watches the Kubernetes API server and emits new (`ADDED`) and updated (`MODIFIED`) Kubernetes Events as OpenTelemetry log records (`DELETED` watch events are excluded).

Key optional configuration settings:

- **`auth_type` (default `serviceAccount`)**: Selects Kubernetes API authentication mode -- `serviceAccount` (in-cluster pod token), `kubeConfig` (local `~/.kube/config`), or `none`.
- **`namespaces` (default: all namespaces)**: Explicit list of namespaces to continuously watch for events.
- **`kube_api_qps` (default `5`)** and **`kube_api_burst` (default `10`)**: Client-side Kubernetes API rate-limiting parameters; raise both together if collector logs report client-side throttling warnings.

## 2. High Availability and `resourceVersion` Persistence

- **Leader Election (`k8s_leader_elector`, default `none`)**: Integrates with the `k8sleaderelector` extension so only one collector replica actively watches and emits events in multi-replica deployments.
- **Checkpoint Persistence (`storage`, default `none`)**: Persists the latest Kubernetes `resourceVersion` after processing each watch event via a configured storage extension (e.g., `file_storage`), allowing restarts to resume without re-emitting historical events.
- **Volume Topology Trade-Offs**:
  - **Network-attached `ReadWriteMany` volumes**: Recommended for HA deployments with `k8s_leader_elector`, enabling seamless failover across nodes while retaining the persisted `resourceVersion`.
  - **Block `ReadWriteOnce` volumes**: Suitable for single-replica graceful restarts, but discouraged with multi-node leader election due to 30-90 second volume detach/reattach delays on node failure.
  - **Node-pinned `hostPath` / local PVs**: Lose access to persisted checkpoints if the pod is rescheduled to another node.

## 3. Event Deduplication (`dedup_interval`)

- **`dedup_interval` (default `0`)**: Throttles `MODIFIED` watch events per Event UID (`ADDED` events are always emitted; single-fire events do not occupy cache entries):
  - `0`: Emit every `MODIFIED` event (no throttling).
  - Positive duration (e.g., `5m`): Emit the first `MODIFIED` per UID, then drop subsequent `MODIFIED` events until the interval elapses.
  - Negative duration (e.g., `-1s`): Drop all `MODIFIED` events.
- **In-Memory Cache Retention**: Per-UID deduplication state is held in memory with a non-configurable entry TTL of `dedup_interval + 5m`, reset on every emit. Because dedup state is **not** persisted across collector restarts or leader-election failovers, throttling is best-effort after failover.

## 4. Spec-Gen and Verification Implications

- Telemetry pipeline specs using `k8s_events` should explicitly distinguish durable `resourceVersion` checkpointing (`storage` + `ReadWriteMany`) from ephemeral in-memory `dedup_interval` throttling so downstream consumers remain idempotent across leader failovers.
- **Primary Reference**: OpenTelemetry Collector Contrib, *Kubernetes Events Receiver README* (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8seventsreceiver/README.md`).
