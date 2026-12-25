# Research Supplement: Kubernetes KEP-3178 -- Cleaning Up IPTables Chain Ownership

- **Track / Slice**: Track F (F640-F642)
- **Batch**: `21513-b483` (`offset-producer-seat`)
- **Base Commit**: `402ea62c4c2bc38c68dc1f11df9ec82a1bdf89ec`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes SIG Network, _KEP-3178: Cleaning up IPTables Chain Ownership_ ([kubernetes/enhancements#3178](https://github.com/kubernetes/enhancements/issues/3178)); Kubernetes Blog, _Kubernetes's IPTables Chains Are Not API_ ([kubernetes.io/blog/2022/09/07/iptables-chains-not-api](https://kubernetes.io/blog/2022/09/07/iptables-chains-not-api/))

## 1. Problem Statement

Historically, `kubelet` created a set of shared `iptables` chains in the `nat` and `filter` tables -- including `KUBE-MARK-DROP`, `KUBE-MARK-MASQ`, and `KUBE-POSTROUTING` -- even after `kubelet` itself stopped needing them and delegated dataplane rule management to `kube-proxy` or CNI plugins.

This split ownership caused two recurring operational problems:

1. **Implicit coupling to undocumented internals**: Third-party CNI plugins, network policies, and host scripts began jumping directly into `KUBE-MARK-MASQ` or `KUBE-MARK-DROP` as if Kubernetes-generated chains were a stable public API.
2. **Backend lock-in**: Keeping legacy `iptables` chain creation inside `kubelet` complicated migrations toward `nftables`, IPVS, or eBPF dataplanes where `iptables` chains should not exist at all.

## 2. KEP-3178 Scope and Lifecycle

KEP-3178 establishes clean ownership boundaries so `kubelet` stops creating unused `iptables` chains and `kube-proxy` avoids relying on legacy `KUBE-MARK-DROP` jumps for `LoadBalancerSourceRanges` and "no local endpoints" handling.

| Stage               | Feature Gate / Milestone                        | Key Changes                                                                                                                                                                                                          |
| ------------------- | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Alpha (v1.25)**   | `IPTablesOwnershipCleanup` (off by default)     | `kubelet` skips creating legacy `KUBE-MARK-DROP`, `KUBE-MARK-MASQ`, and `KUBE-POSTROUTING` chains when enabled; `kube-proxy` removes `KUBE-MARK-DROP` usage for `LoadBalancerSourceRanges` and local-endpoint drops. |
| **Beta (v1.27)**    | `IPTablesOwnershipCleanup` (enabled by default) | Cleanup behavior enabled by default; accompanying rule fixups in `kube-proxy` and `iptables-wrappers` heuristic updates.                                                                                             |
| **GA (v1.28)**      | `IPTablesOwnershipCleanup` graduated to Stable  | Chain ownership cleanup becomes standard behavior across clusters.                                                                                                                                                   |
| **Post-GA (v1.30)** | Gate & deprecated flags removed                 | `IPTablesOwnershipCleanup` feature gate removed (`kubernetes#122137`) and deprecated `kubelet` command-line flags removed (`kubernetes#122363`).                                                                     |

## 3. Core Architectural Rule: IPTables Chains Are Not an API

As emphasized in the SIG Network guidance accompanying KEP-3178:

- External components **must not** assume `kubelet` or `kube-proxy` creates specific `KUBE-*` chains.
- Components that still need packet marking or masquerading on `iptables`-based hosts must create and manage their own private chains (or migrate to `nftables` / eBPF / CNI-native APIs).
- Container images using `iptables-wrappers` to detect legacy vs. nftables host mode must update to versions using the revised detection heuristic rather than probing `kubelet`-created chains.

## 4. Relevance to Node Networking and Cluster Operations

For cluster infrastructure, host-level firewalling, or container-runtime automation:

1. **Audit host scripts for `KUBE-MARK-*` jumps**: Any daemonset or init script referencing `KUBE-MARK-MASQ` or `KUBE-MARK-DROP` will break on Kubernetes >= 1.27 clusters where `IPTablesOwnershipCleanup` is active.
2. **Own your own chains**: Network tooling should namespace and reconcile its own chains idempotently instead of piggybacking on control-plane internals.
3. **Plan for non-iptables dataplanes**: Decoupling `kubelet` from `iptables` is a prerequisite for clean `nftables` and eBPF node deployments.
