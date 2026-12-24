# Research Supplement: Kubernetes KEP-5116 Streaming Encoding for LIST Responses

- **Batch / Cell**: `21513-b418` / Track F (`F553-F555`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [KEP-5116: Streaming Encoding for LIST Responses (kubernetes/enhancements)](https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/5116-streaming-response-encoding/README.md)
  - [Tracking Issue kubernetes/enhancements#5116](https://github.com/kubernetes/enhancements/issues/5116)
  - [Kubernetes v1.34 Release Announcement](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)

## 1. Problem Statement and Motivation

Prior to KEP-5116 (led by SIG API Machinery), `kube-apiserver` serialized full Kubernetes `LIST` responses into memory before writing them to the HTTP response stream. On clusters with large collections (such as thousands of 100 KB Custom Resources or ConfigMaps), buffering full serialized payloads caused sharp, unpredictable memory spikes in `kube-apiserver` while waiting for slow clients or controllers to drain the response. Administrators had to over-provision API server memory to absorb concurrent large `LIST` bursts.

## 2. Core Design Details

KEP-5116 introduces streaming collection encoders for both JSON and Protocol Buffers (Proto) so `kube-apiserver` encodes and streams individual collection items incrementally instead of allocating a monolithic serialized buffer for the entire `LIST` response:

- **Target Collection Types**:
  - Built-in `*List` API types (for example, `PodList` and `ConfigMapList`).
  - `UnstructuredList` for Custom Resource collections.
  - `runtime.Unknown` for Protocol Buffer type framing.
- **Chunked Gzip Compression (`deferredResponseWriter`)**:
  - Reworks gzip response handling so the server buffers only up to a size threshold before deciding whether to enable compression, then streams compressed chunks incrementally rather than buffering the whole uncompressed or compressed payload.
- **Wire-Compatibility Guardrails**:
  - Preserves Go JSON encoding edge cases, including strings containing invalid UTF-8 sequences without failing, the distinction between absent, present-but-null, and present-and-empty slices/maps, custom `MarshalJSON` implementations on built-in collection types, and raw byte fields.
  - Adds static analysis (`kubernetes#130216`) validating JSON and Proto struct tags across built-in `*List` types so streaming encoders stay wire-identical to standard reflection/marshaling encoders.

## 3. Graduation and Observed Performance Impact

- **Graduation**: Implemented as Beta and graduated to Stable (GA) in Kubernetes v1.34 (`kubernetes#132648`, `enhancements#5324`).
- **Scalability Benchmarks**: Reported stress tests against 10,000 100 KB objects in `enhancements#5116` showed substantial API server memory reductions (for example, ConfigMap `LIST` stress memory dropping from 122 GB to 18 GB, and Custom Resource `LIST` JSON stress memory dropping from 146 GB to 97 GB with CPU dropping from 11 cores to 7.45 cores).
- **Regression Guard**: Release-blocking scalability tests monitor `kube-apiserver` memory with `RV=0` (watch-cache-served) `LIST` workloads across JSON, Proto, CBOR, and YAML encodings to catch encoder memory regressions.

## 4. Relevance to `developing-today/code`

Streaming collection serialization with strict wire-compatibility checks and bounded-threshold compression directly informs high-throughput list/query endpoints and memory-bounded serialization pipelines in `developing-today/code`.

## 5. Verification Checklist for Integrator

- Verify all source URLs resolve and match the cited KEP-5116 specifications.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
