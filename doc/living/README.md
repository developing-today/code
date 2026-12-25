---
created: 2026-11-23
last-modified: 2026-12-24
revision: 9
---

# Living documents

This folder holds programme-level **living documents**: maintained references that no single package owns — catalogues and datasets kept current by recurring jobs and lanes. For the full taxonomy (dated records vs living documents, and the framing rule for ecosystem/comparative documents), see the [documentation map](../README.md#dated-records-vs-living-documents).

## The header contract

Every living document in this folder carries, at the top:

```
---
created: YYYY-MM-DD
last-modified: YYYY-MM-DD
revision: N
---
```

and a `## Change log` section. An edit to a living document, in the same PR:

1. bumps `revision`,
2. updates `last-modified`,
3. appends a change-log line (`- rN (YYYY-MM-DD): what changed.`).

Data files that are appended mechanically (e.g. dataset tables) may live beside a headed README instead of carrying a header themselves; the README's change log then covers the folder.

## Index

- [`flag-observations/`](flag-observations/README.md) — the execution-risk flag dataset: schema, standing practice, and the observation log lanes append to.
- [`decentralized-systems-stats.md`](decentralized-systems-stats.md) — verified quantitative dataset for decentralized-systems projects.
- [`iroh/`](iroh/) — iroh ecosystem catalogues maintained by the weekly iroh digest (blog catalogue; talks and announcements).
- [`roc/`](roc/) — Roc ecosystem catalogues maintained by the weekly Roc digest and media sweep (talks and announcements).
- [`service-catalogue/`](service-catalogue/) — services, platforms, model labs, agents, and benchmarks: offerings, free/trial/eval terms, and value-today assessments, with a master free-tiers table.
- [`patch-series-exchange.md`](patch-series-exchange.md) — the two-way contract for landing patch series from an authoring seat that cannot push: immutable published patches, manifest and rebase duties on their side, git-am + merge-up on ours.
- [`design-register-intake-and-repair.md`](design-register-intake-and-repair.md) — the design register's new-design intake checklist, repair-item format and invariant keys (#8986 slice 2).
- [`atlas-v1-design-set-ledger.md`](atlas-v1-design-set-ledger.md) — the Atlas v1 design mill's running checklist: workstreams A to I against their designs on `main` and their implementation issues (#9091).
- [`atlas-corpus-recount-runbook.md`](atlas-corpus-recount-runbook.md) — how Atlas's corpus and source counts are re-measured, so published numbers never freeze silently (#9097).
- [`program-status-tracker/`](program-status-tracker/README.md) — living Programme Status & Tracking Hub, live Cloudflare snapshot, recursive exploration queue, and complete census verification ledger (PR #28462 / 66 goals + 88 memory topics).
- [`research-catalog/`](research-catalog/README.md) — living generic-first Research Catalog covering games (pointer to `doc/roc-arcade-program/games/`), software/tools, protocols/standards, topics/concepts, and crosscutting concerns.

- [`account-connection-campaign.md`](account-connection-campaign.md) — Account connection campaign.
- [`ai-gateway-opencode-gateway.md`](ai-gateway-opencode-gateway.md) — AI Gateway "opencode-gateway".
- [`cloudflare-credential-architecture.md`](cloudflare-credential-architecture.md) — Cloudflare credential architecture — scoped tokens by purpose + Bitwarden backup.
- [`cold-store-backup.md`](cold-store-backup.md) — Cold-store backup system.
- [`cold-store-r2-layout-design-2026-10-25.md`](cold-store-r2-layout-design-2026-10-25.md) — Drive cold-store / Cloudflare R2 layout design.
- [`docs-migration-plan-2026-11-04.md`](docs-migration-plan-2026-11-04.md) — Docs migration plan — hatch-personal / hatch / darwin-nix docs → `developing-today/code` canonical home.
- [`fleet-roles-minder-catcher-advocate.md`](fleet-roles-minder-catcher-advocate.md) — Fleet roles — ONE fleet minder, dropped-thread catcher, Builder's Advocate.
- [`fleet-sweep-review-job-family.md`](fleet-sweep-review-job-family.md) — Fleet sweep / review job family.
- [`github-dynamic-compute.md`](github-dynamic-compute.md) — GitHub and dynamic compute (P7).
- [`globalping-outside-in-watch.md`](globalping-outside-in-watch.md) — Globalping outside-in availability watch.
- [`lab-integration.md`](lab-integration.md) — Lab integration (P9).
- [`lane-naming-law.md`](lane-naming-law.md) — Lane naming law.
- [`late-night-shift-silence-rule.md`](late-night-shift-silence-rule.md) — Late-night shift silence rule.
- [`mcpx-dedup-canonical-source.md`](mcpx-dedup-canonical-source.md) — mcpx dedup — one canonical mcpx source in `developing-today/code`.
- [`mcpx-fleet-drift-audit-27634.md`](mcpx-fleet-drift-audit-27634.md) — Bounded Drift Audit: `pkgs/mcpx` & `pkgs/fleet` CLI, Docs, and Schema Contracts (#27634).
- [`one-queue-model.md`](one-queue-model.md) — One-queue model — gap analysis and designation.
- [`openchamber-retry-recovery-controls.md`](openchamber-retry-recovery-controls.md) — OpenChamber retry-recovery controls — restart-with-new-model + force-next-pool-option.
- [`opencode-2-fleet-migration.md`](opencode-2-fleet-migration.md) — OpenCode 2 fleet migration.
- [`quota-full-utilization-burn-plan.md`](quota-full-utilization-burn-plan.md) — Quota full-utilization program + burn plan.
- [`raft-reconfiguration-runbook.md`](raft-reconfiguration-runbook.md) — Raft reconfiguration safety & learner promotion runbook.
- [`routine-task-architecture.md`](routine-task-architecture.md) — Routine-task architecture redesign — one merged job, time-based sections.
- [`saas-service-id-atlas-fleet.md`](saas-service-id-atlas-fleet.md) — SaaS service for ID / Atlas / fleet (P4).
- [`storage-program.md`](storage-program.md) — Storage program (P8).
- [`turso-cloudflare-idea-engine.md`](turso-cloudflare-idea-engine.md) — Turso + Cloudflare idea engine.
- [`turso-cloudflare-integration.md`](turso-cloudflare-integration.md) — Turso + Cloudflare integration (P6).

## Change log

- r1 (2026-11-23): Folder created under the DOCS-MIGRATION programme (#5983) with the header contract and the first living documents (flag-observations; iroh and roc catalogues follow in their own PRs).
- r2 (2026-11-24): Added the decentralized-systems quantitative stats dataset migrated under #13877.
- r3 (2026-11-30): Added the service catalogue (132 services, 10 groups, master free/trial/eval table).
- r4 (2026-12-01): Added the patch-series exchange strategy, written from the first exchange (Series A PR #18145; Series B PR #18154).
- r5 (2026-12-02): Added the design register intake and repair protocol (#8986 slice 2).
- r6 (2026-12-02): Added the Atlas v1 design-set ledger (#9091).
- r7 (2026-12-03): Added the Atlas corpus recount runbook (#9097).
- r8 (2026-12-20): Added `program-status-tracker/` and `research-catalog/` living hubs (Wave 1, PR #28462 census verification).
- r9 (2026-12-24): Indexed 25 existing living documents in `doc/living/` so the README index matches the folder contents.
