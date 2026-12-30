# Research Supplement: Kubernetes WatchList / Streaming Lists (KEP-3157) (F502-F504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b379` / `F502-F504` (Track F)
- **Primary Sources**:
  - Kubernetes Documentation, _Kubernetes API Concepts (Streaming Lists / WatchList)_: https://kubernetes.io/docs/reference/using-api/api-concepts/
  - Kubernetes Blog, _Enhancing Kubernetes API Server Efficiency with API Streaming_ (December 17, 2024): https://kubernetes.io/blog/2024/12/17/kube-apiserver-api-streaming/
  - Kubernetes API Reference, _Event (`sendInitialEvents` / `k8s.io/initial-events-end`)_: https://kubernetes.io/docs/reference/kubernetes-api/core/event-v1/

## 1. Problem: Memory Spikes in Traditional `LIST + WATCH`

In the traditional Kubernetes informer pattern, a client performs a full `LIST` request and then opens a `WATCH` from the returned `resourceVersion`. Before sending the first byte of a `LIST` response, `kube-apiserver` must fetch objects from storage, deserialize them, convert/filter them, and serialize the full collection in memory. Under concurrent informers and large collections (for example, large Secrets), transient allocations spike faster than Go's garbage collector or API Priority and Fairness can throttle them, causing `kube-apiserver` OOM kills that cascade across HA control-plane replicas.

## 2. Protocol Mechanics (`KEP-3157`)

`WatchList` (first introduced in Kubernetes v1.27, beta in v1.32, stable and locked-on in v1.38) replaces the upfront `LIST` with a streaming watch served from the API server's watch cache:

- **Query Parameters**: The client sends `watch=true`, `sendInitialEvents=true`, and `allowWatchBookmarks=true`.
- **Synthetic Initial Stream**: The API server streams each existing object individually as a synthetic `ADDED` watch event, keeping server memory overhead bounded by the maximum single object size rather than the full collection size.
- **End-of-Initial-State Bookmark**: Once the initial snapshot is complete, the server sends a `BOOKMARK` event carrying the snapshot's `ResourceVersion` and the annotation `"k8s.io/initial-events-end": "true"`. Subsequent events on the same stream represent live mutations after that `ResourceVersion`.
- **Measured Impact**: In Kubernetes SIG Scalability synthetic tests scaling informers over large Secrets, enabling `WatchList` stabilized `kube-apiserver` memory around ~2 GB versus ~20 GB (~10x higher) with traditional `LIST`.

## 3. Architecture and Verification Notes

- Controllers and custom `client-go` informers adopting `WatchList` must buffer or stage synthetic `ADDED` events until the `"k8s.io/initial-events-end": "true"` bookmark arrives before marking their local cache as synced (`HasSynced`).
- Clients must still handle HTTP `410 Gone` watch expirations by clearing local cache state and restarting the streaming `WatchList` request cleanly.
  - Kubernetes Documentation, _Kubernetes API Concepts (Streaming Lists / WatchList)_: https://kubernetes.io/docs/reference/using-api/api-concepts/
  - Kubernetes Blog, _Enhancing Kubernetes API Server Efficiency with API Streaming_ (December 17, 2024): https://kubernetes.io/blog/2024/12/17/kube-apiserver-api-streaming/
  - Kubernetes API Reference, _Event (`sendInitialEvents` / `k8s.io/initial-events-end`)_: https://kubernetes.io/docs/reference/kubernetes-api/core/event-v1/
