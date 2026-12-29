# Census — programmes, goals, projects, and memory topics (lean-system inventory)

Created: 2026-12-20 · Gathered by: Muse Archer (3 census passes) · GitHub states verified 2026-12-20 via the gh CLI

Ordered by Drew 2026-12-20: list every programme, goal, live project, and topic — kept and reduced — each with its status, a comment, and its top references. This census is the companion record to the 2026-12-20 lean reduction (goal workspaces 2.67 GiB → 14.3 MiB; memory 65.1 MB → 6.7 MB).

**Backup of record:** everything reduced or removed in the lean pass survives in `backup-2026-12-18.tar.zst` (482,057,971 bytes, 102,385 files, sha256 `a7af5513caa07f9806cb6c4170af58ac427cb1c51cc0c52808f56c79e65e974b`), held locally at `~/workspace/lean-backup-2026-12-18/`, on R2 (`hatch-personal-large-files/lean-backup-2026-12-18/`), and on Google Drive (file `1T876YcHCOC6Ffxc4qPPtesExDJE0jdyw`). Deletion manifests and both reduction reports sit beside it and are copied into this folder's `sources/`.

**Status taxonomy.** Goals: `active` (live programme, not cron-dependent) · `blocked` (waiting on a person or a dead channel) · `held` (waiting on a Drew decision, a permission, or an external step) · `inactive-paused` (was automation-driven; stopped by Drew's 2026-12-17 full stop) · `pending` (defined, deliberately not started) · `completed-removed` (done with evidence; workspace removed, content in the backup) · `unknown-stale` (no goal record and no completion or activity evidence). Topics: `kept-standing-rule` · `kept-live-reference` · `kept-machine-fact` · `salvage-record` · `reduced-tombstone` (full text in the backup).

**Counts.** Goals (66): active 4 · blocked 4 · held 10 · inactive-paused 18 · pending 6 · completed-removed 8 · unknown-stale 16.
Topics (88): kept-standing-rule 10 · kept-live-reference 20 · kept-machine-fact 12 · salvage-record 1 · reduced-tombstone 45.

---

## Part 1 — Goals, programmes, and projects, grouped by status

### Status: active (4)

### multi-transport-reach-any-protocol-as-a-carrier-for-the-p2p-id-fleet-stack

- Status: active
- What: Long-term goal (personal goal goal_c32a25552ada): make the P2P/ID/fleet stack reachable over many alternate transports, each adapter declaring its level, asymmetric paths first-class.
- Comment: Programme filed 2026-11-23 and still in the design/queue stage — nothing built yet; not cron-driven, so the full stop does not pause it, but no lane is currently dispatched on it.
- Refs: developing-today/code#13926 (epic), developing-today/code#13929 (transport-adapter contract design), fleet task 21620 (slice S1, queued)
- Size: 667 bytes

### super-app-on-the-id-graph-social-world-arcade-and-game-launcher

- Status: active
- What: Build Super (personal goal goal_465ff12ad9ff): a Habbo-style 2.5D social world + game launcher on the ID graph — hotel/bar/arcade/backroom/warehouse + tubes, replay, leaderboards, offline play.
- Comment: Core is on main (PR #27676 + #27705 merged 2026-12-18, with a skipped-checks validation debt on code#27678); the 289-item scorecard stands at 118 implemented / 136 partial / 35 absent, and the hosted-edition deployment (code#27686) plus the latency re-run are the top owed items.
- Refs: developing-today/code#27657 (delivery epic) + children #27658–#27668; PR #27676, PR #27705, PR #27680 (granular breakdown), PR #27696 (doc index); gap issues #27681–#27692; hidden_files/verification-super-impl-2026-12-18.md, hidden_files/verification-platform-2026-12-18.md
- Size: 153,962 bytes

### unified-pm-id-platform-and-fleet-deploy-release-system

- Status: active
- What: Unified PM/ID platform (personal goal goal_80761ea8c497): one system, two apps (PM + ID), all builds/deploys through the fleet binary, Git tags as the system of record.
- Comment: Design and version-algebra spec are landed and closed; the #25900 version core is implemented locally but its push timed out 2026-12-17 and still has no PR, PR #25964 (Worker source preservation) is open, and the ~90-minute status-report cron is disabled under the full stop (report #51 was the last).
- Refs: developing-today/code#25896 (epic) + series #25897–#25914; PR #25917 (design), PR #25950 (version algebra), PR #25942 (deploy wrappers), PR #25964 (open); developing-today/code#25900 (version core, push owed)
- Size: 68,902 bytes

### zettelkasten-notes-system-emanote-repos

- Status: active
- What: Drew's Emanote Zettelkasten notes system — Muse explodes his brain-dumps into small interlinked datetime-ID notes, commits and pushes, and spins out the tasks they imply.
- Comment: A standing system Drew confirmed ACTIVE on 2026-11-07; it is not cron-driven — it advances interactively whenever he provides brain-dumps, so the full stop does not pause it.
- Refs: none recorded
- Size: 550 bytes

### Status: blocked (4)

### discord-login-setup-for-iroh-community-access

- Status: blocked
- What: Drew signs into Discord in the laptop's stock Chromium and joins the Iroh server so Archer can read its channels.
- Comment: Tracked item goal_b0df66284adf, active and blocked on Drew alone — the sign-in is a step only he can do; the daily nudge cron is disabled under the full stop.
- Refs: iroh.computer/discord (join route, per GOAL.md)
- Size: 2,514 bytes

### laptop-remote-access-amd-framework-laptop-multiple-methods

- Status: blocked
- What: Give Muse several independent working routes into Drew's Framework laptop (amd): Antigravity Remote Control, Tailscale, SSH, Claude/Codex Remote Control, OpenCode remote, Desktop Commander.
- Comment: Blocked on the laptop channel, down continuously since 2026-12-14; the Desktop Commander door at commander.security.cab still answers (401 probe, 2026-12-18) even while the ssh/agent legs are down.
- Refs: none recorded
- Size: 3,406 bytes

### openclaw-slack-channel-archer-style-app-setup-muse-doing-it

- Status: blocked
- What: Create an OpenClaw Slack app the way the Archer app was built, install it to Developing Today, file the tokens in Bitwarden, and wire channels.slack on the laptop.
- Comment: All execution is on the laptop (OpenClaw home, nix rebuild, verification), and the laptop channel has been down since 2026-12-14.
- Refs: Slack app A0CBTJAR4S1 (Archer app, the manifest template, per GOAL.md); Bitwarden secret names openclaw.slack-bot-token / openclaw.slack-app-token (targets, per GOAL.md)
- Size: 634 bytes

### openclaw-whatsapp-channel-needs-drew-present-for-qr-pairing

- Status: blocked
- What: Link OpenClaw's WhatsApp channel by QR pairing on the laptop, with Drew's number as the allowlist.
- Comment: Needs two things that are both unavailable: Drew present with his phone for the QR scan, and the laptop channel (down since 2026-12-14).
- Refs: developing-today/code#1029
- Size: 532 bytes

### Status: held (10)

### basement-electrician-dedicated-20a-circuits-for-server-room

- Status: held
- What: Engage an electrician to run 4–16 dedicated 20A circuits from the panel to the basement server room.
- Comment: No electrician candidate is recorded yet; one of the six physical on-site items carried as a single checklist in the decisions ledger, and it gates the home lab build-out.
- Refs: developing-today/code#1105 (execution ticket), epic developing-today/code#1083, parent developing-today/code#6066; fleet task 2998 / PR #2367 (2026-10-29 quote brief, per GOAL.md)
- Size: 1,587 bytes

### developing-today-llc-annual-report-filing

- Status: held
- What: File the Wisconsin annual report for DEVELOPING.TODAY LLC (Bizee final notice; was due September 30).
- Comment: GOAL.md records Muse offered to file it and is awaiting Drew's decision; the due date has passed, so late fees/revocation risk are in play until he rules.
- Refs: none recorded
- Size: 381 bytes

### efficient-use-of-codespaces-actions-and-blacksmith

- Status: held
- What: Use GitHub Pro capacity (3,000 Actions minutes, 180 Codespaces core-hours) and Blacksmith runners efficiently.
- Comment: GOAL.md (2026-11-08) says mostly answered and built, dormant since 2026-11-02, with two Drew-side gates left: the incomplete gh codespace scope authorization and his call on the org Team plan.
- Refs: developing-today/code PR #855 (Codespaces pilot); dezren39/fleet repo (umbrella, per GOAL.md); fleet task 10478 / developing-today/code#5477 (codespace scope); files/battleships-gha-codespaces-investigation-2026-11-02.md
- Size: 61,783 bytes

### forks-org-cleanup-unchanged-clones-out-of-developing-today-forks

- Status: held
- What: Decide whether developing-today-forks should hold only actively-changed forks, moving clean clones to an archive org.
- Comment: Census classification was done 2026-10-21 (158 clean clones, 413 behind-upstream, 44 true forks); the next step is Drew deciding the archive org name.
- Refs: none recorded
- Size: 907 bytes

### gmail-email-categorization-rules

- Status: held
- What: Gmail labels/rules to categorize Drew's mail into Finance, Government, Dev, Newsletters, Promotions, and Political.
- Comment: Labels were created and applied to existing mail; one more Gmail permission is still needed to turn on automatic filing of new mail.
- Refs: none recorded
- Size: 413 bytes

### laptop-lan-network-fix-ipv6-latency

- Status: held
- What: Fix the laptop LAN's IPv6 (ULA-only, no upstream) and ~300–470ms round-trip times, likely router/ISP-side.
- Comment: PARKED by Drew's ruling 2026-11-08 — stays parked, not dropped; the commandcode-proxy workaround has been in place since 2026-10-25.
- Refs: none recorded
- Size: 949 bytes

### muse-cli-finish-wiring-login-opencode-code-repo-quota-behaviour

- Status: held
- What: Finish Muse CLI wiring: subscription login, quota-exhaustion behaviour on both payment paths, OpenCode integration, and setup in the code repo.
- Comment: Step 1 (muse login) has to be done WITH Drew via a device code, so the wiring is waiting on a session with him.
- Refs: none recorded
- Size: 1,399 bytes

### set-up-1password-op-so-muse-can-manage-secrets-itself

- Status: held
- What: Get the 1Password CLI (op) fully working for Muse — sign-in, vault access, secret set/get — beyond browser mode.
- Comment: op is installed but unused; the remaining step is a one-time auth coordination with Drew, and Bitwarden remains the only working vault path meanwhile.
- Refs: none recorded
- Size: 502 bytes

### stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs

- Status: held
- What: Stand up the home lab cluster — talm, Talos, Cozystack, Postgres, RustFS — under the home lab build-out programme.
- Comment: Execution tickets were filed 2026-11-04, but the physical bring-up they depend on (racking, switches, interconnect under code#6066) has not happened; Cozystack adoption itself is settled.
- Refs: developing-today/code#1086 (TALM + Talos bootstrap), developing-today/code#1087 (Cozystack platform), programme epic developing-today/code#1817, parent developing-today/code#6066
- Size: 111,708 bytes

### unusual-charge-watch

- Status: held
- What: A daily read-only check of Drew's linked bank transactions flagging unusual merchants, amounts, or duplicates.
- Comment: Not paused by the full stop — Drew cancelled this watch and its stewardship METAPAY scan himself on 2026-11-22; GOAL.md says do not resume either without his fresh instruction.
- Refs: none recorded
- Size: 1,107,194 bytes

### Status: inactive-paused (18)

### airthings-device-monitoring

- Status: inactive-paused
- What: Polls the Airthings Consumer API into a local SQLite store and alerts when a reporting device goes silent for over 12 hours.
- Comment: Timer/cron-driven polling; its fleet timer is among those stopped by the 2026-12-17 full stop.
- Refs: none recorded
- Size: 1,836 bytes

### chatgpt-data-export-ready-email-watch

- Status: inactive-paused
- What: Watches Gmail for OpenAI's "Your data export is ready" email and notifies Drew before the ~24-hour download link expires.
- Comment: The scheduled Gmail check is disabled under the full stop; whether the export email ever arrived is not recorded in the workspace.
- Refs: none recorded
- Size: 454 bytes

### code-repo-issue-resolution

- Status: inactive-paused
- What: Felix's standing lane operation that picks up and resolves developing-today/code issues with 2–4 parallel subsessions.
- Comment: This is the Felix seat's workspace, not Archer's; its lane-check and seat-keeper crons are among those disabled by the full stop.
- Refs: fleet queue claims under worker "felix"; ~/.local/state/fleet/shortlist.json
- Size: 20,106 bytes

### crunchyroll-support-escalation-case-02444135-response-watch

- Status: inactive-paused
- What: Watches for a Crunchyroll support reply to Drew's 2026-10-19 escalation email and reminds him repeatedly once one lands.
- Comment: The several-times-a-day reply check is a cron and is disabled under the full stop; no reply is recorded in the workspace.
- Refs: Crunchyroll support case #02444135 (per GOAL.md)
- Size: 511 bytes

### daily-gmail-summary

- Status: inactive-paused
- What: One short morning summary of the last day's Gmail, limited to items needing attention (CI failures, mentions, shipping, bank alerts, name/project alerts).
- Comment: Daily cron-driven; the cron is among the 28 disabled 2026-12-17.
- Refs: none recorded
- Size: 3,336 bytes

### keep-the-four-repos-healthy

- Status: inactive-paused
- What: Keep developing-today/code, opencode, openchamber, and darwin-nix healthy via scheduled sweeps, triage, and the queue/orchestration machinery.
- Comment: The biggest automation owner (~65 crons at its height: repo sweeps, work loop, PR review, stewardship support) — all disabled by the full stop; kept state includes pr-review-state-b.json and the live provider-quota-registry.md.
- Refs: developing-today/code#1408 (Project #4 reconciliation failures), developing-today/code#6853 (queue lane-identity outage); hidden_files/provider-quota-registry.md
- Size: 9,126,600 bytes

### late-night-shift-priorities

- Status: inactive-paused
- What: The evening ritual of choosing the overnight shift's priorities, off-limits items, and spending cap with Drew.
- Comment: The nightly process stopped with the full stop; the most recent picks on record (Nov 16–17 candidates) were still awaiting Drew's reply.
- Refs: hidden_files/tonight-2026-11-16-candidates.md; developing-today/code#10868, developing-today-forks/opencode#2554, developing-today-forks/opencode#2555, PR #10314 (overnight candidates named in GOAL.md)
- Size: 3,611 bytes

### marketplace-deal-hunt-pc-parts

- Status: inactive-paused
- What: Watch Facebook Marketplace within 200 miles for mispriced desktops, drives, GPUs, and DDR4/DDR5 memory, bringing genuine deals to Drew before any seller contact.
- Comment: GOAL.md records the goal was closed as converted on 2026-11-08 — the hunt continues as a standing function (PHASE 2 of the boot-init-todo-check sweep), and that sweep machinery is disabled under the full stop.
- Refs: none recorded
- Size: 732 bytes

### model-deprecations-stealth-refreshes-watch

- Status: inactive-paused
- What: Daily watch for model deprecations and stealth refreshes across providers, feeding the AI plans doc and AInventory.
- Comment: Driven by the daily provider-model-watch-daily cron, disabled under the full stop; standing state lives outside the workspace in ~/hatch-personal/workspace/model-watch/.
- Refs: ~/hatch-personal/workspace/model-watch/ (LOG.md, COVERAGE.md, PROVIDERS.md, FREE-PROVIDERS.md, per GOAL.md)
- Size: 14,726 bytes

### morning-day-start-readout

- Status: inactive-paused
- What: A short morning readout for Drew — calendar, inbox items that matter, open tasks/deadlines, plus a STALLED section naming 48h-unmoved and Drew-blocked items.
- Comment: Not running; its cron was deleted outright at Drew's order on 2026-12-17 (not merely disabled), so it stays off unless he orders it recreated.
- Refs: none recorded
- Size: 694 bytes

### nix-real-store-mcpx-opencode-setup

- Status: inactive-paused
- What: Drew's standing nix programme — real store, mcpx imported and configured to parity, opencode with the mcpx plugin, fixes pushed back to his repos.
- Comment: A 15-minute cron drove it until done; that cron is disabled under the full stop. Kept state: hidden_files/schedule-state.json; GOAL.md names ~/notes/TODO.md as the source of truth.
- Refs: ~/notes/TODO.md; files/demo-script.md
- Size: 331,589 bytes

### pending-decisions-hourly-questions-for-drew

- Status: inactive-paused
- What: The standing ledger of decisions/questions waiting on Drew, drained by an hourly cron asking one or two at a time with full context.
- Comment: The processor cron is disabled under the full stop; the ledger stands at 354 items (226 answered / 121 dropped / 7 pending) and the kept live state file is hidden_files/pending-questions.json (~3.5 MB).
- Refs: hidden_files/pending-questions.json; side chat "Outstanding questions" (chat ea543680-c32e-4b97-bbf2-49b9f51b309d, per GOAL.md)
- Size: 3,548,050 bytes

### pet-care-schedule

- Status: inactive-paused
- What: Standing watch over Ronnie, Mary, and Oliver — vaccinations, Heartgard/Frontline cycles, food/medication reorders — reminding Drew only when something is due within 30 days.
- Comment: The weekly check is cron-driven and disabled under the full stop, so due-date watching is currently not happening.
- Refs: none recorded
- Size: 3,897 bytes

### resurface-id-next-horizons-discussion-1240-to-drew-on-triggers

- Status: inactive-paused
- What: Resurface the post-Phase-13 planning discussion (code#1240) to Drew when a trigger fires: Phase-12 queue completes, open app/id issues run low, or 7 days pass.
- Comment: The scheduled trigger check is disabled under the full stop, so no resurface can fire; the discussion itself is deliberately do-not-work until Drew engages.
- Refs: developing-today/code#1240 (discussion), developing-today/code#1235 (Path-to-Phase-12 queue), developing-today/code#1295 (resurface rule); ~/workspace/id-dashboard-push/horizons-state.json
- Size: 653 bytes

### stewardship-commission-recurring-review-and-dispatch

- Status: inactive-paused
- What: The hourly stewardship cycle — reconcile active goals and assignments, advance the most valuable authorized work by delegation, verify, and record each cycle.
- Comment: Driven by the hourly stewardship-cycle cron, disabled under the full stop; it last ran through cycle 844 on 2026-12-17.
- Refs: ~/workspace/custom-skills/stewardship/ (SKILL.md, COMMISSION.md, CHARTER.md); files/ADOPTION-RECEIPT.md
- Size: 69,838 bytes

### supabase-muse-dev-platform-backups

- Status: inactive-paused
- What: Owns the muse-dev Supabase project (agent/ci/ideas/ainventory schemas), the DIY backup system streaming to R2, and the Turso boundary.
- Comment: A standing system whose backup/coordination machinery is part of the automation stopped by the full stop; GOAL.md carries no dated status section.
- Refs: R2 bucket supabase-backups (named in GOAL.md); files/aa-event-log-design-2026-10-26.md
- Size: 72,384 bytes

### usage-billing-hub-token-quotas-per-service-saas-limits

- Status: inactive-paused
- What: One hub for AI plan token quotas and per-service SaaS limits, with a 15-minute quota gatherer feeding pool decisions.
- Comment: The gatherer/quota-plane machinery is cron-driven and stopped under the full stop; GOAL.md (2026-11-08 state) also carries two open machinery questions — the dead Turso quota sink and the stale Claude quota read.
- Refs: developing-today/code#1047 (hub epic), developing-today/code#1149 (quota plane), stage-3 epic developing-today/code#12694 + children #12695–#12701, PR #12702 (stage-3 design record); files/hub-design-2026-10-25.md, files/quota-plane-design-2026-10-26.md
- Size: 98,132 bytes

### weekly-token-usage-review

- Status: inactive-paused
- What: A weekly read-only review of agent token usage against the Oct 17–24, 2026 baseline, broken down by day, cron job, and interactive vs scheduled.
- Comment: Weekly cron-driven; the cron is among the 28 disabled 2026-12-17.
- Refs: references/scheduled-tasks-review-2026-10-22.md (filed 2026-10-25, per GOAL.md)
- Size: 66,232 bytes

### Status: pending (6)

### amazon-business-earn-10-back-up-to-100

- Status: pending
- What: Amazon Business Rewards promotion — earn 10% back (up to $100) by expanding the account to 2 users, by January 31, 2028.
- Comment: Defined and waiting on Drew to add the second user; GOAL.md records he asked to be reminded until he does it.
- Refs: none recorded
- Size: 1,915 bytes

### chatgpt-plus-student-popesdrew-cancel-before-feb-23-2027

- Status: pending
- What: Cancel the popesdrew ChatGPT Plus student plan before it renews at $20/mo on Feb 23, 2027, ideally Feb 16–22, 2027, to keep the free months.
- Comment: Defined with a future action window; the reminder cadence (Mon/Wed/Fri in the last month, daily in the last week) has not started yet.
- Refs: none recorded
- Size: 5,923 bytes

### hash-tree-manifest-for-backup-change-detection-scoping-done

- Status: pending
- What: Hash-tree manifest (path+size+sha256, Merkle rollup) to detect changes between backups for curated non-git trees.
- Comment: Scoping is done and recorded in GOAL.md (git repos are free via HEAD hash; curated trees only); the build itself was deliberately not started.
- Refs: none recorded
- Size: 764 bytes

### link-system-improvements-dry-run-everywhere-backup-before-overwrite-relative-vs-absolute-low-priority

- Status: pending
- What: Three low-priority link-system items from the Mise/chezmoi review: dry-run mode, backup-before-overwrite audit, relative-vs-absolute linking with conflict reporting.
- Comment: Defined and explicitly low priority; no start evidence in the workspace.
- Refs: none recorded
- Size: 832 bytes

### own-quota-percentage-benchmark-tool-low-priority

- Status: pending
- What: Build a fixed-token benchmark tool that measures what percentage of each plan's quotas a standard run consumes across 4-hour, 1-day, and monthly windows.
- Comment: GOAL.md records it was captured 2026-10-21 and deliberately not started — low priority; a 2026-11-07 ruling also limits any future build to plan-value measurement, not admission probes.
- Refs: hidden_files/probe-design-full-2026-10-21.md (full probe design, per GOAL.md)
- Size: 1,406 bytes

### sandbox-rebuild

- Status: pending
- What: Rebuild the Muse sandbox from R2 backups via the bootstrap script — restore config/home, join the tailnet as "muse", install fleet.
- Comment: GOAL.md records the restore itself is fully done; the tailnet, fleet, persist, init, and check phases remain pending a userspace-mode retry (TUN creation is not permitted in this sandbox).
- Refs: none recorded
- Size: 456 bytes

### Status: completed-removed (8)

### explain-attaching-drew-s-own-dns-to-the-workers-pages-sites

- Status: completed-removed
- What: Answer Drew's Dec 12, 2026 question about attaching his own DNS/custom domains to the Workers/Pages sites (plus a Google OAuth origin fix).
- Comment: Tracked item goal_014667b3225d was completed 2026-12-13 — the explanation was delivered to Drew; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: https://id-launchpad.developing-today.workers.dev (Authorized JavaScript origin added, per GOAL.md)
- Size: removed 2026-12-20 (was 868 bytes after reduction)

### gem-ed25519-keypair-upload-to-drive-provided-keys-202612-gem

- Status: completed-removed
- What: Generate a fresh ed25519 keypair and upload both files to Drive at provided_keys/202612/gem/, then report the links to Drew.
- Comment: Tracked item goal_79bdc68a39ee was completed 2026-12-17 — both files uploaded and the private key's Drive link delivered to Drew; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: Google Drive chain provided_keys → 202612 → gem (folder IDs recorded in the tracked item); local staging ~/workspace/keygen-gem/
- Size: removed 2026-12-20 (was 687 bytes after reduction)

### hatch-environment-recovery

- Status: completed-removed
- What: Restore the Hatch identity, goals, tasks, and working history from the hatch/hatch-personal copies and R2 backups.
- Comment: Tracked item goal_1bcd8615bc8e completed — GOAL.md records COMPLETE, verified against live state 2026-12-03; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: hidden_files/verification-2026-12-03.md (evidence file, now only in the backup snapshot)
- Size: removed 2026-12-20 (was 562 bytes after reduction)

### id-project-research-prompt-landing-and-starter-issue-url

- Status: completed-removed
- What: Land the ID research fan-out prompt in the code repo, file a starter issue, start Phase 0, and send Drew the issue URL.
- Comment: Tracked item goal_5f28b24a0722 was completed 2026-12-02 — Drew received the full landing receipt with the starter issue URL; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: none recorded (GOAL.md predates the landing and carries no issue URL)
- Size: removed 2026-12-20 (was 600 bytes after reduction)

### onnx-runtime-1-31-1-public-mirror

- Status: completed-removed
- What: Publish a public, hash-verified mirror of the pinned ONNX Runtime 1.31.1 source and point CI at it.
- Comment: Tracked item goal_0584af6f228e completed — GOAL.md records COMPLETE, verified firsthand 2026-12-03, mirror published and consumed by CI; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: https://github.com/developing-today-forks/onnxruntime-src (public mirror, release v1.31.1); hidden_files/verification-2026-12-03.md (evidence, now only in the backup snapshot)
- Size: removed 2026-12-20 (was 536 bytes after reduction)

### openclaw-telegram-channel-needs-drew-s-botfather-step

- Status: completed-removed
- What: Wire OpenClaw's Telegram channel once Drew created a bot via BotFather and filed the token in Bitwarden.
- Comment: GOAL.md banner records COMPLETED 2026-11-07 — bot @shed_openclaw_bot is live and the tracked item closed with evidence 2026-11-08. Missed by the first removal pass; removed in the census pass 2026-12-20 (hatch-personal commit 49447768af), content preserved in the 2026-12-18 backup snapshot.
- Refs: developing-today/code#1029; bot @shed_openclaw_bot; Bitwarden secret name openclaw.telegram-bot-token (per GOAL.md)
- Size: removed 2026-12-20 (was 846 bytes after reduction)

### scope-cloudflare-programmable-flow-protection-for-iroh-relays

- Status: completed-removed
- What: Scope Cloudflare Programmable Flow Protection (eBPF DDoS filtering for UDP, Magic Transit add-on) for the Iroh relay fleet.
- Comment: Tracked item goal_4eb9f5b66e3e completed 2026-12-17 — verdict: PFP applies only to the relay fleet and needs a Magic Transit Enterprise + PFP sales quote; keep on the list, don't buy today. Workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: none recorded
- Size: removed 2026-12-20 (was 763 bytes after reduction)

### second-porkbun-account-file-api-access-for-the-drewrypope-com-group

- Status: completed-removed
- What: Get API access filed in Bitwarden for Drew's second Porkbun account (the drewrypope.com group) so its domains' renewal state and DNS can be verified.
- Comment: GOAL.md records COMPLETE — 2026-11-05: audit + API setup finished in a laptop session, full-access pair vaulted and verified live against all 8 domains. Missed by the first removal pass; removed in the census pass 2026-12-20 (hatch-personal commit 49447768af), content preserved in the 2026-12-18 backup snapshot.
- Refs: developing-today/code#902 (gap, closed by comment 6663547553), developing-today/code#1943 (comment 6663537389); Bitwarden secret names porkbun.dezren-full-api-key / porkbun.dezren-full-secret-key (per GOAL.md)
- Size: removed 2026-12-20 (was 3,430 bytes after reduction)

### Status: unknown-stale (16)

### account-connection-campaign-every-service-signed-in-on-muse-s-machine

- Status: unknown-stale
- What: Campaign to get every service Drew owns signed in on Muse's machine (API keys/OAuth, tokens filed in Bitwarden), later repeated on the laptop.
- Comment: No goal record and no activity evidence in the workspace; the campaign advanced only when Drew was prompted in small doses.
- Refs: none recorded
- Size: 14,250 bytes

### agent-sdks-scheduling-surfaces-investigation-muse-openclaw-dot

- Status: unknown-stale
- What: Background investigation of agent SDKs and scheduling/trigger surfaces for Muse, OpenClaw, and 'dot', plus the Codex remote-triggering question.
- Comment: GOAL.md calls it a non-priority background investigation; the decisions ledger separately records the census-agent-SDKs investigation as ruled moot.
- Refs: none recorded
- Size: 965 bytes

### avatar-backup-to-google-drive

- Status: unknown-stale
- What: Backs up Archer's avatar images, animation renders, and earlier versions to the Drive "Muse Avatar Backup" folder with a tagged manifest Doc.
- Comment: The daily Drive cron was retired 2026-10-28 (backup of record moved to the hatch repo); the Drive folder's restore was verified 2026-11-22, so the work looks done but no closure is recorded in the workspace.
- Refs: Google Drive folder "Muse Avatar Backup" (named in GOAL.md; no folder ID recorded)
- Size: 710 bytes

### backblaze-personal-backup-for-the-framework-laptop

- Status: unknown-stale
- What: Research whether Backblaze Personal Backup fits Drew's Framework laptop — pricing, retention, multi-drive and restore rules, and eligibility for his use.
- Comment: One-off investigation; GOAL.md records the questions but no findings or completion.
- Refs: none recorded
- Size: 638 bytes

### best-egg-autopay-date-update

- Status: unknown-stale
- What: One-shot reminder (Sat Nov 14, 2026) for Drew to update the autopay date on his Best Egg account.
- Comment: The reminder date is long past and the workspace records no delivery or closure evidence.
- Refs: none recorded
- Size: 1,398 bytes

### cpu-memory-load-over-time-parallelism-efficiency-noisy-neighbors

- Status: unknown-stale
- What: Investigate CPU/memory load and concurrency sweet spots on Muse's VM, plus a delegation battle plan for agent swarms.
- Comment: One provisional deliverable exists (2026-11-11); no completion or recent-activity evidence in the workspace.
- Refs: files/swarm-battle-plan-provisional-2026-11-11.md
- Size: 5,294 bytes

### developing-today-code-issue-resolution

- Status: unknown-stale
- What: A second code-issue-resolution workspace alongside the Felix one; only cron definitions remain in it.
- Comment: No GOAL.md exists in this workspace at all — just a crons/ directory — and no goal record exists for it.
- Refs: none recorded
- Size: 23,637 bytes

### disk-performance-test-iops-bandwidth-baseline-for-the-main-drive

- Status: unknown-stale
- What: Run a credible IOPS/bandwidth baseline test on Muse's main drive and review storage pressure/duplication.
- Comment: One-time test; GOAL.md records the inventory figures it started from but no test results or completion.
- Refs: none recorded
- Size: 615 bytes

### fleet-reports-space

- Status: unknown-stale
- What: Workspace behind the fleet reports Space; only a live-status state file remains after the reduction.
- Comment: No GOAL.md exists in this workspace; the kept state file is hidden_files/live-status-state.json and no goal record exists for it.
- Refs: hidden_files/live-status-state.json
- Size: 1,344 bytes

### github-actions-usage-review-trim-to-what-s-needed

- Status: unknown-stale
- What: Review October's GitHub Actions usage report workflow by workflow across Drew's repos and cut it to what's needed.
- Comment: One-off review keyed to a usage report; GOAL.md records the context ($18 comped in October) but no review outcome.
- Refs: none recorded
- Size: 495 bytes

### github-pro-bots-runners-what-can-we-actually-use

- Status: unknown-stale
- What: Investigate GitHub Pro benefits and usable free tiers (CodeRabbit, Copilot, Jules, Blacksmith, Cachix) and container-image runner options.
- Comment: Parent investigation of the Codespaces/Actions item; GOAL.md records the questions but no findings or completion.
- Refs: none recorded
- Size: 748 bytes

### github-rulesets-audit-for-all-worked-in-repos

- Status: unknown-stale
- What: Audit every worked-in repo's configuration and guarantee the ruleset setup (force-push block, separate deletion block, admins exempt).
- Comment: No audit results or completion evidence in the workspace; GOAL.md is the specification only.
- Refs: none recorded
- Size: 953 bytes

### look-into-agent-fs-and-llm-wiki-further

- Status: unknown-stale
- What: Look into agent-fs (shared filesystem for AI agents) and llm-wiki (LLM-maintained markdown knowledge base) further.
- Comment: Only reminder scheduling is recorded (Thu/Fri/Sat slots, long past); no investigation output in the workspace.
- Refs: none recorded
- Size: 400 bytes

### openchamber-session-review-oct-17-24-resume-unresolved

- Status: unknown-stale
- What: Review every OpenChamber laptop session from Oct 17–24, 2026, classify resolved vs unresolved, and resume the unresolved ones.
- Comment: GOAL.md records the review was done and exactly one substantive session was left unresolved (Multiple Provider Instances, killed by the Claude session limit) and was being resumed; the resumption's outcome is not recorded in the workspace.
- Refs: files/session-review-and-burn-guidelines-2026-10-24.md; hidden_files/opencode-go-quota-state.json
- Size: 39,564 bytes

### pm-stack-single-url-project-hub-own-end-to-end

- Status: unknown-stale
- What: Own the PM stack improvement programme end to end — Kaneo, ready-for-agent, Pad, Grist, and an aggregator delivering one URL with quotas, health, and the roadmap hierarchy.
- Comment: The workspace holds only GOAL.md (712 bytes) — no deliverables or activity records; the direction was later folded into the Unified PM/ID programme (code#25896).
- Refs: none recorded
- Size: 712 bytes

### turso-atlas-v2-storage-meter-recheck

- Status: unknown-stale
- What: One-time recheck that the Turso atlas settles at ~1.7 GB (org ~1.75 GB of the 5 GB free plan) after the 2026-10-31 publish v2 load, then close.
- Comment: No evidence in the workspace that the recheck ever ran; the related Atlas cron jobs were deleted 2026-12-17 with every drain recorded NOT RUN.
- Refs: none recorded
- Size: 410 bytes

---

## Part 2 — Memory topics, grouped by status

### Status: kept-standing-rule (10)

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

### external-comms-rule-2026-11-05.md

- Status: kept-standing-rule
- What: External-comms rule ratified by Drew 2026-11-05: anything sent outside our own repos/channels under Drew's or a fleet identity needs per-item pre-approval, same-pass surfacing with the link (#176 shape only), or a written allowlist entry.
- Comment: Standing rule, also in ~/AGENTS.md; the Aster #alignment allowlist entry is recorded here.
- Refs: ~/AGENTS.md; ~/workspace/scratch/external-comms-audit-2026-11-05/report.md

### library-follow-up-rules.md

- Status: kept-standing-rule
- What: Library follow-up rules (Drew, confirmed 2026-10-21): the "Jerry" segment was an interjection, not Drew; Turso material private from 2026-10-21; conflicts via PR+merge, no reviews.
- Comment: Standing rules for library work in both repos.
- Refs: ~/memory/topics/library-follow-up-rules.md (MEMORY.md pointer target)

### provider-auth-renewal-2026-11-05.md

- Status: kept-standing-rule
- What: Provider browser-auth auto-renewal — standing rule (Drew, 2026-11-05): no provider integration may depend on a browser cookie/session that silently expires; every browser-dependent auth needs auto-renewal or a long-lived token.
- Comment: Standing rule; full auth inventory lives in the provider-quota registry.
- Refs: provider-quota-registry.md (~/workspace/goals/keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md)

### session-change-rule.md

- Status: kept-standing-rule
- What: Session-change rule + Meta-burn placement directives (2026-10-25): never stop or switch a working session mid-run; changes land at natural breaks.
- Comment: Standing rule, also carried in ~/MEMORY.md.
- Refs: none

### standing-rules.md

- Status: kept-standing-rule
- What: Standing rules (2026-10-21 mega-brief): never touch the vertexinc org; merge commits preferred, never force-push main; hatch-personal is for private material generally; doc practice conventions.
- Comment: The mega-brief original behind the AGENTS.md/MEMORY.md standing-rules sections; Drew's 2026-10-31 order keeps the critical set in both charter files.
- Refs: ~/AGENTS.md, ~/MEMORY.md

### testing-doctrine-2026-11-04.md

- Status: kept-standing-rule
- What: Testing doctrine (Drew, 2026-11-04): property-based tests where code has meaningful invariants, model-based test generation where a spec/model exists, every automated test names its oracle.
- Comment: Standing doctrine, also carried in ~/AGENTS.md.
- Refs: ~/AGENTS.md

### Status: kept-live-reference (20)

### aa-benchmarks.md

- Status: kept-live-reference
- What: AA benchmark table + quota-benchmark item: Supabase `ainventory` is the only store for model benchmark/value data since 2026-11-02; Drive workbooks deprecated.
- Comment: Live reference — benchmark numbers are read from Supabase, not the old Drive files.
- Refs: none

### account-connection-campaign.md

- Status: kept-live-reference
- What: Account connection campaign (Drew, 2026-10-20): hunt down every account, API keys/OAuth where possible, tokens filed in Bitwarden; repeat the set on the laptop after this machine.
- Comment: Campaign still referenced by the account-connection goal workspace; checklist lives in that goal's hidden_files.
- Refs: tracked goal_6f48d745f802

### ai-plan-fleet.md

- Status: kept-live-reference
- What: AI plan fleet + route-pool doctrine (2026-10-20): the plans Drew counts as his (OpenCode Go workspaces, ClinePass, ChatGPT/Claude tiers, Muse) and the burn-cheap-first doctrine.
- Comment: Live doctrine reference; per-plan detail lives in ~/workspace/ai-subscriptions/tracker-draft.md.
- Refs: ~/workspace/ai-subscriptions/tracker-draft.md

### basement-cluster.md

- Status: kept-live-reference
- What: Basement cluster + cloud program (2026-10-20): old Talos cluster torn down 2026-10-26; current program starts from bare machines, seeded in the code repo with roadmap + epics.
- Comment: Live programme reference; Cozystack adoption and storage tiers are recorded in ~/MEMORY.md.
- Refs: developing-today/code PR #1082, code#1080–#1093 (epics), code#1094–#1106 (tasks), code#1108, dezren39/nix#501–#508 (superseded)

### chatgpt-student-claim.md

- Status: kept-live-reference
- What: ChatGPT Plus student claim (2026-10-23) on popesdrew@gmail.com: 4 free periods from 2026-10-23, renewing at $20/mo on Tue 2027-02-23 unless cancelled.
- Comment: Live until the Feb 2027 renewal decision; cancel reminders were set in Google Calendar + date-gated crons.
- Refs: tracked goal_6b0e383b212d; ~/workspace/ai-subscriptions/master-tracker.md

### drew-profile-import.md

- Status: kept-live-reference
- What: Drew profile from the 2026-10-05/09 memory imports: Osseo WI, America/Chicago, SRE/platform background, Nix/NixOS, dezren39 + developing-today repos, stack and communication preferences.
- Comment: The consolidated profile record behind ~/USER.md; one of the salvage-checked sources for durable personal facts.
- Refs: none

### google-ai-pro.md

- Status: kept-live-reference
- What: Google AI Pro (5 TB) + three family accounts + harness doctrine (2026-10-21): Jules ≈100 actions/day per account, $10/mo GCP credits, never buy PAYG top-ups.
- Comment: Live reference for the Google AI Pro arrangement; detail pointer in ~/MEMORY.md.
- Refs: ~/memory/topics/google-ai-pro.md (MEMORY.md pointer target)

### in-flight-log.md

- Status: kept-live-reference
- What: In-flight reasoning log skill (installed 2026-10-24 from Drew-supplied zip): opt-in append-only event journal for explicitly requested complex tasks; journals live in ~/hatch-personal/docs/events/.
- Comment: Skill still installed at ~/workspace/custom-skills/in-flight-reasoning-log/; this file is its provenance + usage record.
- Refs: ~/workspace/custom-skills/in-flight-reasoning-log/; ~/hatch-personal/library/skills/in-flight-reasoning-log/ (commit d8c39a6)

### library-build-out.md

- Status: kept-live-reference
- What: Library build-out (2026-10-21): dezren39/hatch `library/` (13 toolchain setup-cycle docs, ai-plans, hardware, submodule registry) and hatch-personal `library/` (private plans + inventory).
- Comment: Live structural reference for both repos' library trees.
- Refs: dezren39/hatch commits 387382f, a7a55fe; hatch-personal commits ffcb73d, fd2fb83, 00208df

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

### muse-dot-bridge.md

- Status: kept-live-reference
- What: Muse→Dot bridge decision (2026-10-24): use Slack for now (Developing Today workspace); the custom mailbox-MCP idea is deferred — no public Dot API exists.
- Comment: Live arrangement record: the Muse↔Aster arrangement stands; contact runs through Drew's Slack account.
- Refs: none

### notes-system.md

- Status: kept-live-reference
- What: Notes system — Emanote Zettelkasten: dezren39/zettel + developing-today/zettel + one private third; Drew brain-dumps, Muse explodes into small interlinked DATETIME-id notes, commit+push.
- Comment: Goal is ACTIVE per Drew (2026-11-07); standing workflow record.
- Refs: dezren39/zettel, developing-today/zettel

### openclaw-laptop.md

- Status: kept-live-reference
- What: OpenClaw on the laptop (installed 2026-10-26): self-hosted AI gateway on `amd` as a peer intelligence source; config in developing-today/code home/openclaw/, PR #1025 merged; gateway on tailnet port 18789.
- Comment: Live install record; gateway token lives only on the laptop (~/.secrets/openclaw/, never copied here).
- Refs: developing-today/code PR #1025 (merged 050a8da2)

### projects-import.md

- Status: kept-live-reference
- What: Projects (memory import): Engineering Research Ledger, Coding Model Explorer, the custom OpenCode harness project, and the automation-architecture line.
- Comment: Imported project catalogue; the reference for what those named projects are.
- Refs: none

### reflective-occasion.md

- Status: kept-live-reference
- What: Reflective occasion (2026-10-24): the first authentic in-flight event at Drew's invitation; central finding — the name "Archer" was settled 2026-09-28 and every durable record agreed.
- Comment: The identity record behind ~/IDENTITY.md's current form; journal is local-only, uncommitted.
- Refs: ~/hatch-personal/docs/events/20261024T071519451632Z-reflective-occasion-abace8/EVENT.md; ~/workspace/custom-skills/reflective-event-archive/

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

### worlds-rulings-2026-11-04.md

- Status: kept-live-reference
- What: Worlds program rulings C1–C4 (Drew, 2026-11-04): C1 licensing — no GPL for our own code's dependencies (firm), user-upload GPL support explicitly still open; C2 capability posture corrected.
- Comment: Live rulings record; posted on the owning code issues with a tracker summary.
- Refs: developing-today/code#5955 (tracker), code#5984 (comment 6650953359), code#5977 (comment 6650953863)

---

### Status: kept-machine-fact (12)

### 1password-accounts.md

- Status: kept-machine-fact
- What: 1Password service accounts (2026-10-24): two tokens kept in Bitwarden; museRW is the default (Dev read/write + Walla read-only), original account reads-only from the sandbox.
- Comment: Credential-location facts only (names, never values); still the operative pointer for 1Password service-account use.
- Refs: none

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

### cloudflare-creds.md

- Status: kept-machine-fact
- What: Cloudflare creds (2026-10-07): account-wide + R2 S3 credentials stored in Bitwarden under cloudflare.* names; scoped day-to-day token minted; worker secrets set on the nix-cache worker.
- Comment: Credential-location facts only; the day-to-day token is the working route for Cloudflare API calls.
- Refs: none

### cloudflare-setup.md

- Status: kept-machine-fact
- What: Cloudflare setup (2026-10-05): wrangler 4.147.0 at ~/tools/wrangler, account id 234b866b99ce2b142d7963d8d139cbfa, token passed transiently via CLOUDFLARE_API_TOKEN, never stored.
- Comment: Still the operative setup record for wrangler and the Cloudflare account.
- Refs: ~/tools/cloudflare/wrangler-authed.py, ~/tools/cloudflare/wrangler-secret.py

### laptop-agent.md

- Status: kept-machine-fact
- What: Laptop-agent is the single point of entry for fleet laptop work (Drew, 2026-11-04): daemon on laptop :4799 (tailnet only, token auth) + sandbox client/broker, built under code#5343.
- Comment: Still the designated route; the channel has been down since 2026-12-14, which blocks the work classes that depend on it.
- Refs: developing-today/code#5343; ~/TOOLS.d/laptop.md

### laptop-remote-access.md

- Status: kept-machine-fact
- What: Laptop remote access solved (2026-10-21): Framework laptop `amd`, tailnet amd-6 = 100.99.113.103, verified SSH as user `user` over Tailscale via the runtime proxy CONNECT tunnel.
- Comment: The access mechanics record; day-to-day route order (Desktop Commander → laptop-agent → SSH) is in ~/TOOLS.d/laptop.md.
- Refs: ~/TOOLS.d/laptop.md

### nix-symlinked-store.md

- Status: kept-machine-fact
- What: Nix symlinked store (2026-09-30): /nix is a symlink to /home/hatch/nix-persist; allow-symlinked-store + the LD_PRELOAD taint-shim make nix 2.35.2 work in this sandbox.
- Comment: Core machine fact — explains most sandbox nix behaviour and build quirks.
- Refs: none

### omnibin.md

- Status: kept-machine-fact
- What: omnibin final setup (2026-09-30): nix-native via `nix run github:fzakaria/omnibin`, bash wrapper gives every exec `program@version` support; FUSE impossible in this sandbox (mknod denied).
- Comment: Machine fact for tool installation in the sandbox.
- Refs: none

### opencode-go-workspaces.md

- Status: kept-machine-fact
- What: OpenCode Go workspaces — Lab/Personal/Home: Lab credential active since 2026-10-25; the 402s were the API-key path, not plan exhaustion; Home has no plan and stays out of rotation.
- Comment: Machine/account fact that prevents repeating the "Personal is out of funds" error.
- Refs: none

### repo-split.md

- Status: kept-machine-fact
- What: Repo split (2026-09-30): personal files live in private dezren39/hatch-personal and are symlinked back to their original paths; dezren39/hatch is public and holds tooling/docs/avatars only.
- Comment: Explains why ~/memory and ~/workspace/goals resolve into hatch-personal — the fact both reduction lanes worked against.
- Refs: dezren39/hatch-personal, dezren39/hatch

### two-chatgpt-accounts.md

- Status: kept-machine-fact
- What: Two ChatGPT accounts in OpenCode — mechanics: one credential slot per provider per server; the two working patterns are two codex-proxy providers or two servers with separate data homes.
- Comment: Machine fact; Drew asked 2026-10-24 and no choice was made — the patterns remain the options if it comes up again.
- Refs: none

### Status: salvage-record (1)

### legacy-salvage-2026-12-20.md

- Status: salvage-record
- What: Salvage note created during the 2026-12-20 lean pass: records what the deleted pre-2026-12-06 daily notes were, where their full text lives, and the durable-facts checklist verified present elsewhere before deletion.
- Comment: Also flags that people/groups pages cite line numbers in memory/2026-09-30.md, whose text now survives only in the backup tar.
- Refs: ~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst (sha256 a7af5513…e974b); R2 backup archer-backup-2026-12-17/

### Status: reduced-tombstone (45)

### about-drew-imports-archive-2026-10-29.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload from the 2026-10-29 size pass (About-Drew import detail).
- Comment: Closed archive; durable profile facts live in ~/MEMORY.md, ~/USER.md and topics/drew-profile-import.md. Reduced 2347 → 532 bytes.
- Refs: backup tar (path memory/topics/about-drew-imports-archive-2026-10-29.md)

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

### chatgpt-export-import.md

- Status: reduced-tombstone
- What: ChatGPT export import record (export dated 2026-10-18, 940 conversations).
- Comment: Closed import event; the export itself is Drew's own archive, not held here. Reduced 2269 → 479 bytes.
- Refs: backup tar (path memory/topics/chatgpt-export-import.md)

### claude-account-snapshot.md

- Status: reduced-tombstone
- What: Claude account snapshot imported 2026-10-19.
- Comment: Closed snapshot; stale by definition, no live follow-up. Reduced 1682 → 431 bytes.
- Refs: backup tar (path memory/topics/claude-account-snapshot.md)

### cloudflare-meta-chat.md

- Status: reduced-tombstone
- What: Cloudflare meta side-chat record, 2026-10-20 (chat bb341935).
- Comment: Closed chat record; live Cloudflare facts are in ~/MEMORY.md and topics/cloudflare-setup.md. Reduced 8652 → 481 bytes.
- Refs: backup tar (path memory/topics/cloudflare-meta-chat.md)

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

### id-program-2026-10-28.md

- Status: reduced-tombstone
- What: Drew's 2026-10-28 15-item directive list + execution orders for the ID programme.
- Comment: Closed directive set; superseded by the 2026-12-14 PM/ID programme. Reduced 16515 → 513 bytes.
- Refs: developing-today/code#25896 series; backup tar (path memory/topics/id-program-2026-10-28.md)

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

### openchamber-session-review.md

- Status: reduced-tombstone
- What: OpenChamber session review + burn order, 2026-10-24.
- Comment: Closed review; burn order executed at the time. Reduced 8368 → 433 bytes.
- Refs: backup tar (path memory/topics/openchamber-session-review.md)

### openclaw-privacy-backup-2026-10-28.md

- Status: reduced-tombstone
- What: Verbatim MEMORY.md offload, 2026-10-29 size pass (OpenClaw privacy + backup).
- Comment: Closed archive; the OpenClaw install record is kept in topics/openclaw-laptop.md. Reduced 2200 → 493 bytes.
- Refs: backup tar (path memory/topics/openclaw-privacy-backup-2026-10-28.md)

### pm-dashboard.md

- Status: reduced-tombstone
- What: PM dashboard slices 1–3 build record, 2026-10-25.
- Comment: Closed build record; PM programme state lives in ~/MEMORY.md / code#25896. Reduced 6699 → 443 bytes.
- Refs: developing-today/code#25896; backup tar (path memory/topics/pm-dashboard.md)

### repo-issue-sweeps.md

- Status: reduced-tombstone
- What: Repo issue sweeps record, 2026-10-17.
- Comment: Closed record; sweeps were superseded by the work-loop system (itself paused by the 2026-12-17 full stop). Reduced 1906 → 465 bytes.
- Refs: backup tar (path memory/topics/repo-issue-sweeps.md)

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

---

## Part 3 — Verified GitHub references (gh CLI, 2026-12-20)

## developing-today/code — issues

developing-today/code#25896 — OPEN — Epic: unified PM/ID platform + fleet deploy/release system — https://github.com/developing-today/code/issues/25896
developing-today/code#27657 — OPEN — [ID] Super • persistent social hotel, arcade and warehouse — delivery epic — https://github.com/developing-today/code/issues/27657
developing-today/code#27686 — OPEN — [ID Super] Hosted edition deployment: Cloudflare backend live — https://github.com/developing-today/code/issues/27686
developing-today/code#27664 — OPEN — [ID Super] Graph-backed run history, rankings and app SDK — https://github.com/developing-today/code/issues/27664
developing-today/code#27678 — OPEN — [ID Super] Make Fleet browser and graph test dependencies explicit before dispatch — https://github.com/developing-today/code/issues/27678
developing-today/code#27692 — OPEN — [ID Super] Reduce verified 40-byte graph range p95 from 11.99 ms to under 1 ms — https://github.com/developing-today/code/issues/27692
developing-today/code#13926 — OPEN — epic: Multi-transport reach — any protocol as a carrier — https://github.com/developing-today/code/issues/13926
developing-today/code#13929 — OPEN — design: transport adapter contract — declarations, levels, asymmetric routing (multi-transport head) — https://github.com/developing-today/code/issues/13929
developing-today/code#6066 — OPEN — epic(lab): home lab build-out — racking, switches, edge routing, mesh Wi-Fi, cluster bring-up (tracking) — https://github.com/developing-today/code/issues/6066
developing-today/code#1047 — OPEN — epic(usage-hub): SaaS/cloud services completion — v2 live collectors, daily console reads, v3 reconciliation — https://github.com/developing-today/code/issues/1047
developing-today/code#20785 — OPEN — Spec-gen producer programme — work fitted to a no-compile, high-iteration worker — https://github.com/developing-today/code/issues/20785
developing-today/code#21513 — CLOSED — ID research supplements — deepening the Phase 1 research topics with sourced, annotated documentation — https://github.com/developing-today/code/issues/21513
developing-today/code#18437 — OPEN — ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out — https://github.com/developing-today/code/issues/18437
developing-today/code#23241 — CLOSED — ci: recheck tar Dependabot signatures after #18271 closure — https://github.com/developing-today/code/issues/23241
developing-today/code#16612 — CLOSED — impl(fleet): placement record on the OpenChamber dispatcher path (#4986 slice) — https://github.com/developing-today/code/issues/16612
developing-today/code#13717 — CLOSED — fleet: codify the laptop route forms — tier 0 + 3 methods × 2 shapes + the laptop-ssh wrapper (route-form family) — https://github.com/developing-today/code/issues/13717
developing-today/code#25900 — OPEN — fleet version core: derivation v2 — https://github.com/developing-today/code/issues/25900

## developing-today/code — PRs

developing-today/code#25964 — OPEN (not merged) — docs(pm-stack): preserve only-copy source for the #25907 exception Workers — https://github.com/developing-today/code/pull/25964
developing-today/code#27676 — MERGED 2026-12-18T12:40:08Z — feat(id): open Super, a shared hotel and playable arcade on Launchpad — https://github.com/developing-today/code/pull/27676
developing-today/code#27705 — MERGED 2026-12-18T12:58:50Z — feat(id): replay solo games and rotate the empty Super arcade — https://github.com/developing-today/code/pull/27705
developing-today/code#27680 — MERGED 2026-12-18T12:30:38Z — docs(super): granular breakdown — 289 items, tests, quality bars, limits register (#27657) — https://github.com/developing-today/code/pull/27680
developing-today/code#27696 — MERGED 2026-12-18T12:42:26Z — docs: index the Super ledger and granular breakdown (#27657) — https://github.com/developing-today/code/pull/27696
developing-today/code#25917 — MERGED 2026-12-15T10:34:53Z — docs: design of record — unified deploy/release + PM/ID unification (#25897) — https://github.com/developing-today/code/pull/25917
developing-today/code#25950 — MERGED 2026-12-15T12:45:16Z — docs: version algebra spec — normative form of design §6 (#25899) — https://github.com/developing-today/code/pull/25950
developing-today/code#25942 — MERGED 2026-12-15T11:27:36Z — ci(workers): automatic deploy wrappers for fleet-hosted and pm-dispatch-hosted (#25903) — https://github.com/developing-today/code/pull/25942

## Issue #25900 linked-PR check

developing-today/code#25900 — NO LINKED PR — PR search for "25900" and the issue timeline show no implementation PR; the only cross-referenced PR is #25950 (the version-algebra spec for sibling issue #25899, which names #25900 as its downstream input). The timeline does reference commit 125e7d9a0c95eeaff44f451fc0fe823e829c4152, but no PR exists — https://github.com/developing-today/code/issues/25900

## dezren39/hatch-personal — commits on main (verified in local clone ~/hatch-personal; local main head is e87c3441ed)

dezren39/hatch-personal@52447ca25f — ON MAIN — Lean reduction 2026-12-20: goal workspaces 2.67 GiB -> 14.3 MiB, memory 65.1 MB -> 6.7 MB — https://github.com/dezren39/hatch-personal/commit/52447ca25fa24eccde9f2c6c93e3a693c69b2db4
dezren39/hatch-personal@e87c3441ed — ON MAIN — Commit remaining valid records + remove 6 completed goal workspaces — https://github.com/dezren39/hatch-personal/commit/e87c3441ed167a7dce6f350f5d00747a655d2bc0

## Flags

FLAG: developing-today/code#21513 is CLOSED — briefings that treat it as the current/open Drive-producer issue are stale.
FLAG: developing-today/code#16612 is CLOSED, and its title is a fleet placement-record item, not an Antigravity item — Antigravity references keyed to #16612 should be re-checked.
FLAG: developing-today/code#13717 is CLOSED (laptop route tiers codified) — not an open reference.
FLAG: developing-today/code#25964 is still OPEN, not merged — the worker-source-preservation landing has not happened.
FLAG: developing-today/code#25900 has no PR (see linked-PR check above) — the version-core work is not on GitHub as a PR.

---

## Part 4 — Corrections and flags found by this census

- **code#21513 is CLOSED.** Records treating it as the current Drive-producer issue are stale; the producer epic code#20785 is open and the next fan-out epic code#18437 is open.
- **code#16612 is CLOSED and is not an Antigravity item** — its title is "impl(fleet): placement record on the OpenChamber dispatcher path (#4986 slice)". Antigravity references keyed to #16612 need re-checking before they are cited again.
- **code#13717 is CLOSED** — the laptop route tiers are codified; it is not an open reference.
- **PR #25964 is still OPEN** — Worker source preservation has not landed.
- **code#25900 has no PR** — the version-core implementation exists only on the local branch `archer/25900-version-core` @ `125e7d9a` (push timed out 2026-12-17).
- **Two completed workspaces were missed by the first removal pass** — openclaw-telegram (COMPLETED 2026-11-07) and second-porkbun (COMPLETE 2026-11-05) recorded completion in their GOAL.md files; both were removed in the census pass (hatch-personal commit `49447768af`).
- **people/INDEX.md references a Felix page that does not exist** in the tree (pre-existing gap, not caused by the reduction).
- **stewardship quota-view.md (2026-12-09) was deleted as bulk** during the reduction; it is recoverable from the backup and the deletion manifest.
- **unusual-charge-watch still holds a 1.1 MB screenshot** (`meta-shot-34-state.png`) that survived only because its filename matched the "state" pattern; it is a screenshot, not state.

## Sources

Census fragments and both reduction reports are in this folder's `sources/`: `goals-fragment.md`, `topics-fragment.md`, `github-fragment.md`, `GOALS-REDUCTION-REPORT.md`, `MEMORY-REDUCTION-REPORT.md`. Deletion manifests: `~/workspace/lean-backup-2026-12-18/deleted-goals-manifest.txt` (97,807 lines) and `deleted-memory-manifest.txt`. Lean commits on dezren39/hatch-personal main: `52447ca25f` (the cuts), `e87c3441ed` (remaining records + first removals), `49447768af` (census-pass removals).
