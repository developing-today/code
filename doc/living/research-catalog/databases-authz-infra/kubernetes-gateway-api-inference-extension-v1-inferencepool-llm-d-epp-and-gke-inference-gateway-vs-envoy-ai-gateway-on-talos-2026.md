# Kubernetes Gateway API Inference Extension `v1` (`InferencePool`, `InferenceObjective`, `llm-d` EPP) and GKE Inference Gateway vs. Envoy AI Gateway on Talos Linux (2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status:** Living Research Note (verified against primary documentation and engineering write-ups through December 2026)
- **Scope:** `inference.networking.k8s.io/v1` API surface, Endpoint Picker Protocol (EPP) over Envoy `ext-proc`, May 2026 `llm-d/llm-d-router` split, GKE Inference Gateway vs. self-hosted Envoy AI Gateway + `llm-d` on Talos Linux, security hardening, and portability economics.

## 1. Executive Summary

Standard L4/L7 Kubernetes load balancers route LLM inference traffic blindly (round-robin or least-connections), ignoring two realities of modern GPU serving: **KV-cache prefix locality** and **nonlinear prefill/decode queuing**. When long system prompts, shared RAG contexts, or multi-turn agent histories bounce across replicas, every cache miss forces redundant GPU prefill compute and inflates Time-to-First-Token (TTFT).

The **Kubernetes Gateway API Inference Extension** addresses this gap by introducing `InferencePool` (`inference.networking.k8s.io/v1`, graduated in `v1.0.0` in September 2025) as a first-class backend target for standard `HTTPRoute` objects, paired with an out-of-process **Endpoint Picker (EPP)** consulted per request via Envoy's External Processing (`ext-proc`) gRPC filter ([CloudRaft](https://www.cloudraft.io/what-is/gateway-api-inference-extension); [Google Cloud Docs](https://docs.cloud.google.com/kubernetes-engine/docs/concepts/about-gke-inference-gateway)).

For `developing-today/code` (`Fleet`, `Launchpad`, and self-hosted Talos Linux GPU/CPU clusters), three 2026 developments define the practical architecture:

1. **May 2026 Repository Split:** The upstream project moved the Endpoint Picker (`EPP`), `InferenceObjective` (which replaced the older alpha `InferenceModel` CRD), and `InferenceModelRewrite` into **`llm-d/llm-d-router`** ([CloudRaft](https://www.cloudraft.io/what-is/gateway-api-inference-extension)). Older tutorials pulling EPP manifests directly from the core inference extension repository are stale.
2. **Clean Portability Boundary:** The `InferencePool` / `InferenceObjective` CRDs, the lightweight Go `llm-d` EPP binary, and `vLLM --enable-prefix-caching` are portable across managed GKE and bare-metal Talos Linux clusters; only the cloud control plane, load balancer, IAM, and egress charges are GCP-specific ([Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)).
3. **Production Footguns Are Operational, Not Conceptual:** `failureMode` defaults to **`FailClose`** (making EPP a tier-one availability dependency), and disabling TLS via `--secure-serving=false` exposes plaintext `ext-proc` gRPC traffic unless strictly isolated with `ClusterIP`, `NetworkPolicy`, or service-mesh mTLS ([CloudRaft](https://www.cloudraft.io/what-is/gateway-api-inference-extension); [AKS Engineering Blog](https://blog.aks.azure.com/2026/06/29/llm-routing-on-aks)).

## 2. Core API Surface (`inference.networking.k8s.io/v1`) and Repository Split

The Gateway API Inference Extension keeps standard `Gateway` and `HTTPRoute` semantics intact and delegates model-serving replica selection to a dedicated backend abstraction.

| Resource / Component        | API Group / Repo (Late 2026)                              | Role in Request Path                                                                                                                                      | Key Operational Detail                                                                              |
| :-------------------------- | :-------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------- |
| **`InferencePool`**         | `inference.networking.k8s.io/v1` (GA `v1.0.0`, Sept 2025) | Represents a homogeneous pool of model-serving pods (e.g., `vLLM` replicas) referenced as an `HTTPRoute` `backendRef`.                                    | References the EPP service via `endpointPickerRef`; `failureMode` defaults to `FailClose`.          |
| **`InferenceObjective`**    | `llm-d/llm-d-router` (split May 2026)                     | Replaces alpha `InferenceModel`; declares workload criticality, priority bands, and latency/shedding objectives for traffic targeting an `InferencePool`. | Enables priority queueing and load shedding under GPU saturation rather than tail-latency collapse. |
| **`InferenceModelRewrite`** | `llm-d/llm-d-router` (split May 2026)                     | Rewrites logical model names in OpenAI-compatible request payloads to backend model or LoRA adapter identifiers.                                          | Decouples client model aliases from rolling backend deployments and adapter versions.               |
| **Endpoint Picker (`EPP`)** | `llm-d/llm-d-router` (Go binary)                          | Envoy `ext-proc` gRPC server that inspects request metadata/prefix hashes and returns the target pod IP to the gateway.                                   | Stateful in-memory prefix map; runs on CPU nodes with sub-2 ms routing overhead.                    |

### How the `ext-proc` Routing Loop Works

1. A client sends an OpenAI-compatible inference request (`POST /v1/chat/completions` or `/v1/completions`) to a Gateway API listener (`GKE Gateway`, `Envoy Gateway`, or `agentgateway`).
2. `HTTPRoute` matches the route and targets an `InferencePool` backend instead of a standard Kubernetes `Service`.
3. The data-plane proxy invokes the `InferencePool`'s configured **EPP** over Envoy `ext-proc` (gRPC).
4. EPP evaluates candidate pods in the pool across three primary signals ([Google Cloud Docs](https://docs.cloud.google.com/kubernetes-engine/docs/concepts/about-gke-inference-gateway)):
   - **Prefix-cache hit length:** Matches prompt prefixes against EPP's in-memory prefix map tracking which replicas computed which prefixes ([Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)).
   - **KV-cache utilization and pending queue depth:** Avoids hot-spotting a single cached replica that is already memory-bound or queue-saturated.
   - **Active or loadable LoRA adapter affinity:** Steers adapter-specific requests to pods that already hold the LoRA weights in HBM.
5. EPP returns the selected pod endpoint (or triggers priority queueing / load shedding per `InferenceObjective`), and the proxy streams the response directly from that GPU pod back to the client.

## 3. Three-Layer Traffic Architecture for Agentic & Multi-Model Workloads

As documented by the AKS engineering team in June 2026, routing agentic LLM traffic cleanly separates into **three distinct decisions** that should not be collapsed into a single monolithic proxy ([AKS Engineering Blog](https://blog.aks.azure.com/2026/06/29/llm-routing-on-aks)):

1. **Layer 1 — Content / Model Routing:** Deciding _which_ model or capability class should handle a prompt (e.g., RouteLLM or application-level model routers choosing between a small fast model and a frontier reasoning model).
2. **Layer 2 — Governance, Auth & Metering Gateway:** Enforcing JWT/API-key authentication, rate limits, token accounting, prompt guardrails, and provider failover (e.g., Envoy AI Gateway `v0.7.0` or `agentgateway v1.3.1`).
3. **Layer 3 — GPU-State Replica Placement (`InferencePool` + EPP):** Deciding _which GPU pod_ inside a specific model's pool has the warmest KV-cache prefix, lowest queue depth, and matching LoRA adapter.

Keeping Layer 2 and Layer 3 decoupled is especially valuable for `developing-today/code`: `id` / `AuthZ` policies and tenant rate limits stay at Layer 2, while GPU-aware scheduling stays inside `InferencePool` + EPP without leaking hardware telemetry into application auth code.

## 4. Statefulness, Failure Modes, and Tenant Fairness

### `FailClose` vs. `FailOpen` Availability Hazard

By default, `InferencePool` configures `failureMode: FailClose`: if the EPP gRPC service becomes unreachable or times out, the gateway **drops incoming requests** rather than routing blindly ([CloudRaft](https://www.cloudraft.io/what-is/gateway-api-inference-extension)). Switching to `FailOpen` allows the gateway to fall back to standard endpoint selection during an EPP outage, trading prefix-cache hit rate for availability.

Because `FailClose` is the default, teams adopting `InferencePool` must treat EPP as a **tier-one data-plane service** (multi-replica Deployment, `PodDisruptionBudget`, CPU resource guarantees, and tight readiness probes) or explicitly opt into `FailOpen` where degraded cache locality is preferable to a hard outage.

### In-Memory Prefix Map Statefulness

EPP maintains an **in-memory prefix map** recording which backend replicas recently computed which prompt prefixes ([Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)). Running multiple EPP replicas without sticky routing or shared/replicated prefix awareness dilutes cache-hit tracking after restarts or scale-out events; operators should account for warm-up transients during rolling EPP upgrades.

### Tenant Fairness (`x-llm-d-inference-fairness-id`)

The core Gateway API Inference Extension specification does **not** enforce per-tenant fairness on its own ([CloudRaft](https://www.cloudraft.io/what-is/gateway-api-inference-extension)). To prevent a single noisy tenant from monopolizing prefill capacity under contention, `llm-d`'s router adds an opt-in flow-control layer keyed on the **`x-llm-d-inference-fairness-id`** HTTP header. In multi-tenant deployments, Layer 2 (Envoy AI Gateway / `agentgateway`) should strip any client-supplied `x-llm-d-inference-fairness-id` header at ingress and stamp a verified tenant identifier derived from authenticated credentials.

## 5. GKE Inference Gateway vs. Self-Hosted Envoy AI Gateway + `llm-d` on Talos Linux

Both managed GKE and self-hosted Talos Linux clusters consume the exact same `InferencePool` / `InferenceObjective` manifests and `llm-d` EPP logic. The difference lies in control-plane operations, CRD installation ergonomics, and cloud egress economics.

| Dimension                                      | GKE Inference Gateway (Managed GCP)                                                                                                                                                                                                            | Self-Hosted Envoy AI Gateway + `llm-d` on Talos Linux                                                                                                                                                                                       |
| :--------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Gateway Data Plane**                         | Managed Google Cloud Load Balancer / GKE Gateway proxy                                                                                                                                                                                         | Envoy Gateway (`v1.8.1`) + Envoy AI Gateway (`v0.7.0`) + `llm-d` (`v0.7.0`) via `gateway.envoyproxy.io/gatewayclass-controller` ([`llm-d` Guide](https://github.com/llm-d/llm-d/blob/main/docs/infrastructure/gateway/envoy-ai-gateway.md)) |
| **Minimum Kubernetes**                         | Managed GKE cluster                                                                                                                                                                                                                            | Kubernetes `>= 1.32` ([`llm-d` Guide](https://github.com/llm-d/llm-d/blob/main/docs/infrastructure/gateway/envoy-ai-gateway.md))                                                                                                            |
| **Inference Gateway Fee**                      | `$0` additional gateway surcharge; pay only for underlying GCP resources ([Google Cloud Docs](https://docs.cloud.google.com/kubernetes-engine/docs/concepts/about-gke-inference-gateway))                                                      | `$0` software license (Apache-2.0 OSS stack)                                                                                                                                                                                                |
| **Surrounding Infra Cost (Dec 2026 Snapshot)** | GKE control plane `$0.10/hr`, GCLB `$0.025/hr + rules`, GCP egress `$0.08–$0.12/GB` (`~$100` per `1 TB/mo`), `a3-highgpu` H100 `~$3.20/GPU-hr` ([Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)) | Bare-metal H100 SXM5 `~$2.85/hr` (or owned homelab/colo GPUs) with no cloud egress markup ([Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/))                                                   |
| **Portability / Lock-In**                      | CRDs, EPP, and `vLLM` flags are portable; IAM/Workload Identity, GCLB, and egress are GCP-specific                                                                                                                                             | Fully portable across Talos Linux bare-metal, XCP-ng, and cloud K8s                                                                                                                                                                         |
| **CRD Install Gotcha**                         | Managed by GKE Gateway controller                                                                                                                                                                                                              | Large Gateway/AI Gateway CRDs hit Helm's annotation/secret size limit (`helm/helm#12277`), requiring the documented `helm template                                                                                                          | kubectl apply` workaround ([`llm-d` Guide](https://github.com/llm-d/llm-d/blob/main/docs/infrastructure/gateway/envoy-ai-gateway.md)) |

### Self-Hosted Reference Stack Sketch (Talos Linux, K8s `>= 1.32`)

Per the upstream `llm-d` Envoy AI Gateway guide ([`llm-d` Guide](https://github.com/llm-d/llm-d/blob/main/docs/infrastructure/gateway/envoy-ai-gateway.md)), the self-hosted deployment installs three OCI Helm layers (using `helm template | kubectl apply` where CRD sizes trigger `helm/helm#12277`):

```yaml
# Conceptual wiring: HTTPRoute -> InferencePool -> llm-d EPP -> vLLM pods
apiVersion: gateway.networking.k8s.io/v1
kind: HTTPRoute
metadata:
  name: llm-inference-route
  namespace: inference
spec:
  parentRefs:
    - name: envoy-ai-gateway
  rules:
    - backendRefs:
        - group: inference.networking.k8s.io
          kind: InferencePool
          name: qwen-70b-pool
          port: 8000
```

On Talos Linux, the EPP pods should be pinned to dedicated CPU worker nodes (separate from GPU nodes) with predictable network latency to both the Envoy Gateway pods and the `vLLM` (`--enable-prefix-caching`) pods.

## 6. Vendor-Reported Performance Benchmarks (Caveated)

> **Verification Note:** The figures below are **vendor-reported** benchmarks from Google Cloud and Spheron rather than independent third-party evaluations. Exact gains depend heavily on prompt-prefix reuse ratio, sequence length, concurrency, and KV-cache sizing.

| Source (Date)                                                                                                                                                      | Baseline vs. Tested Stack                                                        | Throughput                                            | TTFT                                                                                          | Other Reported Metrics                                                   |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- | :---------------------------------------------------- | :-------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------- |
| **[Google Cloud Blog](https://cloud.google.com/blog/products/containers-kubernetes/gke-inference-gateway-prefix-caching-accelerates-ai-inference)** (June 9, 2026) | Unnamed 3rd-party managed K8s vs. GKE Inference Gateway (`llm-d` prefix caching) | Mean output `6,042.05` -> `7,169.21` tok/s (`+15.7%`) | Mean `2,624.73 ms` -> `188.36 ms` (`-92.8%`)                                                  | Mean ITL `81.03 ms` -> `30.20 ms` (`-62.6%`)                             |
| **[Spheron](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)** (June 22, 2026; pricing updated Dec 19, 2026)                    | 2-replica 70B stack: Round-Robin vs. KV-Aware EPP                                | `840` -> `2,620` tok/s (`3.1x`)                       | p50 `3.1s` -> `0.38s` (`8.2x`); p95 `4.9s` -> `0.71s` (`6.9x`); p99 `6.2s` -> `1.2s` (`5.2x`) | GPU prefill util `71%` -> `9%` (`-62 pp`); EPP routing overhead `1.4 ms` |

The consistent signal across both reports is that prefix-cache-aware routing primarily eliminates **redundant prefill work**, compressing TTFT by an order of magnitude on shared-prefix workloads while keeping EPP's own decision latency around `~1–2 ms`.

## 7. Security & Hardening Checklist

1. **Never Expose Plaintext `ext-proc` (`--secure-serving=false`) Outside a Locked-Down Mesh:** Several upstream quickstarts disable TLS on EPP with `--secure-serving=false` to simplify local setup. As the AKS engineering write-up highlights ([AKS Engineering Blog](https://blog.aks.azure.com/2026/06/29/llm-routing-on-aks)), this leaves the gRPC `ext-proc` hop (which carries prompt prefixes and routing metadata) in plaintext. In production:
   - Keep the EPP Service strictly **`ClusterIP`** (never `NodePort` or `LoadBalancer`).
   - Enforce a **`NetworkPolicy`** (or Cilium `CiliumNetworkPolicy`) allowing ingress to the EPP gRPC port **only** from the Envoy Gateway / `agentgateway` pod selector.
   - Prefer enabling TLS on EPP or wrapping the hop in **Istio Ambient `ztunnel`** / **Cilium WireGuard** mTLS so prompt prefixes are encrypted in transit on the cluster network.
2. **Sanitize `x-llm-d-inference-fairness-id` at Layer 2:** Strip any external client-provided fairness header at the edge gateway and inject an authenticated tenant ID from JWT/OIDC claims so tenants cannot spoof priority or evade fairness queues.
3. **Guard Against `FailClose` Cascading Outages:** Configure multi-replica EPP with a `PodDisruptionBudget`, anti-affinity across CPU nodes, and explicit `ext-proc` timeout budgets; evaluate `FailOpen` for non-critical dev/staging pools.
4. **Separate Gateway Upgrade Cycles from GPU Pod Restarts:** Keep Envoy Gateway / Envoy AI Gateway CRDs managed via GitOps (`helm template | kubectl apply` or Flux/Argo server-side apply) to avoid `helm/helm#12277` failures during upgrades.

## 8. Recommendations for `developing-today/code` (`Fleet`, `Launchpad`, Talos Linux)

- **Standardize on `InferencePool` (`inference.networking.k8s.io/v1`) as the Portable Contract:** Author `Fleet` / `Launchpad` inference manifests against `InferencePool` + `InferenceObjective` from `llm-d/llm-d-router` so the same YAML deploys onto GKE (using GCP credits when bursting) and onto self-hosted Talos Linux bare-metal GPU nodes without rewriting routing specs.
- **Pair with Envoy Gateway + Cilium / Istio Ambient on Talos:** Reuse the Envoy Gateway (`v1.8+`) and Cilium / Istio Ambient mTLS patterns already documented in this catalog to satisfy the `ext-proc` transport encryption and `NetworkPolicy` requirements cleanly.
- **Keep Multi-Model Governance at Layer 2:** Terminate auth, rate limiting, and `x-llm-d-inference-fairness-id` header stamping at Envoy AI Gateway / `agentgateway`, leaving `llm-d` EPP focused strictly on KV-cache, queue-depth, and LoRA-adapter placement.

## 9. Related Catalog Articles (Verified Siblings)

- [Envoy Gateway 1.6 to 1.9.1 & AI Gateway (2025–2026): CVE-2026-47775, SDS Timeout, Ext-Authz, and Policy Merging vs. Cilium & Istio on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Istio Ambient 1.32 `ztunnel` and `agentgateway` vs. Cilium 1.20 Gateway API and SPIRE on Talos](./istio-ambient-132-ztunnel-and-agentgateway-vs-cilium-120-gateway-api-and-spire-on-talos-2026.md)
- [Cilium 1.18 to 1.20 & Tetragon 1.8 (2025–2026): eBPF Gateway API, ExternalAuth, TCPRoute, Multi-Pool IPAM & Stateful Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Kubernetes 1.36 to 1.38: DRA, CGO-Free Kubelet, and Gateway API](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Kubernetes DRA, PodGroup Workload Claims, and Kueue Gang Scheduling](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
- [GCP Cloud Run (2025–2026): Worker Pools GA, Blackwell RTX PRO 6000 GPUs, Direct VPC vs. Cloudflare Containers and Talos K8s](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)
- [Talos Linux 1.15 Hypervisor TPM Lock and Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)

## 10. Verified Primary Sources

1. [CloudRaft — Gateway API Inference Extension: InferencePool and EPP](https://www.cloudraft.io/what-is/gateway-api-inference-extension)
2. [Google Cloud Docs — About GKE Inference Gateway powered by `llm-d`](https://docs.cloud.google.com/kubernetes-engine/docs/concepts/about-gke-inference-gateway)
3. [Google Cloud Blog — GKE Inference Gateway prefix caching accelerates AI inference (June 9, 2026)](https://cloud.google.com/blog/products/containers-kubernetes/gke-inference-gateway-prefix-caching-accelerates-ai-inference)
4. [Spheron — GKE Inference Gateway: KV-Cache-Aware LLM Routing Explained (June 22, 2026; pricing updated Dec 19, 2026)](https://www.spheron.network/blog/gke-inference-gateway-kv-cache-aware-llm-routing/)
5. [AKS Engineering Blog — Routing agent traffic is really three decisions (June 29, 2026)](https://blog.aks.azure.com/2026/06/29/llm-routing-on-aks)
6. [`llm-d` Documentation — Envoy AI Gateway Infrastructure Guide](https://github.com/llm-d/llm-d/blob/main/docs/infrastructure/gateway/envoy-ai-gateway.md)
