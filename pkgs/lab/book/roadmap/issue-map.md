# Issue map

This chapter is the Lab Book's issue map: the working order for
all open issues carrying at least one of the seven Lab membership
labels. It is a census product, made the same way as the sibling
books' issue maps — the membership labels define the set, and
GitHub is re-read at each census; nothing here is carried forward
from an older edition without being re-read.

**Membership census.** GitHub REST returned 46 distinct open
issues on 2026-11-30 (lane 0640-TZ, under
[#17071](https://github.com/developing-today/code/issues/17071),
tranche P2-D2). An issue carrying several membership labels is
counted once in the total and once under each of its labels.

| Label                                                                                                                                                  | Open issues |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------: |
| [app/lab-cluster](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aapp%2Flab-cluster)                                               |           1 |
| [app/lab-ops-hub](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aapp%2Flab-ops-hub)                                               |           0 |
| [epic/lab-cluster](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aepic%2Flab-cluster)                                             |          42 |
| [epic/lab-cluster-maintenance](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aepic%2Flab-cluster-maintenance)                     |           2 |
| [primary-parent/lab-cluster](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aprimary-parent%2Flab-cluster)                         |           1 |
| [primary-parent/lab-cluster-maintenance](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aprimary-parent%2Flab-cluster-maintenance) |           1 |
| [roadmap/lab-cluster](https://github.com/developing-today/code/issues?q=is%3Aopen+label%3Aroadmap%2Flab-cluster)                                       |           3 |
| **Distinct total**                                                                                                                                     |      **46** |

Priorities are the issues' own bands at census time (39 normal,
6 low, 1 high — #1280, the home-network IPv6 uplink defect).
Statuses are likewise point-in-time: most of the set carries
`status/blocked`, which is the cluster programme's real shape —
the epics and tasks are dependency-ordered behind the physical
substrate work (inventory, firmware baseline, power, racking),
not stalled. The one `status/in-progress` item is #8873, the Lab
integration design draft.

The tables below group the set by programme family. Within a
family, issues are in number order, which is also roughly the
order they were filed.

## Cluster programme epics

| Issue                                                           | Title                                                            | Priority | Status                     |
| --------------------------------------------------------------- | ---------------------------------------------------------------- | -------- | -------------------------- |
| [#1080](https://github.com/developing-today/code/issues/1080)   | epic(cluster): hardware inventory & first-node selection         | normal   | blocked                    |
| [#1081](https://github.com/developing-today/code/issues/1081)   | epic(cluster): firmware / BIOS / BMC audit & standardization     | normal   | blocked                    |
| [#1083](https://github.com/developing-today/code/issues/1083)   | epic(cluster): basement power & space                            | normal   | blocked                    |
| [#1085](https://github.com/developing-today/code/issues/1085)   | epic(cluster): storage assembly & design validation              | normal   | blocked                    |
| [#1086](https://github.com/developing-today/code/issues/1086)   | epic(cluster): TALM + Talos bootstrap                            | normal   | blocked, parked            |
| [#1087](https://github.com/developing-today/code/issues/1087)   | epic(cluster): Cozystack platform                                | normal   | blocked                    |
| [#1088](https://github.com/developing-today/code/issues/1088)   | epic(cluster): platform services                                 | normal   | blocked                    |
| [#1090](https://github.com/developing-today/code/issues/1090)   | epic(cluster): observability, backup & recovery                  | normal   | blocked                    |
| [#1091](https://github.com/developing-today/code/issues/1091)   | epic(cluster): cloud extension (OCI free fleet & egress offload) | normal   | triaged                    |
| [#1092](https://github.com/developing-today/code/issues/1092)   | epic(cluster): first workload - the ID app                       | normal   | blocked, triaged           |
| [#1093](https://github.com/developing-today/code/issues/1093)   | epic(cluster): ESP32 wing                                        | low      | parked, waiting-dependency |
| [#1817](https://github.com/developing-today/code/issues/1817)   | EPIC: Basement Talos/Cozystack cluster program                   | normal   | triaged                    |
| [#12461](https://github.com/developing-today/code/issues/12461) | epic(lab-cluster): maintenance                                   | low      | —                          |

## Cluster programme tasks

| Issue                                                         | Title                                                                                     | Priority | Status           |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | -------- | ---------------- |
| [#1095](https://github.com/developing-today/code/issues/1095) | task(cluster): gather stats - core Threadripper machines                                  | normal   | blocked, triaged |
| [#1096](https://github.com/developing-today/code/issues/1096) | task(cluster): gather stats - remaining machines + boxed HDD baseline                     | normal   | blocked, triaged |
| [#1097](https://github.com/developing-today/code/issues/1097) | task(cluster): verify NIC and switch-gear facts                                           | normal   | blocked          |
| [#1098](https://github.com/developing-today/code/issues/1098) | task(cluster): rank machines and name the first 3-5 nodes                                 | normal   | blocked          |
| [#1099](https://github.com/developing-today/code/issues/1099) | task(cluster): collect current BIOS/BMC versions and settings - core machines             | normal   | blocked          |
| [#1100](https://github.com/developing-today/code/issues/1100) | task(cluster): define the golden firmware/settings baseline                               | normal   | blocked          |
| [#1101](https://github.com/developing-today/code/issues/1101) | task(cluster): bring core machines to the golden baseline                                 | normal   | blocked          |
| [#1102](https://github.com/developing-today/code/issues/1102) | task(cluster): routine KVM screenshot verification + reappliable config                   | normal   | blocked          |
| [#1104](https://github.com/developing-today/code/issues/1104) | task(cluster): engage an electrician (quotes + schedule)                                  | normal   | needs-triage     |
| [#1105](https://github.com/developing-today/code/issues/1105) | task(cluster): install and verify the dedicated 20A circuits                              | normal   | needs-triage     |
| [#1106](https://github.com/developing-today/code/issues/1106) | task(cluster): basement cleanup + rack layout for the first nodes                         | normal   | blocked          |
| [#1810](https://github.com/developing-today/code/issues/1810) | Hardware inventory + hardware-stats gathering: pick the first 3–5 cluster machines        | normal   | blocked          |
| [#1811](https://github.com/developing-today/code/issues/1811) | BMC/BIOS configuration audit + routine KVM screenshot verification system                 | normal   | triaged          |
| [#1813](https://github.com/developing-today/code/issues/1813) | Storage pools: RAID10 HDD tier for RustFS + striped/mirrored NVMe tiers with LINSTOR/DRBD | low      | blocked          |

## Lab build-out operations

| Issue                                                         | Title                                                                                                    | Priority | Status  |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------- | ------- |
| [#6066](https://github.com/developing-today/code/issues/6066) | epic(lab): home lab build-out — racking, switches, edge routing, mesh Wi-Fi, cluster bring-up (tracking) | normal   | triaged |
| [#6067](https://github.com/developing-today/code/issues/6067) | ops(lab): reconfigure the edge routing and rewire                                                        | normal   | blocked |
| [#6068](https://github.com/developing-today/code/issues/6068) | ops(lab): rewire the mesh Wi-Fi                                                                          | normal   | —       |
| [#6070](https://github.com/developing-today/code/issues/6070) | ops(lab): another 4 each of racking (as dictated)                                                        | normal   | blocked |
| [#6071](https://github.com/developing-today/code/issues/6071) | ops(lab): install 3 more Celestia DX010 units                                                            | normal   | blocked |
| [#6073](https://github.com/developing-today/code/issues/6073) | ops(lab): rack Dell switch 1 — rails, firmware, initial config, config stored, labels                    | normal   | blocked |
| [#6074](https://github.com/developing-today/code/issues/6074) | ops(lab): rack Dell switch 2 — rails, firmware, initial config, config stored, labels                    | normal   | blocked |
| [#6075](https://github.com/developing-today/code/issues/6075) | ops(lab): rack Dell switch 3 — rails, firmware, initial config, config stored, labels                    | normal   | blocked |
| [#6077](https://github.com/developing-today/code/issues/6077) | ops(lab): cluster interconnect — connect the dozen cluster machines + 2–3 mini PCs                       | normal   | blocked |

## Network, egress and platform

| Issue                                                           | Title                                                                                             | Priority | Status       |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | -------- | ------------ |
| [#1280](https://github.com/developing-today/code/issues/1280)   | Home network: IPv6 uplink stalls on payload transfers (PMTUD/router/ISP)                          | high     | blocked      |
| [#4904](https://github.com/developing-today/code/issues/4904)   | ops(cluster): OCI tenancy access + Always Free fleet provisioning (child of #1091)                | low      | blocked      |
| [#5030](https://github.com/developing-today/code/issues/5030)   | design(cluster): egress strategy for 2 Gbps home fiber — budgets, tunnel topology, failure matrix | normal   | triaged      |
| [#5203](https://github.com/developing-today/code/issues/5203)   | impl(cluster): establish measured egress budgets and alerting                                     | normal   | blocked      |
| [#5772](https://github.com/developing-today/code/issues/5772)   | VMs: declarative guest definitions (nixvirt / microvm.nix) + mutable carve-out list               | normal   | parked       |
| [#8408](https://github.com/developing-today/code/issues/8408)   | impl(cluster): enforce egress admission and degraded-link priorities                              | low      | blocked      |
| [#8873](https://github.com/developing-today/code/issues/8873)   | design(P9): Lab integration — DRAFT for Drew's ratification                                       | normal   | in-progress  |
| [#14017](https://github.com/developing-today/code/issues/14017) | design(cluster): Cozystack bring-up + platform networking (Phase 2)                               | normal   | needs-review |

## Lab inventory and switches

| Issue                                                           | Title                                                                | Priority | Status     |
| --------------------------------------------------------------- | -------------------------------------------------------------------- | -------- | ---------- |
| [#13910](https://github.com/developing-today/code/issues/13910) | Lab: aggregate AliExpress purchase history into a hardware inventory | low      | needs-info |
| [#13920](https://github.com/developing-today/code/issues/13920) | Lab: switches — complete the inventory, then integrate and rack      | normal   | blocked    |

## Keeping this map current

Re-run the census before relying on this chapter: query each of
the seven membership labels above against open issues, take the
distinct set, and re-derive the tables. Issue numbers persist
across editions. When a Lab issue is filed, give it the
membership label that fits (`epic/lab-cluster` for programme
work, `app/lab-ops-hub` for the ops hub surface) so the next
census picks it up; an unlabelled Lab issue is invisible to
this map.
