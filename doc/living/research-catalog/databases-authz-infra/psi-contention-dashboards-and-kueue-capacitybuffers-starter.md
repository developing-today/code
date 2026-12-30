# Starter Draft: Kubelet PSI Contention Dashboards & Kueue CapacityBuffers for Homelab & Fleet GPU Clusters

- **Slug**: `psi-contention-dashboards-and-kueue-capacitybuffers-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Kubernetes Kueue v0.21 + Karpenter v1.14 `CapacityBuffers` & Linux PSI Resource Contention Telemetry (2026)](./kueue-karpenter-capacitybuffers-and-psi-contention-2026.md)

## Open Questions to Verify in Next Pass

1. **Talos `v1.15` PSI Prometheus Scrape**: Verify `/metrics/cadvisor` exposes pod-level CPU/memory/I/O PSI counters on Talos `v1.15.0` and build a simple Grafana alert distinguishing node contention (Run B) from CFS limit throttling (Run C).
2. **Kueue `KEP-5133` Beta Tracking**: Track when capped `CapacityBuffers` and standardized node-ready conditions land in Kueue + Karpenter.
