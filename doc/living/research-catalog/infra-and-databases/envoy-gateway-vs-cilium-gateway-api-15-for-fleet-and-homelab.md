---
slug: envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab
title: "Choosing Envoy Gateway vs. Cilium Gateway API 1.5 for Fleet & Homelab Post-Ingress-NGINX"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-gateway-api-15-ingress-nginx-march-2026-retirement-and-envoy-vs-cilium-2026.md
---

# Choosing `Envoy Gateway` vs. `Cilium` `Gateway API 1.5` for `Fleet` & Homelab Post-`Ingress-NGINX`

## Starter Summary

Evaluates [`Envoy Gateway` (decoupled CNI, open-source OIDC/rate-limiting) vs. `Cilium` eBPF `Gateway API 1.5`](kubernetes-gateway-api-15-ingress-nginx-march-2026-retirement-and-envoy-vs-cilium-2026.md) for replacing retired `Ingress-NGINX` across `Fleet` and `Talos Linux` homelab clusters.

## Key Questions for `r2` Promotion

1. **Blast Radius vs. Footprint**: Compare running `Cilium` CNI (kube-proxy replacement) + decoupled `Envoy Gateway` for L7 vs. all-in-one `Cilium`.
2. **Cloudflare Tunnel Interop**: Verify `HTTPRoute` + `cloudflared` ingress ergonomics.

## Primary Citations

- [Kubernetes Blog — `Ingress-NGINX` Retirement & `Gateway API 1.5` (Feb 27, 2026)](https://kubernetes.io/blog/2026/02/27/ingress-nginx-before-you-migrate/)
