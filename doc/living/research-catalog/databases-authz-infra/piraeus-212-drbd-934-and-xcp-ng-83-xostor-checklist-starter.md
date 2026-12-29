---
title: "Piraeus 2.12 (DRBD 9.3.4) & XCP-ng 8.3 XOSTOR Upgrade Checklist for Homelab (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "starter"
  - "piraeus"
  - "linstor"
  - "drbd"
  - "xcp-ng"
  - "homelab"
---

# Piraeus `2.12` (`DRBD 9.3.4`) & XCP-ng `8.3` XOSTOR Upgrade Checklist for Homelab (Starter)

> **Status**: `r1` starter draft seeded from [Piraeus / LINSTOR Operator `2.12` (`DRBD 9.3.4`) & XCP-ng `8.3 LTS` / XOSTOR Late-2026 Refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md).

## Starter Upgrade Checklist

- **Talos / Piraeus**: Verify Kubernetes `>= 1.30`, upgrade to Piraeus Operator `>= 2.12` (`LINSTOR 1.35.3`, `CSI 1.13.2`, `DRBD 9.3.4`, `kTLS-utils 1.5.0`), set `LinstorCluster.spec.maxConcurrentEvacuations`, and verify automated `internalTLS` rotation ([Piraeus Operator Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)).
- **XCP-ng `8.3 LTS`**: Apply Nov 25, 2026 Update #4 for ~35% faster XOSTOR SR scans, diskless LINSTOR resource fixes, Windows Server 2025 HPET fix, and AMD EPYC `2026-10-01` microcode ([XCP-ng Nov 2026 Updates #4](https://xcp-ng.org/blog/2026/11/25/november-2026-updates-4-for-xcp-ng-8-3-lts/)).
