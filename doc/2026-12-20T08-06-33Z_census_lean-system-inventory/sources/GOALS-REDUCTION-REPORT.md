# Goal Workspaces — Lean Reduction Report

Date: 2026-12-20 (work ordered by Drew 2026-12-18)

## Backup (taken before any deletion)

- Snapshot: `~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst` — 482,057,971 bytes, sha256 `a7af5513caa07f9806cb6c4170af58ac427cb1c51cc0c52808f56c79e65e974b` (verified locally; copy also PUT to R2 bucket `hatch-personal-large-files`, key `lean-backup-2026-12-18/backup-2026-12-18.tar.zst`, HTTP 200). Everything deleted below is recoverable from this snapshot.
- Audit trail: `~/workspace/lean-backup-2026-12-18/deleted-goals-manifest.txt` — 97,807 lines, one line per deleted file with its byte size, written before deletion.

## Totals

- Workspaces reviewed: 66
- Total before: 2,865,838,742 bytes (2733.08 MB)
- Total after: 14,993,092 bytes (14.30 MB)
- Reduction: 99.5% — 2718.78 MB removed

## What was kept (every workspace)

- `GOAL.md`, everything under `files/` (user-facing deliverables), `crons/` and `references/` (small standing config).
- In each `hidden_files/`: the single newest state/summary file, where one existed.
- In the three active program workspaces (Super, unified PM/ID, multi-transport reach): the newest verification/report/state files in `hidden_files/` were kept; only other bulk was trimmed.

## What was deleted (classes)

- Bulk run records under `hidden_files/`: per-run lane logs and review runs (e.g. ~93,000 files in keep-the-four-repos-healthy: pr-review / prcr run dirs, coverage-audit, closed-review-90d, hunt and dispatch-packet snapshots, queue captures).
- Rotated and corrupted state copies: ~1,400 files in pending-decisions (pending-questions.json.bak-prerun / .corrupt-* / .clobbered-* copies at ~4.4 MB each, per-run payload and script copies).
- Census and survey snapshots (code-repo-issue-resolution census-2026-11-29, 99 MB).
- Large logs/records >5 MB (e.g. lane full-flake log 15 MB, charges-fetcher JSONL archives, pool-change-ledger.md 5.1 MB).
- Build residue: `__pycache__` and similar cache dirs.
- Notable single deletion: stewardship `hidden_files/visibility/quota-view.md` (last modified 2026-12-09) was inside a bulk subdirectory and was deleted with it; it is in the backup and in the manifest if it is ever needed again.

## Kept because uncertain (in doubt → kept, per rules)

- `keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md` — 207,091 bytes — force-kept: referenced live source / in doubt
- `keep-the-four-repos-healthy/hidden_files/pr-review-state-b.json` — 6,586 bytes — newest state/summary file (kept per rules)
- `pending-decisions-hourly-questions-for-drew/hidden_files/pending-questions.json` — 3,500,631 bytes — newest state/summary file (kept per rules)
- `nix-real-store-mcpx-opencode-setup/hidden_files/schedule-state.json` — 476 bytes — newest state/summary file (kept per rules)
- `unusual-charge-watch/hidden_files/meta-shot-34-state.png` — 1,102,332 bytes — newest state/summary file (kept per rules)
- `fleet-reports-space/hidden_files/live-status-state.json` — 1,344 bytes — newest state/summary file (kept per rules)
- `super-app-on-the-id-graph-social-world-arcade-and-game-launcher/hidden_files/verification-super-impl-2026-12-18.md` — 85,437 bytes — protected workspace: newest verification/report/state file
- `super-app-on-the-id-graph-social-world-arcade-and-game-launcher/hidden_files/verification-platform-2026-12-18.md` — 53,891 bytes — protected workspace: newest verification/report/state file
- `openchamber-session-review-oct-17-24-resume-unresolved/hidden_files/opencode-go-quota-state.json` — 3,496 bytes — newest state/summary file (kept per rules)
- Note: `unusual-charge-watch/hidden_files/meta-shot-34-state.png` (1.1 MB) matched the "state" name pattern and was kept as that workspace's newest state file; it appears to be a screenshot and is a candidate for manual removal.

## Per-workspace before / after (bytes, largest first)

| Workspace                                                                                             |        Before |     After |
| ----------------------------------------------------------------------------------------------------- | ------------: | --------: |
| keep-the-four-repos-healthy                                                                           | 1,775,943,258 | 9,126,600 |
| pending-decisions-hourly-questions-for-drew                                                           |   868,832,522 | 3,548,050 |
| code-repo-issue-resolution                                                                            |    99,809,908 |    20,106 |
| nix-real-store-mcpx-opencode-setup                                                                    |    29,767,024 |   331,589 |
| unusual-charge-watch                                                                                  |    27,183,336 | 1,107,194 |
| model-deprecations-stealth-refreshes-watch                                                            |    26,847,475 |    14,726 |
| stewardship-commission-recurring-review-and-dispatch                                                  |    12,987,582 |    69,838 |
| usage-billing-hub-token-quotas-per-service-saas-limits                                                |    11,614,048 |    98,132 |
| fleet-reports-space                                                                                   |     3,781,907 |     1,344 |
| stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs                                             |     2,936,221 |   111,708 |
| supabase-muse-dev-platform-backups                                                                    |     2,665,946 |    72,384 |
| account-connection-campaign-every-service-signed-in-on-muse-s-machine                                 |     1,089,021 |    14,250 |
| super-app-on-the-id-graph-social-world-arcade-and-game-launcher                                       |       833,644 |   153,962 |
| weekly-token-usage-review                                                                             |       467,213 |    66,232 |
| unified-pm-id-platform-and-fleet-deploy-release-system                                                |       228,938 |    68,902 |
| daily-gmail-summary                                                                                   |       213,731 |     3,336 |
| avatar-backup-to-google-drive                                                                         |       198,354 |       710 |
| efficient-use-of-codespaces-actions-and-blacksmith                                                    |        99,494 |    61,783 |
| marketplace-deal-hunt-pc-parts                                                                        |        59,641 |       732 |
| amazon-business-earn-10-back-up-to-100                                                                |        54,880 |     1,915 |
| openchamber-session-review-oct-17-24-resume-unresolved                                                |        51,202 |    39,564 |
| backblaze-personal-backup-for-the-framework-laptop                                                    |        31,009 |       638 |
| late-night-shift-priorities                                                                           |        30,014 |     3,611 |
| developing-today-code-issue-resolution                                                                |        23,637 |    23,637 |
| morning-day-start-readout                                                                             |        19,786 |       694 |
| pet-care-schedule                                                                                     |        10,639 |     3,897 |
| cpu-memory-load-over-time-parallelism-efficiency-noisy-neighbors                                      |         6,127 |     5,294 |
| chatgpt-plus-student-popesdrew-cancel-before-feb-23-2027                                              |         5,923 |     5,923 |
| onnx-runtime-1-31-1-public-mirror                                                                     |         4,654 |       536 |
| second-porkbun-account-file-api-access-for-the-drewrypope-com-group                                   |         3,430 |     3,430 |
| laptop-remote-access-amd-framework-laptop-multiple-methods                                            |         3,406 |     3,406 |
| hatch-environment-recovery                                                                            |         3,157 |       562 |
| own-quota-percentage-benchmark-tool-low-priority                                                      |         2,721 |     1,406 |
| discord-login-setup-for-iroh-community-access                                                         |         2,514 |     2,514 |
| airthings-device-monitoring                                                                           |         1,836 |     1,836 |
| github-rulesets-audit-for-all-worked-in-repos                                                         |         1,786 |       953 |
| disk-performance-test-iops-bandwidth-baseline-for-the-main-drive                                      |         1,675 |       615 |
| basement-electrician-dedicated-20a-circuits-for-server-room                                           |         1,587 |     1,587 |
| muse-cli-finish-wiring-login-opencode-code-repo-quota-behaviour                                       |         1,399 |     1,399 |
| best-egg-autopay-date-update                                                                          |         1,398 |     1,398 |
| agent-sdks-scheduling-surfaces-investigation-muse-openclaw-dot                                        |           965 |       965 |
| laptop-lan-network-fix-ipv6-latency                                                                   |           949 |       949 |
| forks-org-cleanup-unchanged-clones-out-of-developing-today-forks                                      |           907 |       907 |
| explain-attaching-drew-s-own-dns-to-the-workers-pages-sites                                           |           868 |       868 |
| openclaw-telegram-channel-needs-drew-s-botfather-step                                                 |           846 |       846 |
| link-system-improvements-dry-run-everywhere-backup-before-overwrite-relative-vs-absolute-low-priority |           832 |       832 |
| hash-tree-manifest-for-backup-change-detection-scoping-done                                           |           764 |       764 |
| scope-cloudflare-programmable-flow-protection-for-iroh-relays                                         |           763 |       763 |
| github-pro-bots-runners-what-can-we-actually-use                                                      |           748 |       748 |
| pm-stack-single-url-project-hub-own-end-to-end                                                        |           712 |       712 |
| gem-ed25519-keypair-upload-to-drive-provided-keys-202612-gem                                          |           687 |       687 |
| multi-transport-reach-any-protocol-as-a-carrier-for-the-p2p-id-fleet-stack                            |           667 |       667 |
| resurface-id-next-horizons-discussion-1240-to-drew-on-triggers                                        |           653 |       653 |
| openclaw-slack-channel-archer-style-app-setup-muse-doing-it                                           |           634 |       634 |
| id-project-research-prompt-landing-and-starter-issue-url                                              |           600 |       600 |
| zettelkasten-notes-system-emanote-repos                                                               |           550 |       550 |
| openclaw-whatsapp-channel-needs-drew-present-for-qr-pairing                                           |           532 |       532 |
| crunchyroll-support-escalation-case-02444135-response-watch                                           |           511 |       511 |
| set-up-1password-op-so-muse-can-manage-secrets-itself                                                 |           502 |       502 |
| github-actions-usage-review-trim-to-what-s-needed                                                     |           495 |       495 |
| sandbox-rebuild                                                                                       |           456 |       456 |
| chatgpt-data-export-ready-email-watch                                                                 |           454 |       454 |
| gmail-email-categorization-rules                                                                      |           413 |       413 |
| turso-atlas-v2-storage-meter-recheck                                                                  |           410 |       410 |
| look-into-agent-fs-and-llm-wiki-further                                                               |           400 |       400 |
| developing-today-llc-annual-report-filing                                                             |           381 |       381 |

Workspaces not listed as reduced in narrative were already at or near their floor (GOAL.md plus small config only); their before/after figures above reflect the same hidden_files rule applied uniformly.
