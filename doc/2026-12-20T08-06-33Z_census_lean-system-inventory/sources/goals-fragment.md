# Goal workspace census — fragment (gathered 2026-12-20)

One block per workspace: all 66 (60 present on disk + 6 removed 2026-12-20). Statuses use the fixed taxonomy: active / blocked / held / inactive-paused / pending / completed-removed / unknown-stale. Sizes are the after-reduction sizes from GOALS-REDUCTION-REPORT.md. Refs are only what the workspace's own GOAL.md or files record.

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

### airthings-device-monitoring

- Status: inactive-paused
- What: Polls the Airthings Consumer API into a local SQLite store and alerts when a reporting device goes silent for over 12 hours.
- Comment: Timer/cron-driven polling; its fleet timer is among those stopped by the 2026-12-17 full stop.
- Refs: none recorded
- Size: 1,836 bytes

### amazon-business-earn-10-back-up-to-100

- Status: pending
- What: Amazon Business Rewards promotion — earn 10% back (up to $100) by expanding the account to 2 users, by January 31, 2028.
- Comment: Defined and waiting on Drew to add the second user; GOAL.md records he asked to be reminded until he does it.
- Refs: none recorded
- Size: 1,915 bytes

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

### basement-electrician-dedicated-20a-circuits-for-server-room

- Status: held
- What: Engage an electrician to run 4–16 dedicated 20A circuits from the panel to the basement server room.
- Comment: No electrician candidate is recorded yet; one of the six physical on-site items carried as a single checklist in the decisions ledger, and it gates the home lab build-out.
- Refs: developing-today/code#1105 (execution ticket), epic developing-today/code#1083, parent developing-today/code#6066; fleet task 2998 / PR #2367 (2026-10-29 quote brief, per GOAL.md)
- Size: 1,587 bytes

### best-egg-autopay-date-update

- Status: unknown-stale
- What: One-shot reminder (Sat Nov 14, 2026) for Drew to update the autopay date on his Best Egg account.
- Comment: The reminder date is long past and the workspace records no delivery or closure evidence.
- Refs: none recorded
- Size: 1,398 bytes

### chatgpt-data-export-ready-email-watch

- Status: inactive-paused
- What: Watches Gmail for OpenAI's "Your data export is ready" email and notifies Drew before the ~24-hour download link expires.
- Comment: The scheduled Gmail check is disabled under the full stop; whether the export email ever arrived is not recorded in the workspace.
- Refs: none recorded
- Size: 454 bytes

### chatgpt-plus-student-popesdrew-cancel-before-feb-23-2027

- Status: pending
- What: Cancel the popesdrew ChatGPT Plus student plan before it renews at $20/mo on Feb 23, 2027, ideally Feb 16–22, 2027, to keep the free months.
- Comment: Defined with a future action window; the reminder cadence (Mon/Wed/Fri in the last month, daily in the last week) has not started yet.
- Refs: none recorded
- Size: 5,923 bytes

### code-repo-issue-resolution

- Status: inactive-paused
- What: Felix's standing lane operation that picks up and resolves developing-today/code issues with 2–4 parallel subsessions.
- Comment: This is the Felix seat's workspace, not Archer's; its lane-check and seat-keeper crons are among those disabled by the full stop.
- Refs: fleet queue claims under worker "felix"; ~/.local/state/fleet/shortlist.json
- Size: 20,106 bytes

### cpu-memory-load-over-time-parallelism-efficiency-noisy-neighbors

- Status: unknown-stale
- What: Investigate CPU/memory load and concurrency sweet spots on Muse's VM, plus a delegation battle plan for agent swarms.
- Comment: One provisional deliverable exists (2026-11-11); no completion or recent-activity evidence in the workspace.
- Refs: files/swarm-battle-plan-provisional-2026-11-11.md
- Size: 5,294 bytes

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

### developing-today-code-issue-resolution

- Status: unknown-stale
- What: A second code-issue-resolution workspace alongside the Felix one; only cron definitions remain in it.
- Comment: No GOAL.md exists in this workspace at all — just a crons/ directory — and no goal record exists for it.
- Refs: none recorded
- Size: 23,637 bytes

### developing-today-llc-annual-report-filing

- Status: held
- What: File the Wisconsin annual report for DEVELOPING.TODAY LLC (Bizee final notice; was due September 30).
- Comment: GOAL.md records Muse offered to file it and is awaiting Drew's decision; the due date has passed, so late fees/revocation risk are in play until he rules.
- Refs: none recorded
- Size: 381 bytes

### discord-login-setup-for-iroh-community-access

- Status: blocked
- What: Drew signs into Discord in the laptop's stock Chromium and joins the Iroh server so Archer can read its channels.
- Comment: Tracked item goal_b0df66284adf, active and blocked on Drew alone — the sign-in is a step only he can do; the daily nudge cron is disabled under the full stop.
- Refs: iroh.computer/discord (join route, per GOAL.md)
- Size: 2,514 bytes

### disk-performance-test-iops-bandwidth-baseline-for-the-main-drive

- Status: unknown-stale
- What: Run a credible IOPS/bandwidth baseline test on Muse's main drive and review storage pressure/duplication.
- Comment: One-time test; GOAL.md records the inventory figures it started from but no test results or completion.
- Refs: none recorded
- Size: 615 bytes

### efficient-use-of-codespaces-actions-and-blacksmith

- Status: held
- What: Use GitHub Pro capacity (3,000 Actions minutes, 180 Codespaces core-hours) and Blacksmith runners efficiently.
- Comment: GOAL.md (2026-11-08) says mostly answered and built, dormant since 2026-11-02, with two Drew-side gates left: the incomplete gh codespace scope authorization and his call on the org Team plan.
- Refs: developing-today/code PR #855 (Codespaces pilot); dezren39/fleet repo (umbrella, per GOAL.md); fleet task 10478 / developing-today/code#5477 (codespace scope); files/battleships-gha-codespaces-investigation-2026-11-02.md
- Size: 61,783 bytes

### explain-attaching-drew-s-own-dns-to-the-workers-pages-sites

- Status: completed-removed
- What: Answer Drew's Dec 12, 2026 question about attaching his own DNS/custom domains to the Workers/Pages sites (plus a Google OAuth origin fix).
- Comment: Tracked item goal_014667b3225d was completed 2026-12-13 — the explanation was delivered to Drew; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: https://id-launchpad.developing-today.workers.dev (Authorized JavaScript origin added, per GOAL.md)
- Size: removed 2026-12-20 (was 868 bytes after reduction)

### fleet-reports-space

- Status: unknown-stale
- What: Workspace behind the fleet reports Space; only a live-status state file remains after the reduction.
- Comment: No GOAL.md exists in this workspace; the kept state file is hidden_files/live-status-state.json and no goal record exists for it.
- Refs: hidden_files/live-status-state.json
- Size: 1,344 bytes

### forks-org-cleanup-unchanged-clones-out-of-developing-today-forks

- Status: held
- What: Decide whether developing-today-forks should hold only actively-changed forks, moving clean clones to an archive org.
- Comment: Census classification was done 2026-10-21 (158 clean clones, 413 behind-upstream, 44 true forks); the next step is Drew deciding the archive org name.
- Refs: none recorded
- Size: 907 bytes

### gem-ed25519-keypair-upload-to-drive-provided-keys-202612-gem

- Status: completed-removed
- What: Generate a fresh ed25519 keypair and upload both files to Drive at provided_keys/202612/gem/, then report the links to Drew.
- Comment: Tracked item goal_79bdc68a39ee was completed 2026-12-17 — both files uploaded and the private key's Drive link delivered to Drew; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: Google Drive chain provided_keys → 202612 → gem (folder IDs recorded in the tracked item); local staging ~/workspace/keygen-gem/
- Size: removed 2026-12-20 (was 687 bytes after reduction)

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

### gmail-email-categorization-rules

- Status: held
- What: Gmail labels/rules to categorize Drew's mail into Finance, Government, Dev, Newsletters, Promotions, and Political.
- Comment: Labels were created and applied to existing mail; one more Gmail permission is still needed to turn on automatic filing of new mail.
- Refs: none recorded
- Size: 413 bytes

### hash-tree-manifest-for-backup-change-detection-scoping-done

- Status: pending
- What: Hash-tree manifest (path+size+sha256, Merkle rollup) to detect changes between backups for curated non-git trees.
- Comment: Scoping is done and recorded in GOAL.md (git repos are free via HEAD hash; curated trees only); the build itself was deliberately not started.
- Refs: none recorded
- Size: 764 bytes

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

### keep-the-four-repos-healthy

- Status: inactive-paused
- What: Keep developing-today/code, opencode, openchamber, and darwin-nix healthy via scheduled sweeps, triage, and the queue/orchestration machinery.
- Comment: The biggest automation owner (~65 crons at its height: repo sweeps, work loop, PR review, stewardship support) — all disabled by the full stop; kept state includes pr-review-state-b.json and the live provider-quota-registry.md.
- Refs: developing-today/code#1408 (Project #4 reconciliation failures), developing-today/code#6853 (queue lane-identity outage); hidden_files/provider-quota-registry.md
- Size: 9,126,600 bytes

### laptop-lan-network-fix-ipv6-latency

- Status: held
- What: Fix the laptop LAN's IPv6 (ULA-only, no upstream) and ~300–470ms round-trip times, likely router/ISP-side.
- Comment: PARKED by Drew's ruling 2026-11-08 — stays parked, not dropped; the commandcode-proxy workaround has been in place since 2026-10-25.
- Refs: none recorded
- Size: 949 bytes

### laptop-remote-access-amd-framework-laptop-multiple-methods

- Status: blocked
- What: Give Muse several independent working routes into Drew's Framework laptop (amd): Antigravity Remote Control, Tailscale, SSH, Claude/Codex Remote Control, OpenCode remote, Desktop Commander.
- Comment: Blocked on the laptop channel, down continuously since 2026-12-14; the Desktop Commander door at commander.security.cab still answers (401 probe, 2026-12-18) even while the ssh/agent legs are down.
- Refs: none recorded
- Size: 3,406 bytes

### late-night-shift-priorities

- Status: inactive-paused
- What: The evening ritual of choosing the overnight shift's priorities, off-limits items, and spending cap with Drew.
- Comment: The nightly process stopped with the full stop; the most recent picks on record (Nov 16–17 candidates) were still awaiting Drew's reply.
- Refs: hidden_files/tonight-2026-11-16-candidates.md; developing-today/code#10868, developing-today-forks/opencode#2554, developing-today-forks/opencode#2555, PR #10314 (overnight candidates named in GOAL.md)
- Size: 3,611 bytes

### link-system-improvements-dry-run-everywhere-backup-before-overwrite-relative-vs-absolute-low-priority

- Status: pending
- What: Three low-priority link-system items from the Mise/chezmoi review: dry-run mode, backup-before-overwrite audit, relative-vs-absolute linking with conflict reporting.
- Comment: Defined and explicitly low priority; no start evidence in the workspace.
- Refs: none recorded
- Size: 832 bytes

### look-into-agent-fs-and-llm-wiki-further

- Status: unknown-stale
- What: Look into agent-fs (shared filesystem for AI agents) and llm-wiki (LLM-maintained markdown knowledge base) further.
- Comment: Only reminder scheduling is recorded (Thu/Fri/Sat slots, long past); no investigation output in the workspace.
- Refs: none recorded
- Size: 400 bytes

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

### multi-transport-reach-any-protocol-as-a-carrier-for-the-p2p-id-fleet-stack

- Status: active
- What: Long-term goal (personal goal goal_c32a25552ada): make the P2P/ID/fleet stack reachable over many alternate transports, each adapter declaring its level, asymmetric paths first-class.
- Comment: Programme filed 2026-11-23 and still in the design/queue stage — nothing built yet; not cron-driven, so the full stop does not pause it, but no lane is currently dispatched on it.
- Refs: developing-today/code#13926 (epic), developing-today/code#13929 (transport-adapter contract design), fleet task 21620 (slice S1, queued)
- Size: 667 bytes

### muse-cli-finish-wiring-login-opencode-code-repo-quota-behaviour

- Status: held
- What: Finish Muse CLI wiring: subscription login, quota-exhaustion behaviour on both payment paths, OpenCode integration, and setup in the code repo.
- Comment: Step 1 (muse login) has to be done WITH Drew via a device code, so the wiring is waiting on a session with him.
- Refs: none recorded
- Size: 1,399 bytes

### nix-real-store-mcpx-opencode-setup

- Status: inactive-paused
- What: Drew's standing nix programme — real store, mcpx imported and configured to parity, opencode with the mcpx plugin, fixes pushed back to his repos.
- Comment: A 15-minute cron drove it until done; that cron is disabled under the full stop. Kept state: hidden_files/schedule-state.json; GOAL.md names ~/notes/TODO.md as the source of truth.
- Refs: ~/notes/TODO.md; files/demo-script.md
- Size: 331,589 bytes

### onnx-runtime-1-31-1-public-mirror

- Status: completed-removed
- What: Publish a public, hash-verified mirror of the pinned ONNX Runtime 1.31.1 source and point CI at it.
- Comment: Tracked item goal_0584af6f228e completed — GOAL.md records COMPLETE, verified firsthand 2026-12-03, mirror published and consumed by CI; workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: https://github.com/developing-today-forks/onnxruntime-src (public mirror, release v1.31.1); hidden_files/verification-2026-12-03.md (evidence, now only in the backup snapshot)
- Size: removed 2026-12-20 (was 536 bytes after reduction)

### openchamber-session-review-oct-17-24-resume-unresolved

- Status: unknown-stale
- What: Review every OpenChamber laptop session from Oct 17–24, 2026, classify resolved vs unresolved, and resume the unresolved ones.
- Comment: GOAL.md records the review was done and exactly one substantive session was left unresolved (Multiple Provider Instances, killed by the Claude session limit) and was being resumed; the resumption's outcome is not recorded in the workspace.
- Refs: files/session-review-and-burn-guidelines-2026-10-24.md; hidden_files/opencode-go-quota-state.json
- Size: 39,564 bytes

### openclaw-slack-channel-archer-style-app-setup-muse-doing-it

- Status: blocked
- What: Create an OpenClaw Slack app the way the Archer app was built, install it to Developing Today, file the tokens in Bitwarden, and wire channels.slack on the laptop.
- Comment: All execution is on the laptop (OpenClaw home, nix rebuild, verification), and the laptop channel has been down since 2026-12-14.
- Refs: Slack app A0CBTJAR4S1 (Archer app, the manifest template, per GOAL.md); Bitwarden secret names openclaw.slack-bot-token / openclaw.slack-app-token (targets, per GOAL.md)
- Size: 634 bytes

### openclaw-telegram-channel-needs-drew-s-botfather-step

- Status: completed-removed
- What: Wire OpenClaw's Telegram channel once Drew created a bot via BotFather and filed the token in Bitwarden.
- Comment: GOAL.md banner records COMPLETED 2026-11-07 — bot @shed_openclaw_bot is live and the tracked item closed with evidence 2026-11-08. Note: this workspace was NOT among the six removed 2026-12-20; it remains on disk as a completed record.
- Refs: developing-today/code#1029; bot @shed_openclaw_bot; Bitwarden secret name openclaw.telegram-bot-token (per GOAL.md)
- Size: 846 bytes

### openclaw-whatsapp-channel-needs-drew-present-for-qr-pairing

- Status: blocked
- What: Link OpenClaw's WhatsApp channel by QR pairing on the laptop, with Drew's number as the allowlist.
- Comment: Needs two things that are both unavailable: Drew present with his phone for the QR scan, and the laptop channel (down since 2026-12-14).
- Refs: developing-today/code#1029
- Size: 532 bytes

### own-quota-percentage-benchmark-tool-low-priority

- Status: pending
- What: Build a fixed-token benchmark tool that measures what percentage of each plan's quotas a standard run consumes across 4-hour, 1-day, and monthly windows.
- Comment: GOAL.md records it was captured 2026-10-21 and deliberately not started — low priority; a 2026-11-07 ruling also limits any future build to plan-value measurement, not admission probes.
- Refs: hidden_files/probe-design-full-2026-10-21.md (full probe design, per GOAL.md)
- Size: 1,406 bytes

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

### pm-stack-single-url-project-hub-own-end-to-end

- Status: unknown-stale
- What: Own the PM stack improvement programme end to end — Kaneo, ready-for-agent, Pad, Grist, and an aggregator delivering one URL with quotas, health, and the roadmap hierarchy.
- Comment: The workspace holds only GOAL.md (712 bytes) — no deliverables or activity records; the direction was later folded into the Unified PM/ID programme (code#25896).
- Refs: none recorded
- Size: 712 bytes

### resurface-id-next-horizons-discussion-1240-to-drew-on-triggers

- Status: inactive-paused
- What: Resurface the post-Phase-13 planning discussion (code#1240) to Drew when a trigger fires: Phase-12 queue completes, open app/id issues run low, or 7 days pass.
- Comment: The scheduled trigger check is disabled under the full stop, so no resurface can fire; the discussion itself is deliberately do-not-work until Drew engages.
- Refs: developing-today/code#1240 (discussion), developing-today/code#1235 (Path-to-Phase-12 queue), developing-today/code#1295 (resurface rule); ~/workspace/id-dashboard-push/horizons-state.json
- Size: 653 bytes

### sandbox-rebuild

- Status: pending
- What: Rebuild the Muse sandbox from R2 backups via the bootstrap script — restore config/home, join the tailnet as "muse", install fleet.
- Comment: GOAL.md records the restore itself is fully done; the tailnet, fleet, persist, init, and check phases remain pending a userspace-mode retry (TUN creation is not permitted in this sandbox).
- Refs: none recorded
- Size: 456 bytes

### scope-cloudflare-programmable-flow-protection-for-iroh-relays

- Status: completed-removed
- What: Scope Cloudflare Programmable Flow Protection (eBPF DDoS filtering for UDP, Magic Transit add-on) for the Iroh relay fleet.
- Comment: Tracked item goal_4eb9f5b66e3e completed 2026-12-17 — verdict: PFP applies only to the relay fleet and needs a Magic Transit Enterprise + PFP sales quote; keep on the list, don't buy today. Workspace removed 2026-12-20, content preserved in the 2026-12-18 backup snapshot.
- Refs: none recorded
- Size: removed 2026-12-20 (was 763 bytes after reduction)

### second-porkbun-account-file-api-access-for-the-drewrypope-com-group

- Status: completed-removed
- What: Get API access filed in Bitwarden for Drew's second Porkbun account (the drewrypope.com group) so its domains' renewal state and DNS can be verified.
- Comment: GOAL.md records COMPLETE — 2026-11-05: audit + API setup finished in a laptop session, full-access pair vaulted and verified live against all 8 domains. Note: this workspace was NOT among the six removed 2026-12-20; it remains on disk as a completed record.
- Refs: developing-today/code#902 (gap, closed by comment 6663547553), developing-today/code#1943 (comment 6663537389); Bitwarden secret names porkbun.dezren-full-api-key / porkbun.dezren-full-secret-key (per GOAL.md)
- Size: 3,430 bytes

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

### super-app-on-the-id-graph-social-world-arcade-and-game-launcher

- Status: active
- What: Build Super (personal goal goal_465ff12ad9ff): a Habbo-style 2.5D social world + game launcher on the ID graph — hotel/bar/arcade/backroom/warehouse + tubes, replay, leaderboards, offline play.
- Comment: Core is on main (PR #27676 + #27705 merged 2026-12-18, with a skipped-checks validation debt on code#27678); the 289-item scorecard stands at 118 implemented / 136 partial / 35 absent, and the hosted-edition deployment (code#27686) plus the latency re-run are the top owed items.
- Refs: developing-today/code#27657 (delivery epic) + children #27658–#27668; PR #27676, PR #27705, PR #27680 (granular breakdown), PR #27696 (doc index); gap issues #27681–#27692; hidden_files/verification-super-impl-2026-12-18.md, hidden_files/verification-platform-2026-12-18.md
- Size: 153,962 bytes

### turso-atlas-v2-storage-meter-recheck

- Status: unknown-stale
- What: One-time recheck that the Turso atlas settles at ~1.7 GB (org ~1.75 GB of the 5 GB free plan) after the 2026-10-31 publish v2 load, then close.
- Comment: No evidence in the workspace that the recheck ever ran; the related Atlas cron jobs were deleted 2026-12-17 with every drain recorded NOT RUN.
- Refs: none recorded
- Size: 410 bytes

### unified-pm-id-platform-and-fleet-deploy-release-system

- Status: active
- What: Unified PM/ID platform (personal goal goal_80761ea8c497): one system, two apps (PM + ID), all builds/deploys through the fleet binary, Git tags as the system of record.
- Comment: Design and version-algebra spec are landed and closed; the #25900 version core is implemented locally but its push timed out 2026-12-17 and still has no PR, PR #25964 (Worker source preservation) is open, and the ~90-minute status-report cron is disabled under the full stop (report #51 was the last).
- Refs: developing-today/code#25896 (epic) + series #25897–#25914; PR #25917 (design), PR #25950 (version algebra), PR #25942 (deploy wrappers), PR #25964 (open); developing-today/code#25900 (version core, push owed)
- Size: 68,902 bytes

### unusual-charge-watch

- Status: held
- What: A daily read-only check of Drew's linked bank transactions flagging unusual merchants, amounts, or duplicates.
- Comment: Not paused by the full stop — Drew cancelled this watch and its stewardship METAPAY scan himself on 2026-11-22; GOAL.md says do not resume either without his fresh instruction.
- Refs: none recorded
- Size: 1,107,194 bytes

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

### zettelkasten-notes-system-emanote-repos

- Status: active
- What: Drew's Emanote Zettelkasten notes system — Muse explodes his brain-dumps into small interlinked datetime-ID notes, commits and pushes, and spins out the tasks they imply.
- Comment: A standing system Drew confirmed ACTIVE on 2026-11-07; it is not cron-driven — it advances interactively whenever he provides brain-dumps, so the full stop does not pause it.
- Refs: none recorded
- Size: 550 bytes
