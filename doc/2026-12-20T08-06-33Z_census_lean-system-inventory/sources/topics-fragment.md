# Census fragment — memory topics (~/memory/topics/, 88 files)

Gathered 2026-12-20 for Drew's master inventory. Statuses use the fixed taxonomy: kept-standing-rule / kept-live-reference / kept-machine-fact / reduced-tombstone / salvage-record. Reduced files were cut 2026-12-20 under Drew's 2026-12-18 lean order; full text of every reduced file survives in the pre-cut backup `~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst` (sha256 a7af5513…e974b) at path `memory/topics/<file>`. Before→after sizes for reduced files are from `deleted-memory-manifest.txt`.

### 1password-accounts.md

- Status: kept-machine-fact
- What: 1Password service accounts (2026-10-24): two tokens kept in Bitwarden; museRW is the default (Dev read/write + Walla read-only), original account reads-only from the sandbox.
- Comment: Credential-location facts only (names, never values); still the operative pointer for 1Password service-account use.
- Refs: none

### aa-benchmarks.md

- Status: kept-live-reference
- What: AA benchmark table + quota-benchmark item: Supabase `ainventory` is the only store for model benchmark/value data since 2026-11-02; Drive workbooks deprecated.
- Comment: Live reference — benchmark numbers are read from Supabase, not the old Drive files.
- Refs: none

### about-drew-imports-archive-2026-10-29.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload from the 2026-10-29 size pass (About-Drew import detail).
- Comment: Closed archive; durable profile facts live in ~/MEMORY.md, ~/USER.md and topics/drew-profile-import.md. Reduced 2347 → 532 bytes.
- Refs: backup tar (path memory/topics/about-drew-imports-archive-2026-10-29.md)

### account-connection-campaign.md

- Status: kept-live-reference
- What: Account connection campaign (Drew, 2026-10-20): hunt down every account, API keys/OAuth where possible, tokens filed in Bitwarden; repeat the set on the laptop after this machine.
- Comment: Campaign still referenced by the account-connection goal workspace; checklist lives in that goal's hidden_files.
- Refs: tracked goal_6f48d745f802

### agents-detail-execution-mechanics.md

- Status: kept-standing-rule
- What: AGENTS.md detail — full original wording of the execution-mechanics charter rules (primary clones on main + clean, deploys from the primary, worktree discipline), moved verbatim from ~/AGENTS.md 2026-11-08.
- Comment: Operative rules remain in AGENTS.md in terse form; this file is the enforcement-detail record behind them.
- Refs: ~/AGENTS.md

### agents-detail-model-selection.md

- Status: kept-standing-rule
- What: AGENTS.md detail — model selection + Meta pool map full text: ONE Meta pool (Muse API High Usage plan), OpenCode `meta` provider is the door; moved verbatim from ~/AGENTS.md 2026-11-08.
- Comment: Note: a later AGENTS.md update (2026-11-02 order) re-enabled the `muse` direct door; door state is read from live config, not this file.
- Refs: ~/AGENTS.md

### agents-detail-rule-history.md

- Status: kept-standing-rule
- What: AGENTS.md detail — rule history, reasons, incidents and worked examples behind each charter rule (e.g. "access means access — login when told", 2026-10-26).
- Comment: The rationale record for the charter; kept so rules are never re-litigated without their history.
- Refs: ~/AGENTS.md

### ai-gateway-search-exception-2026-11-06.md

- Status: kept-standing-rule
- What: Drew's 2026-11-06 ruling: Cloudflare AI Gateway is banned outright except as transport for the grounded search plane's Web Search API traffic — nothing else.
- Comment: Narrow, still-standing exception; no inference or other provider traffic through AI Gateway is authorized.
- Refs: ~/workspace/goals/stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs/hidden_files/cloud-ideas-log.md (2026-11-05 entry)

### ai-plan-fleet.md

- Status: kept-live-reference
- What: AI plan fleet + route-pool doctrine (2026-10-20): the plans Drew counts as his (OpenCode Go workspaces, ClinePass, ChatGPT/Claude tiers, Muse) and the burn-cheap-first doctrine.
- Comment: Live doctrine reference; per-plan detail lives in ~/workspace/ai-subscriptions/tracker-draft.md.
- Refs: ~/workspace/ai-subscriptions/tracker-draft.md

### assistant-snapshot-import.md

- Status: reduced-tombstone
- What: Assistant snapshot import record, 2026-10-19.
- Comment: Closed import event; nothing live depends on it. Reduced 1562 → 426 bytes.
- Refs: backup tar (path memory/topics/assistant-snapshot-import.md)

### backup-churn-mirror-2026-11-15.md

- Status: reduced-tombstone
- What: Backup-churn forensics and mirror fix record from the 2026-11-14/15 disk crisis.
- Comment: Closed incident; fix landed at the time, no live follow-up. Reduced 3173 → 469 bytes.
- Refs: backup tar (path memory/topics/backup-churn-mirror-2026-11-15.md)

### basement-cluster.md

- Status: kept-live-reference
- What: Basement cluster + cloud program (2026-10-20): old Talos cluster torn down 2026-10-26; current program starts from bare machines, seeded in the code repo with roadmap + epics.
- Comment: Live programme reference; Cozystack adoption and storage tiers are recorded in ~/MEMORY.md.
- Refs: developing-today/code PR #1082, code#1080–#1093 (epics), code#1094–#1106 (tasks), code#1108, dezren39/nix#501–#508 (superseded)

### bitwarden-secrets.md

- Status: kept-machine-fact
- What: Bitwarden Secrets Manager setup (2026-10-07): bws 2.1.0 at ~/tools/bin/bws, token at ~/.config/bitwarden/access-token (600), ~/tools/bws-env.sh exports it without printing.
- Comment: Still the operative how-to for the secrets fetch route; values never recorded here.
- Refs: ~/tools/bws-env.sh, ~/tools/bws-backup-secrets.sh

### boot-telemetry.md

- Status: kept-machine-fact
- What: Boot/init telemetry (2026-09-30): init.sh logs per-boot id, timings, disk/nix/network facts to /home/hatch/logs/init.log + init.jsonl.
- Comment: Machine fact about this sandbox's boot instrumentation; init itself is currently disabled under the 2026-12-17 full stop.
- Refs: /home/hatch/logs/init.log, /home/hatch/logs/init.jsonl

### chatgpt-export-import.md

- Status: reduced-tombstone
- What: ChatGPT export import record (export dated 2026-10-18, 940 conversations).
- Comment: Closed import event; the export itself is Drew's own archive, not held here. Reduced 2269 → 479 bytes.
- Refs: backup tar (path memory/topics/chatgpt-export-import.md)

### chatgpt-student-claim.md

- Status: kept-live-reference
- What: ChatGPT Plus student claim (2026-10-23) on popesdrew@gmail.com: 4 free periods from 2026-10-23, renewing at $20/mo on Tue 2027-02-23 unless cancelled.
- Comment: Live until the Feb 2027 renewal decision; cancel reminders were set in Google Calendar + date-gated crons.
- Refs: tracked goal_6b0e383b212d; ~/workspace/ai-subscriptions/master-tracker.md

### claude-account-snapshot.md

- Status: reduced-tombstone
- What: Claude account snapshot imported 2026-10-19.
- Comment: Closed snapshot; stale by definition, no live follow-up. Reduced 1682 → 431 bytes.
- Refs: backup tar (path memory/topics/claude-account-snapshot.md)

### cloudflare-creds.md

- Status: kept-machine-fact
- What: Cloudflare creds (2026-10-07): account-wide + R2 S3 credentials stored in Bitwarden under cloudflare.* names; scoped day-to-day token minted; worker secrets set on the nix-cache worker.
- Comment: Credential-location facts only; the day-to-day token is the working route for Cloudflare API calls.
- Refs: none

### cloudflare-meta-chat.md

- Status: reduced-tombstone
- What: Cloudflare meta side-chat record, 2026-10-20 (chat bb341935).
- Comment: Closed chat record; live Cloudflare facts are in ~/MEMORY.md and topics/cloudflare-setup.md. Reduced 8652 → 481 bytes.
- Refs: backup tar (path memory/topics/cloudflare-meta-chat.md)

### cloudflare-setup.md

- Status: kept-machine-fact
- What: Cloudflare setup (2026-10-05): wrangler 4.147.0 at ~/tools/wrangler, account id 234b866b99ce2b142d7963d8d139cbfa, token passed transiently via CLOUDFLARE_API_TOKEN, never stored.
- Comment: Still the operative setup record for wrangler and the Cloudflare account.
- Refs: ~/tools/cloudflare/wrangler-authed.py, ~/tools/cloudflare/wrangler-secret.py

### code9549-renewal-fix-2026-11-15.md

- Status: reduced-tombstone
- What: Root cause + fix record for code#9549 renewal durability (2026-11-15).
- Comment: Closed fix record; issue history lives in the repo. Reduced 1252 → 478 bytes.
- Refs: developing-today/code#9549; backup tar (path memory/topics/code9549-renewal-fix-2026-11-15.md)

### commitments-archive-2026-10-29.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md commitments/session-state offload, 2026-10-29 size pass.
- Comment: Closed archive; live commitments are tracked in goals/tracking, not here. Reduced 7589 → 486 bytes.
- Refs: backup tar (path memory/topics/commitments-archive-2026-10-29.md)

### config-reconcile.md

- Status: reduced-tombstone
- What: Deployed-vs-repo opencode.jsonc reconcile record, 2026-10-25.
- Comment: Closed one-time reconcile; config state is read live, not from here. Reduced 2526 → 453 bytes.
- Refs: backup tar (path memory/topics/config-reconcile.md)

### drew-profile-import.md

- Status: kept-live-reference
- What: Drew profile from the 2026-10-05/09 memory imports: Osseo WI, America/Chicago, SRE/platform background, Nix/NixOS, dezren39 + developing-today repos, stack and communication preferences.
- Comment: The consolidated profile record behind ~/USER.md; one of the salvage-checked sources for durable personal facts.
- Refs: none

### external-comms-rule-2026-11-05.md

- Status: kept-standing-rule
- What: External-comms rule ratified by Drew 2026-11-05: anything sent outside our own repos/channels under Drew's or a fleet identity needs per-item pre-approval, same-pass surfacing with the link (#176 shape only), or a written allowlist entry.
- Comment: Standing rule, also in ~/AGENTS.md; the Aster #alignment allowlist entry is recorded here.
- Refs: ~/AGENTS.md; ~/workspace/scratch/external-comms-audit-2026-11-05/report.md

### facts-archive-2026-10-29.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md facts offload, 2026-10-29 size pass.
- Comment: Closed archive; durable facts were distilled into the 2026-12-17 tight MEMORY.md. Reduced 6507 → 468 bytes.
- Refs: backup tar (path memory/topics/facts-archive-2026-10-29.md)

### free-model-switch-2026-11-14.md

- Status: reduced-tombstone
- What: Free-model seating/switch and Zen shelf fix record, 2026-11-14.
- Comment: Closed event record; current routing lives in topics/model-routing.md and ~/AGENTS.md. Reduced 8562 → 491 bytes.
- Refs: backup tar (path memory/topics/free-model-switch-2026-11-14.md)

### google-ai-pro.md

- Status: kept-live-reference
- What: Google AI Pro (5 TB) + three family accounts + harness doctrine (2026-10-21): Jules ≈100 actions/day per account, $10/mo GCP credits, never buy PAYG top-ups.
- Comment: Live reference for the Google AI Pro arrangement; detail pointer in ~/MEMORY.md.
- Refs: ~/memory/topics/google-ai-pro.md (MEMORY.md pointer target)

### id-program-2026-10-28.md

- Status: reduced-tombstone
- What: Drew's 2026-10-28 15-item directive list + execution orders for the ID programme.
- Comment: Closed directive set; superseded by the 2026-12-14 PM/ID programme. Reduced 16515 → 513 bytes.
- Refs: developing-today/code#25896 series; backup tar (path memory/topics/id-program-2026-10-28.md)

### in-flight-log.md

- Status: kept-live-reference
- What: In-flight reasoning log skill (installed 2026-10-24 from Drew-supplied zip): opt-in append-only event journal for explicitly requested complex tasks; journals live in ~/hatch-personal/docs/events/.
- Comment: Skill still installed at ~/workspace/custom-skills/in-flight-reasoning-log/; this file is its provenance + usage record.
- Refs: ~/workspace/custom-skills/in-flight-reasoning-log/; ~/hatch-personal/library/skills/in-flight-reasoning-log/ (commit d8c39a6)

### inbox-archive-2026-10-29.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md inbox offload, 2026-10-29 size pass.
- Comment: Closed archive; no live follow-up. Reduced 4042 → 421 bytes.
- Refs: backup tar (path memory/topics/inbox-archive-2026-10-29.md)

### janitor-archive-correction-2026-11-07.md

- Status: reduced-tombstone
- What: Correction record (Drew, 2026-11-07) on the janitor archive branch.
- Comment: Closed correction; no live follow-up. Reduced 3348 → 449 bytes.
- Refs: backup tar (path memory/topics/janitor-archive-correction-2026-11-07.md)

### laptop-agent.md

- Status: kept-machine-fact
- What: Laptop-agent is the single point of entry for fleet laptop work (Drew, 2026-11-04): daemon on laptop :4799 (tailnet only, token auth) + sandbox client/broker, built under code#5343.
- Comment: Still the designated route; the channel has been down since 2026-12-14, which blocks the work classes that depend on it.
- Refs: developing-today/code#5343; ~/TOOLS.d/laptop.md

### laptop-cleanup.md

- Status: reduced-tombstone
- What: Laptop unmerged-work cleanup record, 2026-10-24 (48h freeze rule).
- Comment: Closed cleanup event; no live follow-up. Reduced 5075 → 428 bytes.
- Refs: backup tar (path memory/topics/laptop-cleanup.md)

### laptop-opencode-config.md

- Status: reduced-tombstone
- What: Laptop opencode config cleanup directives, 2026-10-25.
- Comment: Closed cleanup record; laptop config is read live when the channel is up. Reduced 1859 → 457 bytes.
- Refs: backup tar (path memory/topics/laptop-opencode-config.md)

### laptop-remote-access.md

- Status: kept-machine-fact
- What: Laptop remote access solved (2026-10-21): Framework laptop `amd`, tailnet amd-6 = 100.99.113.103, verified SSH as user `user` over Tailscale via the runtime proxy CONNECT tunnel.
- Comment: The access mechanics record; day-to-day route order (Desktop Commander → laptop-agent → SSH) is in ~/TOOLS.d/laptop.md.
- Refs: ~/TOOLS.d/laptop.md

### legacy-salvage-2026-12-20.md

- Status: salvage-record
- What: Salvage note created during the 2026-12-20 lean pass: records what the deleted pre-2026-12-06 daily notes were, where their full text lives, and the durable-facts checklist verified present elsewhere before deletion.
- Comment: Also flags that people/groups pages cite line numbers in memory/2026-09-30.md, whose text now survives only in the backup tar.
- Refs: ~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst (sha256 a7af5513…e974b); R2 backup archer-backup-2026-12-17/

### library-build-out.md

- Status: kept-live-reference
- What: Library build-out (2026-10-21): dezren39/hatch `library/` (13 toolchain setup-cycle docs, ai-plans, hardware, submodule registry) and hatch-personal `library/` (private plans + inventory).
- Comment: Live structural reference for both repos' library trees.
- Refs: dezren39/hatch commits 387382f, a7a55fe; hatch-personal commits ffcb73d, fd2fb83, 00208df

### library-follow-up-rules.md

- Status: kept-standing-rule
- What: Library follow-up rules (Drew, confirmed 2026-10-21): the "Jerry" segment was an interjection, not Drew; Turso material private from 2026-10-21; conflicts via PR+merge, no reviews.
- Comment: Standing rules for library work in both repos.
- Refs: ~/memory/topics/library-follow-up-rules.md (MEMORY.md pointer target)

### memory-diet-overflow-2026-10-28.md

- Status: reduced-tombstone
- What: Full text of MEMORY.md entries shortened in the 2026-10-28 diet.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite of MEMORY.md. Reduced 18003 → 476 bytes.
- Refs: backup tar (path memory/topics/memory-diet-overflow-2026-10-28.md)

### memory-diet-overflow-2026-10-31.md

- Status: reduced-tombstone
- What: Full text of MEMORY.md bullets shrunk in the 2026-10-31 Tier-1 diet pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 4463 → 484 bytes.
- Refs: backup tar (path memory/topics/memory-diet-overflow-2026-10-31.md)

### memory-full-text-2026-10-29.md

- Status: reduced-tombstone
- What: Full original text of MEMORY.md entries condensed 2026-10-29 (Oct 2026 rulings archive).
- Comment: Closed archive; rulings of record live in ~/AGENTS.md and the tight MEMORY.md. MEMORY.md's Reference archives section still points here — repointing is suggested trim #1, pending Drew. Reduced 26448 → 596 bytes.
- Refs: backup tar (path memory/topics/memory-full-text-2026-10-29.md)

### memory-overflow-2026-11-08.md

- Status: reduced-tombstone
- What: Complete verbatim MEMORY.md as it stood before the 2026-11-08 rearchitecture.
- Comment: Closed archive; also preserved in the 2026-12-17 R2 backup. MEMORY.md still points here — same pending trim #1. Reduced 41047 → 593 bytes.
- Refs: R2 backup archer-backup-2026-12-17/; backup tar (path memory/topics/memory-overflow-2026-11-08.md)

### meta-console-read.md

- Status: reduced-tombstone
- What: One-time Meta console read, 2026-10-25: High Usage plan windows + PAYG figures.
- Comment: Closed snapshot; quota state is read live from the console/registry per the AGENTS.md measurement gate. Reduced 2188 → 506 bytes.
- Refs: backup tar (path memory/topics/meta-console-read.md)

### meta-muse-two-things.md

- Status: kept-live-reference
- What: Meta Muse — two things, one name (Drew, 2026-10-25): the assistant (Power subscription, not a pool) vs the API-driven Muse plan used via OpenCode's `meta` provider (plan quota only, never PAYG spill).
- Comment: Standing disambiguation; the pool-map pointer in ~/MEMORY.md leads here and to the provider-quota registry.
- Refs: none

### model-efficiency-discipline.md

- Status: kept-live-reference
- What: Model-efficiency discipline (Drew, 2026-10-25): never more model than the task needs — the routine/standard/hard ladder, Astra gated, measurement gate, pools burned to 100%.
- Comment: Live doctrine; role requirements (not model pins) are resolved live per Decision 008.
- Refs: ~/memory/topics/model-routing.md

### model-routing.md

- Status: kept-live-reference
- What: Model routing record (from 2026-10-25/26): role ownership in the main chat, canonical role values in the code repo's .opencode/opencode.jsonc, route pools live via code PR #915/#921.
- Comment: Live reference; role changes land only via repo PR, never by hand-editing deployed configs.
- Refs: developing-today/code PR #921, PR #915; developing-today/code .opencode/opencode.jsonc

### multi-provider-session.md

- Status: reduced-tombstone
- What: Status/resume record for multi-provider session ses_e93894d2, 2026-10-25.
- Comment: Closed session record; session long ended. Reduced 12022 → 446 bytes.
- Refs: backup tar (path memory/topics/multi-provider-session.md)

### muse-cli-correction.md

- Status: reduced-tombstone
- What: Correction record 2026-10-21: the Muse CLI was installed at ~/.local/bin/muse all along.
- Comment: Closed correction; fact noted, no live follow-up. Reduced 1506 → 460 bytes.
- Refs: backup tar (path memory/topics/muse-cli-correction.md)

### muse-direct-door.md

- Status: reduced-tombstone
- What: Muse direct-door protocol reverse-engineering record, 2026-10-30.
- Comment: Closed investigation; door state is read from live config/registry per ~/AGENTS.md. Reduced 9183 → 472 bytes.
- Refs: backup tar (path memory/topics/muse-direct-door.md)

### muse-dot-bridge.md

- Status: kept-live-reference
- What: Muse→Dot bridge decision (2026-10-24): use Slack for now (Developing Today workspace); the custom mailbox-MCP idea is deferred — no public Dot API exists.
- Comment: Live arrangement record: the Muse↔Aster arrangement stands; contact runs through Drew's Slack account.
- Refs: none

### nix-cache.md

- Status: reduced-tombstone
- What: nix-cache build-out record, 2026-10-05.
- Comment: Closed build record; no live follow-up. Reduced 1571 → 395 bytes.
- Refs: backup tar (path memory/topics/nix-cache.md)

### nix-cache-benchmark.md

- Status: reduced-tombstone
- What: nix-cache benchmark record, 2026-10-05.
- Comment: Closed benchmark; figures are historical only. Reduced 1462 → 412 bytes.
- Refs: backup tar (path memory/topics/nix-cache-benchmark.md)

### nix-cache-experiments-2026-10.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload of Oct 2026 nix-cache experiments.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 3099 → 457 bytes.
- Refs: backup tar (path memory/topics/nix-cache-experiments-2026-10.md)

### nix-symlinked-store.md

- Status: kept-machine-fact
- What: Nix symlinked store (2026-09-30): /nix is a symlink to /home/hatch/nix-persist; allow-symlinked-store + the LD_PRELOAD taint-shim make nix 2.35.2 work in this sandbox.
- Comment: Core machine fact — explains most sandbox nix behaviour and build quirks.
- Refs: none

### notes-system.md

- Status: kept-live-reference
- What: Notes system — Emanote Zettelkasten: dezren39/zettel + developing-today/zettel + one private third; Drew brain-dumps, Muse explodes into small interlinked DATETIME-id notes, commit+push.
- Comment: Goal is ACTIVE per Drew (2026-11-07); standing workflow record.
- Refs: dezren39/zettel, developing-today/zettel

### nov15-rulings-detail-2026-11-15.md

- Status: reduced-tombstone
- What: Detail of the 2026-11-15 late rulings batch (weights defect, PR #10553).
- Comment: Closed rulings detail; surviving rulings are distilled in ~/MEMORY.md / ~/AGENTS.md. Reduced 4015 → 495 bytes.
- Refs: PR #10553 (repo as recorded in the file); backup tar (path memory/topics/nov15-rulings-detail-2026-11-15.md)

### oci-servers-chat.md

- Status: reduced-tombstone
- What: OCI servers side-chat record + free-tier correction, 2026-10-20.
- Comment: Closed; Oracle/OCI stood down 2026-10-31 per ~/MEMORY.md — not a backend. Reduced 5231 → 460 bytes.
- Refs: backup tar (path memory/topics/oci-servers-chat.md)

### omnibin.md

- Status: kept-machine-fact
- What: omnibin final setup (2026-09-30): nix-native via `nix run github:fzakaria/omnibin`, bash wrapper gives every exec `program@version` support; FUSE impossible in this sandbox (mknod denied).
- Comment: Machine fact for tool installation in the sandbox.
- Refs: none

### openchamber-session-review.md

- Status: reduced-tombstone
- What: OpenChamber session review + burn order, 2026-10-24.
- Comment: Closed review; burn order executed at the time. Reduced 8368 → 433 bytes.
- Refs: backup tar (path memory/topics/openchamber-session-review.md)

### openclaw-laptop.md

- Status: kept-live-reference
- What: OpenClaw on the laptop (installed 2026-10-26): self-hosted AI gateway on `amd` as a peer intelligence source; config in developing-today/code home/openclaw/, PR #1025 merged; gateway on tailnet port 18789.
- Comment: Live install record; gateway token lives only on the laptop (~/.secrets/openclaw/, never copied here).
- Refs: developing-today/code PR #1025 (merged 050a8da2)

### openclaw-privacy-backup-2026-10-28.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-10-29 size pass (OpenClaw privacy + backup).
- Comment: Closed archive; the OpenClaw install record is kept in topics/openclaw-laptop.md. Reduced 2200 → 493 bytes.
- Refs: backup tar (path memory/topics/openclaw-privacy-backup-2026-10-28.md)

### opencode-go-workspaces.md

- Status: kept-machine-fact
- What: OpenCode Go workspaces — Lab/Personal/Home: Lab credential active since 2026-10-25; the 402s were the API-key path, not plan exhaustion; Home has no plan and stays out of rotation.
- Comment: Machine/account fact that prevents repeating the "Personal is out of funds" error.
- Refs: none

### pm-dashboard.md

- Status: reduced-tombstone
- What: PM dashboard slices 1–3 build record, 2026-10-25.
- Comment: Closed build record; PM programme state lives in ~/MEMORY.md / code#25896. Reduced 6699 → 443 bytes.
- Refs: developing-today/code#25896; backup tar (path memory/topics/pm-dashboard.md)

### projects-import.md

- Status: kept-live-reference
- What: Projects (memory import): Engineering Research Ledger, Coding Model Explorer, the custom OpenCode harness project, and the automation-architecture line.
- Comment: Imported project catalogue; the reference for what those named projects are.
- Refs: none

### provider-auth-renewal-2026-11-05.md

- Status: kept-standing-rule
- What: Provider browser-auth auto-renewal — standing rule (Drew, 2026-11-05): no provider integration may depend on a browser cookie/session that silently expires; every browser-dependent auth needs auto-renewal or a long-lived token.
- Comment: Standing rule; full auth inventory lives in the provider-quota registry.
- Refs: provider-quota-registry.md (~/workspace/goals/keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md)

### reflective-occasion.md

- Status: kept-live-reference
- What: Reflective occasion (2026-10-24): the first authentic in-flight event at Drew's invitation; central finding — the name "Archer" was settled 2026-09-28 and every durable record agreed.
- Comment: The identity record behind ~/IDENTITY.md's current form; journal is local-only, uncommitted.
- Refs: ~/hatch-personal/docs/events/20261024T071519451632Z-reflective-occasion-abace8/EVENT.md; ~/workspace/custom-skills/reflective-event-archive/

### repo-issue-sweeps.md

- Status: reduced-tombstone
- What: Repo issue sweeps record, 2026-10-17.
- Comment: Closed record; sweeps were superseded by the work-loop system (itself paused by the 2026-12-17 full stop). Reduced 1906 → 465 bytes.
- Refs: backup tar (path memory/topics/repo-issue-sweeps.md)

### repo-split.md

- Status: kept-machine-fact
- What: Repo split (2026-09-30): personal files live in private dezren39/hatch-personal and are symlinked back to their original paths; dezren39/hatch is public and holds tooling/docs/avatars only.
- Comment: Explains why ~/memory and ~/workspace/goals resolve into hatch-personal — the fact both reduction lanes worked against.
- Refs: dezren39/hatch-personal, dezren39/hatch

### repo-update-workflows.md

- Status: reduced-tombstone
- What: Repo update workflows (OpenCode/OpenChamber) build record, 2026-10-25.
- Comment: Closed build record; the workflows live in the repos themselves. Reduced 9913 → 459 bytes.
- Refs: backup tar (path memory/topics/repo-update-workflows.md)

### saas-pricing-side-chat.md

- Status: reduced-tombstone
- What: SaaS pricing/usage/scaling side-chat record, 2026-10-20 (chat 8e3e6c05).
- Comment: Closed chat record; no live follow-up. Reduced 1972 → 440 bytes.
- Refs: backup tar (path memory/topics/saas-pricing-side-chat.md)

### session-change-rule.md

- Status: kept-standing-rule
- What: Session-change rule + Meta-burn placement directives (2026-10-25): never stop or switch a working session mid-run; changes land at natural breaks.
- Comment: Standing rule, also carried in ~/MEMORY.md.
- Refs: none

### size-pass-archive-2026-10-30.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-10-30 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 23438 → 445 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-10-30.md)

### size-pass-archive-2026-11-01.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-01 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 912 → 443 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-01.md)

### size-pass-archive-2026-11-02.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-02 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 7823 → 444 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-02.md)

### size-pass-archive-2026-11-03.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-03 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 27686 → 445 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-03.md)

### size-pass-archive-2026-11-04.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-04 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 6259 → 444 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-04.md)

### size-pass-archive-2026-11-07.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-07 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 957 → 443 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-07.md)

### size-pass-archive-2026-11-16.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-11-16 size pass.
- Comment: Closed archive; superseded by the 2026-12-17 tight rewrite. Reduced 7627 → 444 bytes.
- Refs: backup tar (path memory/topics/size-pass-archive-2026-11-16.md)

### standing-deliveries.md

- Status: reduced-tombstone
- What: Standing deliveries list accepted 2026-10-09 (morning readout etc.).
- Comment: Closed list; the morning-day-start-readout cron was deleted 2026-12-17 and remaining automation is paused by the full stop. Reduced 1364 → 518 bytes.
- Refs: backup tar (path memory/topics/standing-deliveries.md)

### standing-rules.md

- Status: kept-standing-rule
- What: Standing rules (2026-10-21 mega-brief): never touch the vertexinc org; merge commits preferred, never force-push main; hatch-personal is for private material generally; doc practice conventions.
- Comment: The mega-brief original behind the AGENTS.md/MEMORY.md standing-rules sections; Drew's 2026-10-31 order keeps the critical set in both charter files.
- Refs: ~/AGENTS.md, ~/MEMORY.md

### stewardship-commission.md

- Status: kept-live-reference
- What: Stewardship commission (adopted 2026-10-24 at Drew's instruction): the Commission + Operating Charter v0.1 package, installed as the stewardship skill with a private archive copy.
- Comment: Live authority record; operational state lives in tracked item goal_e2e8b09c5af5 and its goal workspace.
- Refs: tracked goal_e2e8b09c5af5; ~/workspace/custom-skills/stewardship/SKILL.md; ~/hatch-personal/library/skills/stewardship/

### supabase.md

- Status: kept-live-reference
- What: Supabase (2026-10-20, superseded in part 2026-11-01): original project muse-dev crashed 2026-10-30; cutover to muse-dev2 (ref keihfchslgjetkmnmzra) restored from the laptop pgdump in R2 and census-verified.
- Comment: Live reference — dev2 is the current project; the 2026-10-20 "ACTIVE_HEALTHY" text in the file is historical.
- Refs: developing-today/code#2796

### testing-doctrine-2026-11-04.md

- Status: kept-standing-rule
- What: Testing doctrine (Drew, 2026-11-04): property-based tests where code has meaningful invariants, model-based test generation where a spec/model exists, every automated test names its oracle.
- Comment: Standing doctrine, also carried in ~/AGENTS.md.
- Refs: ~/AGENTS.md

### transport-2026-11-15.md

- Status: reduced-tombstone
- What: Transport record 2026-11-15: named tunnel, iroh probes, migration.
- Comment: Closed event record; the live multi-transport programme is the code#13926 epic + goal goal_c32a25552ada. Reduced 6207 → 494 bytes.
- Refs: developing-today/code#13926; goal goal_c32a25552ada; backup tar (path memory/topics/transport-2026-11-15.md)

### turso-meta-chat.md

- Status: reduced-tombstone
- What: Turso meta side-chat record, 2026-10-20 (chat 508f0d06).
- Comment: Closed chat record; live Turso/D1 state is in ~/MEMORY.md (queue cutover, writers). Reduced 16086 → 463 bytes.
- Refs: backup tar (path memory/topics/turso-meta-chat.md)

### two-chatgpt-accounts.md

- Status: kept-machine-fact
- What: Two ChatGPT accounts in OpenCode — mechanics: one credential slot per provider per server; the two working patterns are two codex-proxy providers or two servers with separate data homes.
- Comment: Machine fact; Drew asked 2026-10-24 and no choice was made — the patterns remain the options if it comes up again.
- Refs: none

### worlds-rulings-2026-11-04.md

- Status: kept-live-reference
- What: Worlds program rulings C1–C4 (Drew, 2026-11-04): C1 licensing — no GPL for our own code's dependencies (firm), user-upload GPL support explicitly still open; C2 capability posture corrected.
- Comment: Live rulings record; posted on the owning code issues with a tracker summary.
- Refs: developing-today/code#5955 (tracker), code#5984 (comment 6650953359), code#5977 (comment 6650953863)

---

## Other memory areas

### Daily notes (~/memory/YYYY-MM-DD.md)

- Status: kept-live-reference (13 files kept) / reduced (66 files deleted)
- What: Day-by-day run history. Kept whole: 2026-12-06 → 2026-12-18 (13 files, 6,445,362 bytes after the pass; a 2026-12-20 note has since been created by the memory job). Deleted: 66 files, 2026-09-28 → 2026-12-05, 58,121,627 bytes — sampled and grep-checked first; every durable fact in them was verified present in ~/MEMORY.md, ~/USER.md, people/joyce.md or topics/drew-profile-import.md.
- Comment: Per MEMORY.md's own hygiene rule the dailies were never the durable record; the deleted range survives only in the backup tar.
- Refs: ~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst; ~/memory/topics/legacy-salvage-2026-12-20.md

### People (~/memory/people/, 7 files)

- Status: kept-live-reference
- What: INDEX.md + six person pages — joyce.md, sol.md, claudio-braga.md, david-hoffman.md, michael-guth.md, shamika-smith.md (11,731 bytes total, unchanged by the pass).
- Comment: Every page carries recorded relationship facts, so none qualified as an empty template for removal. Known gap: INDEX.md references a Felix page but no people/felix.md exists in the tree — left as found.
- Refs: ~/memory/people/INDEX.md

### Groups (~/memory/groups/, 2 files)

- Status: kept-live-reference
- What: INDEX.md + triage-systems-cloud-ops-standup.md (3,189 bytes total, unchanged by the pass).
- Comment: The one group page carries facts; nothing removed.
- Refs: ~/memory/groups/INDEX.md

### ~/MEMORY.md (curated long-term memory)

- Status: kept-live-reference (not reduced)
- What: The curated record — 180 lines / 50,249 bytes at the pass (rewritten tight 2026-12-17). The 2026-12-20 pass did not edit it; six suggested trims are recorded in the reduction report for Drew's review: (1) repoint the Reference-archives bullets that now land on the memory-full-text/memory-overflow tombstones; (2) flag-holds block compression — Drew-decision only, never agent-trimmed; (3) collapse completed programme lines to pointer lines; (4) refresh or pointer-trim the fast-dating status lines (quota-view date, Feed date, Discord nudge, expired integrator leases); (5) add one global note that pre-2026-12-06 daily-note citations resolve to the backup tar; (6) Standing-rules/AGENTS.md duplication explicitly NOT a trim candidate (Drew's 2026-10-31 both-files order).
- Comment: Applying the trims is the main open item on the memory side; the census above already reflects trim #1's targets.
- Refs: ~/workspace/lean-backup-2026-12-18/MEMORY-REDUCTION-REPORT.md (Suggested trims section)
