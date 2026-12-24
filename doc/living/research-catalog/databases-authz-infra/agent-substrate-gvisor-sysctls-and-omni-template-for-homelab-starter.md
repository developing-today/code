# Agent Substrate gVisor Sysctls & Omni Template for Homelab (Starter Draft)

- **Slug**: `agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter`
- **Category**: Bare-Metal Kubernetes & Sandboxed Agent Runtimes
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Sidero Omni Bare-Metal Infrastructure Providers & KubeCon NA 2026 Agent Substrate (gVisor Suspend/Resume) on Talos 1.14+](./sidero-omni-bare-metal-providers-and-agent-substrate-gvisor-on-talos-114-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Stand up a 3-node Talos `1.14+` / Omni cluster template for high-density gVisor AI agent sandboxes:

1. **Mandatory Talos Patches**: Apply `user.max_user_namespaces: "11255"`, `proxy_arp`/`proxy_ndp` + raised `gc_thresh1/2/3`, and ControlPlane `KubeServiceAccountConfig` `issuerURL: https://kubernetes.default.svc`.
2. **Suspend/Resume Benchmark**: Validate sub-second memory + volume + rootfs snapshot resume on warm `WorkerPool` nodes for `super`/`fleet` tool sandboxes.
