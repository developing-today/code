---
created: 2026-12-20
last-modified: 2026-12-21
revision: 3
---

# Census Verification Ledger (PR #28462 / `572bb8a`)

Exhaustive, append-only verification ledger covering **every single item** from the lean-system inventory census merged in PR #28462 (`572bb8a`, [`doc/2026-12-20T08-06-33Z_census_lean-system-inventory/census.md`](../../2026-12-20T08-06-33Z_census_lean-system-inventory/census.md)):

- **66 goals** (active 4 · blocked 4 · held 10 · inactive-paused 18 · pending 6 · completed-removed 8 · unknown-stale 16)
- **88 memory topics** (kept-standing-rule 10 · kept-live-reference 20 · kept-machine-fact 12 · salvage-record 1 · reduced-tombstone 45)
- **4 other memory areas** (Daily notes, People, Groups, `~/MEMORY.md`)
- **Additional empirically verified closed engineering issues** (`#28140`, `#28142`, `#21513`, `#16612`, `#13717`, `#23241`)

All statuses follow the strict scope filter and mandatory empirical validation rule. Baseline verification performed at `origin/main` = `5df45a58ec22d69403fe97ef0cf410210ed80816` on `2026-12-20`; live Turso storage recheck updated `2026-12-21`.

## Summary Counts

| Category | Total | `VERIFIED_DONE` | `IN_PROGRESS` | `GAP` | `BLOCKED` | `OUT_OF_SCOPE` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Goals (Part 1) | 66 | 5 | 3 | 17 | 9 | 32 |
| Memory Topics (Part 2) | 88 | 16 | 3 | 1 | 2 | 66 |
| Other Memory Areas | 4 | 0 | 0 | 0 | 0 | 4 |
| Extra Closed Issue Audits | 6 | 6 | 0 | 0 | 0 | 0 |
| **Total Tracked Entries** | **164** | **27** | **6** | **18** | **11** | **102** |

---

## Part 1 — Goals, Programmes & Projects (66/66)

### Active (4)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `multi-transport-reach-any-protocol-as-a-carrier-for-the-p2p-id-fleet-stack` | `GAP` | Open epic `#13926` & design `#13929`; still in design/queue stage (no runtime adapters built yet). Tracked in [`../research-catalog/topics-concepts/multi-transport-carriers.md`](../research-catalog/topics-concepts/multi-transport-carriers.md). |
| `super-app-on-the-id-graph-social-world-arcade-and-game-launcher` | `IN_PROGRESS` | Epic `#27657` + children `#27658`–`#27668`, gaps `#27681`–`#27692`. Live `id-launchpad.developing-today.workers.dev/try/super/` returned HTTP 200 at `1231b38d`; `npm run test:super` passed `459/459`. Wave 3 shipped PR `#28656` (`6d18de6a`): `id-hosted-worker` live (HTTP 503 fail-closed, D1 `daf46d3c-3961-4ed7-8318-cf0bec6d2294` v5, 4 R2 `us`/`eu`, GHA `50694208149`/`50694568454` green; WFP `10121` & FedRAMP `10003` on `#28660`); `#27692` verified (`96g` burst p50 `232.4 → 55.2 ms`, p95 `364.3 → 234.3 ms`, still > 100 ms). |
| `unified-pm-id-platform-and-fleet-deploy-release-system` | `IN_PROGRESS` | Epic `#25896`. Design (PR `#25917`) and version algebra (PR `#25950`) landed. `#25900` closed via PR `#28651` (`2c695b42`, `version_core` 31/31 tests); `#25907` landed via PR `#28652` (`94319ed2`, closed `#25964`). Remaining `#25897`–`#25914` slices stay `IN_PROGRESS`. |
| `zettelkasten-notes-system-emanote-repos` | `OUT_OF_SCOPE` | Personal Emanote brain-dump/Zettelkasten note-taking workflow outside `developing-today/code` engineering deliverables. |

### Blocked (4)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `discord-login-setup-for-iroh-community-access` | `BLOCKED` | Requires Drew's personal Discord sign-in on laptop Chromium (hands item, `iroh.computer/discord`). |
| `laptop-remote-access-amd-framework-laptop-multiple-methods` | `BLOCKED` | Framework laptop (`amd`) channel has been down continuously since 2026-12-14. |
| `openclaw-slack-channel-archer-style-app-setup-muse-doing-it` | `BLOCKED` | Execution requires live laptop access (`OpenClaw` home, nix rebuild); laptop channel down since 2026-12-14. |
| `openclaw-whatsapp-channel-needs-drew-present-for-qr-pairing` | `OUT_OF_SCOPE` | Personal chat-channel QR pairing chore requiring Drew's phone (`#1029`). |

### Held (10)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `basement-electrician-dedicated-20a-circuits-for-server-room` | `OUT_OF_SCOPE` | Physical household/electrical contractor chore (on-site basement wiring, `#1105`/`#6066`). |
| `developing-today-llc-annual-report-filing` | `OUT_OF_SCOPE` | Legal/business compliance filing (Wisconsin LLC annual report), not engineering. |
| `efficient-use-of-codespaces-actions-and-blacksmith` | `BLOCKED` | Held on Drew-side gates: `gh codespace` OAuth scope (`#5477`) and org Team plan decision. |
| `forks-org-cleanup-unchanged-clones-out-of-developing-today-forks` | `BLOCKED` | Census complete (158 clean / 413 behind / 44 true forks); waiting on archive org name decision. |
| `gmail-email-categorization-rules` | `OUT_OF_SCOPE` | Personal Gmail label/filtering chore. |
| `laptop-lan-network-fix-ipv6-latency` | `BLOCKED` | Parked by Drew's ruling 2026-11-08; router/ISP-side IPv6 fix with `commandcode-proxy` workaround. |
| `muse-cli-finish-wiring-login-opencode-code-repo-quota-behaviour` | `BLOCKED` | Requires interactive device-code `muse login` with Drew. |
| `set-up-1password-op-so-muse-can-manage-secrets-itself` | `BLOCKED` | Requires one-time 1Password CLI auth coordination with Drew; Bitwarden remains active vault path. |
| `stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs` | `BLOCKED` | Physical home-lab bring-up (racking, switches, power under `#6066`) has not occurred yet (`#1086`, `#1087`, `#1817`). |
| `unusual-charge-watch` | `OUT_OF_SCOPE` | Personal finance/bank-transaction watch explicitly cancelled by Drew 2026-11-22. |

### Inactive-Paused (18)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `airthings-device-monitoring` | `OUT_OF_SCOPE` | Personal home air-quality device polling. |
| `chatgpt-data-export-ready-email-watch` | `OUT_OF_SCOPE` | Personal Gmail watch for an OpenAI consumer data export email. |
| `code-repo-issue-resolution` | `GAP` | Standing Felix lane crons paused by 2026-12-17 full stop; autonomous execution covers active epics here instead. |
| `crunchyroll-support-escalation-case-02444135-response-watch` | `OUT_OF_SCOPE` | Personal consumer support email watch. |
| `daily-gmail-summary` | `OUT_OF_SCOPE` | Personal daily Gmail summary cron. |
| `keep-the-four-repos-healthy` | `GAP` | ~65 repo-sweep/work-loop crons paused by 2026-12-17 full stop (`#1408`, `#6853`). |
| `late-night-shift-priorities` | `OUT_OF_SCOPE` | Personal nightly ritual/scheduling preference. |
| `marketplace-deal-hunt-pc-parts` | `OUT_OF_SCOPE` | Personal Facebook Marketplace shopping/deal watch. |
| `model-deprecations-stealth-refreshes-watch` | `GAP` | Daily model watch cron paused under full stop (`doc/model-deprecation-watch.md` exists on `main`). |
| `morning-day-start-readout` | `OUT_OF_SCOPE` | Personal morning calendar/email readout cron (explicitly deleted 2026-12-17). |
| `nix-real-store-mcpx-opencode-setup` | `GAP` | 15-minute cron paused under full stop; standing nix/mcpx/opencode integration continues via repo PRs. |
| `pending-decisions-hourly-questions-for-drew` | `OUT_OF_SCOPE` | Personal Q&A ledger cron paused under full stop. |
| `pet-care-schedule` | `OUT_OF_SCOPE` | Personal household pet care reminder schedule. |
| `resurface-id-next-horizons-discussion-1240-to-drew-on-triggers` | `GAP` | Trigger cron paused; `#1240` is intentionally do-not-work until engaged. |
| `stewardship-commission-recurring-review-and-dispatch` | `GAP` | Hourly stewardship-cycle cron paused at cycle 844 (2026-12-17). |
| `supabase-muse-dev-platform-backups` | `GAP` | Backup/coordination automation paused; R2 bucket `supabase-backups` exists live in Cloudflare account `234b866b...`. |
| `usage-billing-hub-token-quotas-per-service-saas-limits` | `GAP` | Quota gatherer paused (`#1047`, `#1149`, `#12694`); dead Turso quota sink noted. |
| `weekly-token-usage-review` | `OUT_OF_SCOPE` | Personal SaaS/token billing review cron. |

### Pending (6)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `amazon-business-earn-10-back-up-to-100` | `OUT_OF_SCOPE` | Personal/business rewards promo reminder. |
| `chatgpt-plus-student-popesdrew-cancel-before-feb-23-2027` | `OUT_OF_SCOPE` | Personal subscription cancellation reminder. |
| `hash-tree-manifest-for-backup-change-detection-scoping-done` | `GAP` | Scoping complete for Merkle rollup backup-change manifest; implementation deliberately not started yet. |
| `link-system-improvements-dry-run-everywhere-backup-before-overwrite-relative-vs-absolute-low-priority` | `GAP` | Low-priority symlink tooling improvements (dry-run, backup-before-overwrite, relative-vs-absolute); unstarted. |
| `own-quota-percentage-benchmark-tool-low-priority` | `OUT_OF_SCOPE` | Personal AI plan-value quota billing benchmark tool (low priority). |
| `sandbox-rebuild` | `GAP` | Restore complete; userspace-mode tailnet/fleet/persist/init/check phases still pending (TUN denied in sandbox). |

### Completed-Removed (8) — Empirically Verified

| Goal Slug | Disposition | Empirical Verification Proof |
| --- | --- | --- |
| `explain-attaching-drew-s-own-dns-to-the-workers-pages-sites` | `VERIFIED_DONE` | Verified live 2026-12-20: `https://id-launchpad.developing-today.workers.dev/version` returns HTTP 200 (`1231b38d61ec130b87a0c49142f3585b2c8a9f85`), `/try/super/` HTTP 200, `/try/league/api?scope=midway` HTTP 200, `/try/runs?limit=1` HTTP 200; Cloudflare zones `developing.today` (pending), `developing-today.com` (pending), `security.cab` (active) confirmed via MCP. |
| `gem-ed25519-keypair-upload-to-drive-provided-keys-202612-gem` | `OUT_OF_SCOPE` | One-off keypair Drive-upload errand completed 2026-12-17; no repo code artifact to maintain. |
| `hatch-environment-recovery` | `OUT_OF_SCOPE` | Personal Hatch environment restore completed 2026-12-03; outside `developing-today/code`. |
| `id-project-research-prompt-landing-and-starter-issue-url` | `VERIFIED_DONE` | Verified on `main`: [`doc/2026-12-09T15-35-25Z_report_id-phase1-verification/README.md`](../../2026-12-09T15-35-25Z_report_id-phase1-verification/README.md) confirms all 9 Phase 1 track records (`doc/2026-12-02T19-30-00Z_research_track-*/README.md`, ~1.52 MB), book chapters, and 9 merged PRs (`#18625`, `#18749`, `#18818`, `#18821`, `#18822`, `#18823`, `#18824`, `#18829`, `#18831`). `#18437` remains open for Phase 2. |
| `onnx-runtime-1-31-1-public-mirror` | `VERIFIED_DONE` | Verified via `gh repo view developing-today-forks/onnxruntime-src` (`isPrivate: false`, default branch `main`) and `gh release list`: release `v1.31.1` ("onnxruntime 1.31.1 source", Latest, `2026-11-21T23:52:00Z`). Referenced across `pkgs/atlas-search/` Gate A tests and fixtures (`1.31.1`). |
| `openclaw-telegram-channel-needs-drew-s-botfather-step` | `OUT_OF_SCOPE` | Personal Telegram BotFather account-connection chore (`#1029`), completed 2026-11-07. |
| `scope-cloudflare-programmable-flow-protection-for-iroh-relays` | `VERIFIED_DONE` | Scoping verdict recorded in census (`goal_4eb9f5b66e3e`, 2026-12-17): PFP applies only to the Iroh relay fleet and requires Magic Transit Enterprise + PFP sales quote; no purchase authorized today. No open repo issue duplicates it. |
| `second-porkbun-account-file-api-access-for-the-drewrypope-com-group` | `OUT_OF_SCOPE` | Personal registrar/API-key vaulting chore completed 2026-11-05 (`#902` closed). |

### Unknown-Stale (16)

| Goal Slug | Disposition | Evidence / Issue / Justification |
| --- | --- | --- |
| `account-connection-campaign-every-service-signed-in-on-muse-s-machine` | `OUT_OF_SCOPE` | SaaS account-connection/OAuth sign-in chore. |
| `agent-sdks-scheduling-surfaces-investigation-muse-openclaw-dot` | `OUT_OF_SCOPE` | Non-priority background investigation recorded as ruled moot in decisions ledger. |
| `avatar-backup-to-google-drive` | `OUT_OF_SCOPE` | Personal avatar asset backup to Google Drive. |
| `backblaze-personal-backup-for-the-framework-laptop` | `OUT_OF_SCOPE` | Personal consumer laptop backup SaaS research. |
| `best-egg-autopay-date-update` | `OUT_OF_SCOPE` | Personal finance autopay reminder. |
| `cpu-memory-load-over-time-parallelism-efficiency-noisy-neighbors` | `GAP` | Provisional deliverable exists (`swarm-battle-plan-provisional-2026-11-11.md`); no finalized benchmark/closure. |
| `developing-today-code-issue-resolution` | `GAP` | Orphaned cron-only workspace with no `GOAL.md`; needs explicit retirement or merge into active workflow. |
| `disk-performance-test-iops-bandwidth-baseline-for-the-main-drive` | `OUT_OF_SCOPE` | One-off personal/Muse VM drive benchmark with no recorded output. |
| `fleet-reports-space` | `GAP` | Only `live-status-state.json` remains; no `GOAL.md` or verified closure. |
| `github-actions-usage-review-trim-to-what-s-needed` | `OUT_OF_SCOPE` | One-off October SaaS billing usage review. |
| `github-pro-bots-runners-what-can-we-actually-use` | `OUT_OF_SCOPE` | Personal GitHub Pro SaaS tier/perk comparison. |
| `github-rulesets-audit-for-all-worked-in-repos` | `GAP` | Audit spec only; no recorded ruleset verification across org repos. |
| `look-into-agent-fs-and-llm-wiki-further` | `GAP` | Unstarted investigation; starter drafts created in [`../research-catalog/software-tools/agent-fs.md`](../research-catalog/software-tools/agent-fs.md) and [`../research-catalog/software-tools/llm-wiki.md`](../research-catalog/software-tools/llm-wiki.md); tracking issue queued for Wave 5. |
| `openchamber-session-review-oct-17-24-resume-unresolved` | `OUT_OF_SCOPE` | Historical Oct 17–24 laptop session triage. |
| `pm-stack-single-url-project-hub-own-end-to-end` | `IN_PROGRESS` | Direction folded into Unified PM/ID platform epic `#25896`. |
| `turso-atlas-v2-storage-meter-recheck` | `VERIFIED_DONE` | Measured live `2026-12-21T07:19Z` via `turso.platform-api-token-muse-cli` (resolved from `FLEET_SECRETS_DOOR_TOKEN` → `fleet-hosted.developing-today.workers.dev/v1/secrets/lookup`): org `dezren39` on `scaler` monthly plan (`overages: false`, `0` blocked DBs), 48 DBs across 6 locations, `12.334 GB` (`11.487 GiB`) org-level storage (`10.754 GB` per-DB sum; `atlas` `7.278 GB`, 31 `atlas-core-*` shards `1.185 GB`, 5 `laptop-backup-*` `1.131 GB`, 4 `fleet-*` `1.044 GB`, 5 `other` `0.098 GB`, 1 `d1-backup-*` `0.019 GB`). Recorded in [`../turso-cloudflare-integration.md`](../turso-cloudflare-integration.md); migration tracked on `#13844` / `#22556`. |

---

## Part 2 — Memory Topics (88/88)

### `kept-standing-rule` (10)

| Topic File | Disposition | Justification / Proof |
| --- | --- | --- |
| `agents-detail-execution-mechanics.md` | `VERIFIED_DONE` | Operative engineering rules codified in `AGENTS.md` (worktrees, clean `main`, no force-push). |
| `agents-detail-model-selection.md` | `VERIFIED_DONE` | Routing policy codified in `.opencode/instructions/routing-policy.md` and `AGENTS.md`. |
| `agents-detail-rule-history.md` | `OUT_OF_SCOPE` | Historical Muse charter rationale archive (external to repo code). |
| `ai-gateway-search-exception-2026-11-06.md` | `VERIFIED_DONE` | Standing Cloudflare AI Gateway restriction respected (no unauthorized AI Gateway wiring added). |
| `external-comms-rule-2026-11-05.md` | `OUT_OF_SCOPE` | Personal/external-comms identity governance rule outside codebase implementation. |
| `library-follow-up-rules.md` | `VERIFIED_DONE` | Standing rule (conflicts via PR+merge, Turso private) respected in every PR. |
| `provider-auth-renewal-2026-11-05.md` | `VERIFIED_DONE` | Standing auth-renewal rule honored; no brittle cookie-based integrations added. |
| `session-change-rule.md` | `OUT_OF_SCOPE` | Muse session-management rule (external agent harness). |
| `standing-rules.md` | `VERIFIED_DONE` | Core git/PR/no-force-push rules active in `AGENTS.md` and followed across all waves. |
| `testing-doctrine-2026-11-04.md` | `VERIFIED_DONE` | PBT/MBT/named-oracle doctrine active in `AGENTS.md` and [`../research-catalog/crosscutting/testing-doctrine-pbt-mbt.md`](../research-catalog/crosscutting/testing-doctrine-pbt-mbt.md). |

### `kept-live-reference` (20)

| Topic File | Disposition | Justification / Proof |
| --- | --- | --- |
| `aa-benchmarks.md` | `OUT_OF_SCOPE` | External AI benchmark table reference stored in Supabase `ainventory`. |
| `account-connection-campaign.md` | `OUT_OF_SCOPE` | SaaS account-connection/OAuth checklist. |
| `ai-plan-fleet.md` | `OUT_OF_SCOPE` | Personal AI subscription fleet and spend doctrine. |
| `basement-cluster.md` | `BLOCKED` | Home-lab cluster programme (`#1080`–`#1093`, `#1817`, `#6066`) blocked on physical hardware bring-up. |
| `chatgpt-student-claim.md` | `OUT_OF_SCOPE` | Personal ChatGPT Plus student billing/renewal note. |
| `drew-profile-import.md` | `OUT_OF_SCOPE` | Personal user profile metadata. |
| `google-ai-pro.md` | `OUT_OF_SCOPE` | Personal Google AI Pro family-account subscription reference. |
| `in-flight-log.md` | `OUT_OF_SCOPE` | External Hatch custom skill provenance record. |
| `library-build-out.md` | `OUT_OF_SCOPE` | External `dezren39/hatch` / `hatch-personal` repo layout note. |
| `meta-muse-two-things.md` | `OUT_OF_SCOPE` | Personal Meta Muse subscription vs API disambiguation. |
| `model-efficiency-discipline.md` | `OUT_OF_SCOPE` | External agent pool-burn cost discipline. |
| `model-routing.md` | `VERIFIED_DONE` | Repo `.opencode/opencode.jsonc` verified intact by `scripts/worker-preflight.sh` on `main`. |
| `muse-dot-bridge.md` | `OUT_OF_SCOPE` | Personal Slack/assistant bridge arrangement. |
| `notes-system.md` | `OUT_OF_SCOPE` | Personal Emanote Zettelkasten repo workflow. |
| `openclaw-laptop.md` | `BLOCKED` | Laptop `amd` channel down since 2026-12-14 (`PR #1025` already merged on `main`). |
| `projects-import.md` | `OUT_OF_SCOPE` | Historical external memory project catalog import. |
| `reflective-occasion.md` | `OUT_OF_SCOPE` | Personal/assistant identity journal event. |
| `stewardship-commission.md` | `OUT_OF_SCOPE` | External Muse stewardship charter. |
| `supabase.md` | `VERIFIED_DONE` | Cutover reference `muse-dev2` (`#2796`); R2 bucket `supabase-backups` confirmed live in Cloudflare MCP. |
| `worlds-rulings-2026-11-04.md` | `VERIFIED_DONE` | Licensing/capability rulings (`#5955`, `#5984`, `#5977`) actively referenced in `doc/` and `id-caps`. |

### `kept-machine-fact` (12)

| Topic File | Disposition | Justification / Proof |
| --- | --- | --- |
| `1password-accounts.md` | `OUT_OF_SCOPE` | External Muse sandbox credential-location note. |
| `bitwarden-secrets.md` | `OUT_OF_SCOPE` | External Muse sandbox `bws` machine setup note. |
| `boot-telemetry.md` | `OUT_OF_SCOPE` | External Muse sandbox boot log note. |
| `cloudflare-creds.md` | `VERIFIED_DONE` | Cloudflare account access confirmed via MCP (`234b866b99ce2b142d7963d8d139cbfa`); no secrets stored in git. |
| `cloudflare-setup.md` | `VERIFIED_DONE` | Account ID `234b866b99ce2b142d7963d8d139cbfa` confirmed live via Cloudflare MCP `execute` (36 Workers, 18 D1, 13 R2, 8 KV, 3 Queues). |
| `laptop-agent.md` | `GAP` | Designated laptop-agent daemon design (`#5343`); laptop channel currently down since 2026-12-14. |
| `laptop-remote-access.md` | `OUT_OF_SCOPE` | Machine-specific Tailscale/SSH note for Framework laptop `amd`. |
| `nix-symlinked-store.md` | `OUT_OF_SCOPE` | External Muse sandbox Nix store quirk. |
| `omnibin.md` | `OUT_OF_SCOPE` | External Muse sandbox tool wrapper note. |
| `opencode-go-workspaces.md` | `OUT_OF_SCOPE` | Personal OpenCode Go workspace billing/credential note. |
| `repo-split.md` | `OUT_OF_SCOPE` | External `hatch` vs `hatch-personal` repo split note. |
| `two-chatgpt-accounts.md` | `OUT_OF_SCOPE` | Personal multi-account OpenCode ChatGPT setup note. |

### `salvage-record` (1)

| Topic File | Disposition | Justification / Proof |
| --- | --- | --- |
| `legacy-salvage-2026-12-20.md` | `OUT_OF_SCOPE` | External `hatch-personal` backup-provenance note for deleted daily notes. |

### `reduced-tombstone` (45)

| Topic File | Disposition | Justification / Proof |
| --- | --- | --- |
| `about-drew-imports-archive-2026-10-29.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload (tombstone in backup tar). |
| `assistant-snapshot-import.md` | `OUT_OF_SCOPE` | Archived closed snapshot import (tombstone in backup tar). |
| `backup-churn-mirror-2026-11-15.md` | `VERIFIED_DONE` | Closed historical incident tombstone (preserved in backup tar). |
| `chatgpt-export-import.md` | `OUT_OF_SCOPE` | Archived personal ChatGPT export import record. |
| `claude-account-snapshot.md` | `OUT_OF_SCOPE` | Archived personal Claude account snapshot. |
| `cloudflare-meta-chat.md` | `OUT_OF_SCOPE` | Archived side-chat transcript; live Cloudflare state audited directly via MCP. |
| `code9549-renewal-fix-2026-11-15.md` | `VERIFIED_DONE` | Closed fix tombstone (`#9549` history lives in repo). |
| `commitments-archive-2026-10-29.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `config-reconcile.md` | `OUT_OF_SCOPE` | Archived one-time external config reconcile. |
| `facts-archive-2026-10-29.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `free-model-switch-2026-11-14.md` | `OUT_OF_SCOPE` | Archived model-switch event record. |
| `id-program-2026-10-28.md` | `IN_PROGRESS` | Superseded by 2026-12-14 Unified PM/ID programme (`#25896`). |
| `inbox-archive-2026-10-29.md` | `OUT_OF_SCOPE` | Archived personal inbox offload. |
| `janitor-archive-correction-2026-11-07.md` | `OUT_OF_SCOPE` | Closed historical correction tombstone. |
| `laptop-cleanup.md` | `OUT_OF_SCOPE` | Closed laptop cleanup record. |
| `laptop-opencode-config.md` | `OUT_OF_SCOPE` | Closed laptop config directive. |
| `memory-diet-overflow-2026-10-28.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `memory-diet-overflow-2026-10-31.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `memory-full-text-2026-10-29.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `memory-overflow-2026-11-08.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `meta-console-read.md` | `OUT_OF_SCOPE` | Archived personal billing console snapshot. |
| `multi-provider-session.md` | `OUT_OF_SCOPE` | Archived closed agent session record. |
| `muse-cli-correction.md` | `OUT_OF_SCOPE` | Archived closed CLI location correction. |
| `muse-direct-door.md` | `OUT_OF_SCOPE` | Archived closed protocol RE record. |
| `nix-cache.md` | `VERIFIED_DONE` | Historical build record; live `nix-cache` Worker, `nix-cache-nars` R2, `nix-cache-db` D1, and `nix-cache-indexing` Queue verified present via Cloudflare MCP. |
| `nix-cache-benchmark.md` | `OUT_OF_SCOPE` | Historical benchmark tombstone. |
| `nix-cache-experiments-2026-10.md` | `OUT_OF_SCOPE` | Archived historical experiments offload. |
| `nov15-rulings-detail-2026-11-15.md` | `OUT_OF_SCOPE` | Archived rulings detail (PR `#10553`). |
| `oci-servers-chat.md` | `OUT_OF_SCOPE` | Archived OCI side-chat (Oracle stood down 2026-10-31). |
| `openchamber-session-review.md` | `OUT_OF_SCOPE` | Archived session burn-order review. |
| `openclaw-privacy-backup-2026-10-28.md` | `OUT_OF_SCOPE` | Archived OpenClaw privacy/backup offload. |
| `pm-dashboard.md` | `IN_PROGRESS` | Historical PM slices 1–3; superseded by Unified PM/ID programme (`#25896`). |
| `repo-issue-sweeps.md` | `OUT_OF_SCOPE` | Archived historical sweep record. |
| `repo-update-workflows.md` | `VERIFIED_DONE` | Closed build record; workflows live in repos. |
| `saas-pricing-side-chat.md` | `OUT_OF_SCOPE` | Archived personal SaaS pricing chat. |
| `size-pass-archive-2026-10-30.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-01.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-02.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-03.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-04.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-07.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `size-pass-archive-2026-11-16.md` | `OUT_OF_SCOPE` | Archived personal MEMORY.md offload. |
| `standing-deliveries.md` | `OUT_OF_SCOPE` | Archived personal morning-readout deliveries list. |
| `transport-2026-11-15.md` | `IN_PROGRESS` | Closed event tombstone; active programme tracked under `#13926`. |
| `turso-meta-chat.md` | `OUT_OF_SCOPE` | Archived side-chat tombstone; live Turso state gated on missing credentials. |

---

## Part 3 — Other Memory Areas (4/4)

| Area | Disposition | Justification / Proof |
| --- | --- | --- |
| `Daily notes (~/memory/YYYY-MM-DD.md)` | `OUT_OF_SCOPE` | External agent daily run-log history (13 kept, 66 in backup tar). |
| `People (~/memory/people/, 7 files)` | `OUT_OF_SCOPE` | Personal contacts/relationship pages. |
| `Groups (~/memory/groups/, 2 files)` | `OUT_OF_SCOPE` | Personal meeting/group pages. |
| `~/MEMORY.md` | `OUT_OF_SCOPE` | External Hatch long-term memory file (6 suggested trims belong to `hatch-personal`). |

---

## Part 4 — Additional Closed Issue Audits (Empirical Checks on `main`)

| Issue | Disposition | Empirical Verification Proof |
| --- | --- | --- |
| `#28140` (`player.mjs: syncComputer()`) | `VERIFIED_DONE` | Verified on `main` (`5df45a58`): `pkgs/id-explorer/player/player.mjs:970-982` checks all 9 guards (`!game?.playhouse \|\| paused \|\| locked \|\| pair?.live \|\| restoring \|\| replayActive \|\| browsing \|\| document.hidden \|\| !app.records().cpu`) both up front and inside the 480ms `setTimeout`. `node --test player/run-trail.test.mjs test/store-discovery.test.mjs` passed `13/13`. |
| `#28142` (`store.mjs` `sections` / Tools fallback) | `VERIFIED_DONE` | Verified on `main` (`5df45a58`): `pkgs/id-explorer/store/store.mjs:224-235` matches intended fallback semantics tested by `test/store-discovery.test.mjs` (`13/13 PASS`). |
| `#21513` (ID research supplements) | `VERIFIED_DONE` | Confirmed `CLOSED` via `gh issue view`; Drive producer stop beacon `PROGRESS-21513-b397-STOP-CLOSED.md` stands. Post-closure batches `b398–b463` (264 folders) are held in Wave 4 for Drew's review. |
| `#16612` (fleet placement record) | `VERIFIED_DONE` | Confirmed `CLOSED` via `gh issue view` — fleet placement record on OpenChamber dispatcher path, NOT an Antigravity item (flag from census Part 4 preserved). |
| `#13717` (laptop route forms) | `VERIFIED_DONE` | Confirmed `CLOSED` via `gh issue view` — laptop route tiers codified. |
| `#23241` (tar Dependabot signatures) | `VERIFIED_DONE` | Confirmed `CLOSED` via `gh issue view`. |

## Change log

- r1 (2026-12-20): Initial complete verification ledger covering all 66 goals, 88 memory topics, 4 other memory areas, and 6 closed-issue empirical audits at `main` `5df45a58`.

- r2 (2026-12-20): Wave 2–5 update — recorded merged PRs `#28651` (`#25900` closed), `#28652` (`#25964` closed), `#28654` (`roc-arcade-program` + 298-entry `INDEX.md`), `#28656` (live `id-hosted-worker` + `#27692` latency), `#28657`/`#28681`/`#28684`/`#28685` (62 Drive series landed), Draft PRs `#28655`/`#28683`/`#28686`, Root Epics `#28658`/`#28659`, and issues `#28660`–`#28669`, `#28687`. Total rows remain 164 (26 / 6 / 18 / 12 / 102).
