---
title: "GCP Cloud Run Blackwell Worker Pools & GKE Agent Identity Playbook for `Fleet`"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# GCP Cloud Run Blackwell Worker Pools & GKE Agent Identity Playbook for `Fleet`

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [GCP Late-2026 Refresh](./gcp-cloud-run-worker-pools-blackwell-gpus-and-gke-137-138-agent-identity-2026-refresh.md)).

## Executive Assessment

Building a cost-aware GCP workload routing matrix for `Fleet` and `Super` requires correcting one critical architectural assumption from the `r1` draft: **Cloud Run GPU Worker Pools cannot autoscale and cannot scale to zero**—they bill for the entire instance lifecycle even while idle. Bursty scale-to-zero GPU jobs must therefore route to **Cloud Run Services or Jobs**, reserving **Cloud Run Worker Pools** (with L4 or fractional 0.5 RTX PRO 6000 Blackwell GPUs and `--no-gpu-zonal-redundancy`) strictly for steady, non-HTTP pull-queue workers. On **GKE `1.37.3+` / `1.38`**, **Agent Identity** delivers Pod-bound SPIFFE X.509 credentials and centralized OAuth auth management, but automatic mTLS bound-token retrieval is currently limited to Python and Java libraries—meaning Rust/Go `Fleet` agents must either use unbound tokens or implement 24-hour certificate reloading.

---

## 1. Verified Primary-Source Facts

### 1.1 Cloud Run Worker Pools & Blackwell / L4 GPUs

Per [Configure GPU for Cloud Run worker pools](https://docs.cloud.google.com/run/docs/configuring/workerpools/gpu) and [Configure GPU for Cloud Run services](https://docs.cloud.google.com/run/docs/configuring/services/gpu):

- **Supported GPU SKUs (driver `580.x.x` / CUDA `13.0`, mounted at `/usr/local/nvidia/lib64` via `LD_LIBRARY_PATH`)**:
  - **NVIDIA RTX PRO 6000 Blackwell (Full, 1 GPU)**: `96 GB` VRAM, minimum `20` CPU and `80 GiB` memory (`nvidia-rtx-pro-6000`). Regions: `us-central1` (Iowa), `europe-west4` (Netherlands), `asia-southeast1` (Singapore), `asia-south2` (Delhi).
  - **NVIDIA RTX PRO 6000 Blackwell (Fractional 0.5 GPU, Preview, GRID)**: `48 GB` VRAM, requires `10`, `12`, `14`, or `16` CPU and at least `40 GiB` memory (up to `4 GiB`/CPU). Regions: `us-central1` and `europe-west4` only (`gcloud beta run worker-pools deploy --gpu 0.5`, annotation `run.googleapis.com/launch-stage: BETA`).
  - **NVIDIA L4 (Full, 1 GPU)**: `24 GB` VRAM, minimum `4` CPU and `16 GiB` memory (`nvidia-l4`; fractional GPU not supported). Regions: `us-central1`, `us-east4`, `europe-west1`, `europe-west4`, `asia-southeast1`, `asia-south1` (invitation-only).
- **Scaling & billing constraints (critical)**:
  - **GPU worker pools cannot be autoscaled** and are billed for the entire instance lifecycle even when idle.
  - Default first-deployment quota (zonal redundancy **off**): `3,000` milliGPUs for `nvidia-rtx-pro-6000` (3 full or 6 fractional 0.5 GPUs) and `3` GPUs for `nvidia-l4`. Turning zonal redundancy off (`--no-gpu-zonal-redundancy`) lowers per-second GPU cost and accelerates quota approval, using best-effort zonal failover instead of reserved multi-zone capacity.
  - Container startup with an attached L4 or RTX PRO 6000 GPU completes in **~5 seconds** (per docs), with up to 1 GPU per container instance (attachable to only one container if sidecars are used).

### 1.2 GKE Agent Identity, GCS FUSE v4.0 gRPC, and December 2026 Security Bulletins

Per [About Agent Identity for GKE](https://docs.cloud.google.com/kubernetes-engine/security/about-agent-identity) and [Authenticate by using an agent identity in GKE](https://docs.cloud.google.com/kubernetes-engine/security/authenticate-agent-identity):

- **Minimum version & scope**: Requires GKE **`1.37.2-gke.1803000` or later** on **Linux node pools** (Windows Server unsupported) with Workload Identity Federation enabled.
- **Credentials & Pod annotations**:
  - `iam.gke.io/identity: "spiffe://<TRUST_DOMAIN>/*"` assigns a workload SPIFFE ID (`agents.global.org-<ORG_ID>.system.id.goog` or `agents.global.proj-<PROJECT_NUMBER>.system.id.goog`).
  - `iam.gke.io/inject-podcertificates: "true"` mounts a 24-hour X.509 certificate chain + kubelet-generated private key (`x509.credential-bundle.private-key.pem`) and root CA trust bundle (`<TRUST_DOMAIN>.spiffe-trust-bundle.pem`) under `/var/run/secrets/workload-spiffe-credentials/`.
  - `registry.gke.io/functional-type: "AGENT"` (label on Deployments only) + `iam.gke.io/spiffe-identity-type: "agent-identity"` (Pod annotation) auto-register workloads in **Agent Registry**.
- **Bound vs. unbound tokens & language limitations**:
  - Bound access tokens require mTLS with the Pod's X.509 cert and are fixed to the `https://www.googleapis.com/auth/cloud-platform` scope (no custom scopes).
  - Automatic bound token retrieval is currently supported **only** in **Python** (`google-auth >= 2.61.0`) and **Java** (`google-auth-library-oauth2-http >= 1.55.0`, GAX `>= 2.88.0`, BOM `>= 26.91.0`). Other languages (Rust, Go, Node) must set `GOOGLE_API_ENABLE_RUNTIME_BOUND_TOKEN=false` for unbound tokens or implement explicit mTLS cert reloading before the 24-hour rotation window (stale certs cause HTTP `401` / gRPC `UNAUTHENTICATED`).
  - Supports **Agent Identity auth manager** (3-legged OAuth for user delegation, 2-legged OAuth, API keys), **agent-to-agent ID tokens** (`format=full` with `cnf.x5t#S256`, `gcp_workload`, and `container` claims), and IAM **Principal Access Boundary (PAB)** policies.
- **Cloud Storage FUSE v4.0 gRPC**: Per [GKE 1.37 Changelog](https://docs.cloud.google.com/kubernetes-engine/docs/changelogs/1.37) and [GCS FUSE CSI Performance](https://docs.cloud.google.com/kubernetes-engine/docs/how-to/cloud-storage-fuse-csi-driver-perf), GKE **`1.37.3-gke.1094000+`** ships **Cloud Storage FUSE `v4.0.0` with gRPC enabled by default** (note: OSS Istio requires explicit sidecar config per [GCS FUSE Sidecar Docs](https://docs.cloud.google.com/kubernetes-engine/docs/how-to/cloud-storage-fuse-csi-driver-sidecar)).
- **Mandatory Security Patch Floors** ([GKE Security Bulletins](https://docs.cloud.google.com/kubernetes-engine/security-bulletins), [Cloud Customer Care Bulletins](https://docs.cloud.google.com/support/bulletins)):
  - **`GCP-2026-095`** (published 2026-12-10, `CVE-2026-126533`): metadata client path-segment validation vulnerability; patch clusters/nodes past December 2026 releases.
  - **`GCP-2026-097`** (published 2026-12-11): privilege escalation via node auto-provisioning / ComputeClass specifying a node IAM service account without verifying `iam.serviceAccounts.actAs`; requires patched control plane **plus** enabling GKE's opt-in service account permission check.

---

## 2. Vendor Claims vs. Unverified Benchmarks

- **Vendor claim (Google Cloud docs / blog)**: [Cloud Run RTX PRO 6000 Blog](https://cloud.google.com/blog/products/serverless/cloud-run-supports-nvidia-rtx-6000-pro-gpus-for-ai-workloads) and worker pool docs state ~5-second GPU container startup and seamless GCS volume mounting for large weights (e.g., Gemma 3 27B, Llama 3.1 70B). _Status_: Official vendor figures; actual cold-start time in `Fleet` depends on container image pull size, Direct VPC + Cloud NAT egress setup, and model weight load latency.
- **Unverified / Speculative**: Whether Direct VPC + Cloud NAT still incurs 30s+ cold-start penalties on Cloud Run GPU instances in `us-central1` when pulling weights from regional GCS via Private Google Access has **not** been benchmarked locally in `Fleet`.

---

## 3. Cost-Aware GCP Workload Routing Matrix for `Fleet` & `Super`

| Workload Pattern                                  | Target Runtime                    | GPU / Identity Configuration                                                                 | Key Guardrail                                                                                                           |
| ------------------------------------------------- | --------------------------------- | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Bursty / scale-to-zero inference (HTTP/webhook)   | **Cloud Run Services**            | `nvidia-l4` (24 GB) or `0.5` `nvidia-rtx-pro-6000` (48 GB, `--no-gpu-zonal-redundancy`)      | Avoid Direct VPC + Cloud NAT on hot startup path; use Private Google Access                                             |
| Steady pull-queue GPU worker (continuous backlog) | **Cloud Run Worker Pools**        | `0.5` or `1` `nvidia-rtx-pro-6000` (`--no-gpu-zonal-redundancy`)                             | No autoscaling—scale down/delete via external controller when queue is empty                                            |
| Autonomous AI agents calling GCP & 3P OAuth tools | **GKE `1.37.3-gke.1094000+`**     | **Agent Identity** (`iam.gke.io/inject-podcertificates: "true"`) + PAB policy + Auth Manager | Python/Java use bound mTLS tokens; Rust/Go set `GOOGLE_API_ENABLE_RUNTIME_BOUND_TOKEN=false` until SDKs add cert reload |
| High-throughput model/artifact reads on GKE       | **GKE `1.37.3+` + GCS FUSE v4.0** | Default gRPC protocol + same-region GCS bucket                                               | Verify Istio sidecar compatibility if service mesh is enabled                                                           |

---

## 4. Concrete Relevance to Platform Architecture

- **`Fleet`**: Enforce a cluster admission/compliance gate requiring GKE `>= 1.37.3-gke.1094000` (covering `CVE-2026-126533` / `GCP-2026-095`, GCS FUSE v4.0 gRPC, and Agent Identity), and enable GKE's opt-in `iam.serviceAccounts.actAs` ComputeClass check (`GCP-2026-097`) across all Autopilot and NAP-enabled Standard clusters.
- **`Super`**: Route interactive/bursty GPU inference through Cloud Run Services (scale-to-zero) and reserve Cloud Run Worker Pools strictly for sustained non-HTTP batch/queue drains; use Agent Identity PAB policies to isolate autonomous agent Pods from project-wide IAM blast radius.
- **`id`**: Map GKE Agent Identity SPIFFE IDs (`spiffe://<TRUST_DOMAIN>/...`) cleanly as verifiable external workload attestations alongside `id`'s local-first identity graph, without embedding long-lived GCP service account JSON keys.
- **Launchpad**: Codify `--no-gpu-zonal-redundancy` and `ValidatingAdmissionPolicy` checks for `iam.gke.io/inject-podcertificates: "true"` and `registry.gke.io/functional-type: "AGENT"` in Terraform/IaC modules.
- **Roc**: No direct language runtime impact; Rust/Roc CLI agents deployed on GKE should default to unbound Agent Identity tokens or validate 24-hour X.509 cert reload loops before enabling mTLS bound tokens.
