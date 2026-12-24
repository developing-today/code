---
slug: drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab
title: "Designing a 3-Node DRBD 9.3.5 + LINSTOR Tiebreaker Quorum & NVMe/TCP Layout for Talos Homelab Nodes"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026.md
---

# Designing a 3-Node `DRBD 9.3.5` + `LINSTOR` Tiebreaker Quorum & `NVMe/TCP` Layout for `Talos` Homelab Nodes

## Starter Summary

Applies [`DRBD 9.3.5`, `LINSTOR` dynamic diskless tiebreaker handoff, and `NVMe/TCP` gateways](drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026.md) to the Threadripper `Talos Linux` cluster.

## Key Questions for `r2` Promotion

1. **2-Replica + Tiebreaker vs. 3-Replica**: Quantify NVMe write amplification & usable capacity on a 3-node cluster.
2. **Talos `drbd` Extension Parity**: Verify `Image Factory` `drbd` extension kernel module version against `DRBD 9.3.5`.

## Primary Citations

- [LINBIT Downloads — `DRBD 9.3.5` & `LINSTOR`](https://linbit.com/downloads/)
