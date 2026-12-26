# OpenTelemetry Collector `k8sobjectsreceiver`: Pull vs. Watch Modes, Selectors, and `resourceVersion` Checkpointing

- **Track / Cells**: Track G (`G397`-`G399`)
- **Batch / Seat**: `21513-b301` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [opentelemetry-collector-contrib: `k8sobjectsreceiver` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8sobjectsreceiver/README.md)

## 1. Collection Modes: `pull` vs. `watch`

`k8sobjectsreceiver` collects arbitrary Kubernetes API objects (such as `events`, `pods`, `deployments`, or CRDs) from the API server and emits them into the OpenTelemetry **logs** pipeline. Each entry under `objects` selects either `pull` or `watch` mode:

| Mode    | Kubernetes API Mechanism                                                                                               | Key Controls                                                                                                                                             |
| ------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pull`  | Periodic `LIST` calls on a configured cadence (`interval` default `1h`, or per-object `objects[*].interval` override). | Supports `initial_delay` (must be `<` resolved pull interval) to stagger large cluster-wide list bursts across objects.                                  |
| `watch` | Long-lived `WATCH` stream emitting real-time change events.                                                            | Supports `exclude_watch_type` (`ADDED`, `MODIFIED`, `DELETED`, `BOOKMARK`, `ERROR`) and starting `resource_version` (performs an initial list if unset). |

## 2. Filtering, API Group Selection, and Error Handling

- **Selectors & Namespace Scope**: Filter collected objects using `label_selector`, `field_selector`, `namespaces` (defaults to all namespaces), and `exclude_namespaces` (regex-based; note that newly created namespaces matching an exclude regex require a Collector restart).
- **Disambiguating API Groups (`group`)**: When a resource name exists in multiple API groups (for example, `events` in core `v1` vs. `events.k8s.io/v1`), `k8sobjectsreceiver` selects the first discovered group by default unless `group` is explicitly pinned.
- **`error_mode`**: Controls missing-resource/API failure handling via `propagate` (default; surfaces error to Collector), `ignore` (logs and continues), or `silent` (continues without logging).
- **Auth Modes (`auth_type`)**: Supports `serviceAccount` (default), `kubeConfig`, or `none`.

## 3. `resourceVersion` Persistence and Storage Topology Caveats

When paired with a storage extension, `k8sobjectsreceiver` persists the processed `resourceVersion` after each watch event so restarts resume cleanly without replaying duplicate events (pull-mode objects are unaffected):

- **Avoid Node-Pinned Storage (`hostPath` / Local PV)**: Ties the Collector Pod to a single node; if that node fails or the Pod reschedules elsewhere, the checkpoint is inaccessible.
- **Avoid `ReadWriteOnce` Block Volumes with Multi-Node Leader Election**: Volume detach/reattach across nodes after a node failure can take 30--90 seconds, stalling failover; reserve RWO block PVs for single-replica graceful-restart deployments or use shared/replicated checkpoint storage.
  | Mode | Kubernetes API Mechanism | Key Controls |
  | --- | --- | --- |
  | `pull` | Periodic `LIST` calls on a configured cadence (`interval` default `1h`, or per-object `objects[*].interval` override). | Supports `initial_delay` (must be `<` resolved pull interval) to stagger large cluster-wide list bursts across objects. |
  | `watch` | Long-lived `WATCH` stream emitting real-time change events. | Supports `exclude_watch_type` (`ADDED`, `MODIFIED`, `DELETED`, `BOOKMARK`, `ERROR`) and starting `resource_version` (performs an initial list if unset). |
