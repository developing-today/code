---
title: "GCP Cloud Run Blackwell Worker Pools & GKE Agent Identity Playbook for `Fleet` (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# GCP Cloud Run Blackwell Worker Pools & GKE Agent Identity Playbook for `Fleet` (Starter)

> **Status**: `r1` starter draft seeded from [GCP Late-2026 Refresh](./gcp-cloud-run-worker-pools-blackwell-gpus-and-gke-137-138-agent-identity-2026-refresh.md).

## Goal
Define a cost-aware GCP workload routing matrix for `Fleet` and `Super`:
1. **Cloud Run Worker Pools + L4 / RTX PRO 6000 Blackwell GPUs** for bursty pull-queue and scale-to-zero GPU jobs (avoiding Direct VPC + Cloud NAT 30s+ cold-start penalties).
2. **GKE `1.37.3+` / `1.38`** with **Agent Identity GA**, **GCS FUSE v4.0 gRPC**, and declarative `enableNestedVirtualization` (ensuring all clusters are patched past `CVE-2026-126533` / `GCP-2026-095` and `GCP-2026-097`).
