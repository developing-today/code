---
slug: kubernetes-gateway-api-15-ingress-nginx-march-2026-retirement-and-envoy-vs-cilium-2026
title: "Kubernetes Gateway API 1.5 (Feb 27, 2026), Ingress-NGINX March 2026 Retirement & Envoy Gateway vs. Cilium eBPF Trade-Offs"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab.md
---

# `Kubernetes Gateway API 1.5` (Feb 27, 2026), `Ingress-NGINX` March 2026 Retirement & `Envoy Gateway` vs. `Cilium` eBPF Trade-Offs

## Summary

With Kubernetes officially retiring **`Ingress-NGINX` in March 2026** (halting all releases and security patches) and SIG Network shipping **`Gateway API 1.5`** on **February 27, 2026**, Kubernetes ingress has decisively shifted to role-oriented `Gateway`, `HTTPRoute`, and explicit cross-namespace `ReferenceGrant` resources—forcing platform teams to choose between **Envoy-native** (`Envoy Gateway`, `Istio`) and **CNI-coupled eBPF** (`Cilium`) data planes.

## Architecture & Evolution

- **Why `Gateway API` Replaced `Ingress`**:
  - Separates cluster-operator infrastructure (`GatewayClass`, `Gateway`) from application-team routing (`HTTPRoute`, `GRPCRoute`) with explicit `ReferenceGrant` handshakes for cross-namespace routing instead of annotation sprawl.
- **Implementation Trade-Offs in 2026**:
  - **`Envoy Gateway`**: 100% open-source core including native **OIDC and Rate Limiting** (no enterprise paywall, unlike Kong), strong standards conformance, and **decoupled from CNI upgrades** (upgrading your edge proxy never risks cluster-wide pod networking).
  - **`Cilium` Gateway API (`eBPF`)**: Unrivaled L4 eBPF forwarding performance and unified CNI observability, _but_ merges the ingress gateway into the cluster CNI—meaning gateway upgrades require high-risk CNI upgrades, and shared-agent L7 scaling/debugging is trickier.
  - **`Istio`**: Fastest control-plane reconciliation and integrated FIPS service mesh, with higher learning curve when you only need north-south ingress.
  - **`Kong`**: Rich API marketplace/portal features, but GUI/OIDC/analytics sit behind an enterprise paywall.

## Design Trade-Offs & Failure Modes

- **CNI Blast-Radius Coupling (`Cilium`)**: Running L7 Gateway API inside your CNI daemonset couples L7 proxy CVE patching to cluster-wide L3/L4 networking restarts.
- **Hidden `Ingress-NGINX` Behavior Traps**: Kubernetes SIG Network explicitly warned on Feb 27, 2026 that subtle `Ingress-NGINX` behaviors (path matching, header handling, snippets) do _not_ translate 1-to-1 to `Gateway API` without testing.

## Cross-Platform, Wasm & Android Implications

- Both `Envoy Gateway` and `Cilium` support `amd64`/`arm64` Linux nodes (including `Talos Linux` with kube-proxy replacement); Envoy also supports Wasm HTTP filters for custom edge auth/telemetry.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Ingress**: Choose between **[`Envoy Gateway` vs. `Cilium` `Gateway API 1.5` for `Fleet` & homelab](envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Ingress-NGINX` March 2026 retirement and `Gateway API 1.5` release (Feb 27, 2026) are verified from `kubernetes.io/blog/2026/02/27/ingress-nginx-before-you-migrate/`; `ReferenceGrant` cross-namespace model and `Envoy Gateway` vs. `Cilium` vs. `Istio` vs. `Kong` architectural trade-offs are verified from `dev.to` (Jan 27, 2026).

## Primary Citations

- [Kubernetes Blog — Before You Migrate: `Ingress-NGINX` March 2026 Retirement & `Gateway API 1.5` (Feb 27, 2026)](https://kubernetes.io/blog/2026/02/27/ingress-nginx-before-you-migrate/)
- [DEV Community — `Kubernetes Gateway API` in 2026: `Envoy Gateway`, `Istio`, `Cilium` & `Kong` (Jan 27, 2026)](https://dev.to/mechcloud_academy/kubernetes-gateway-api-in-2026-the-definitive-guide-to-envoy-gateway-istio-cilium-and-kong-2bkl)
