# Memory reduction report — 2026-12-20

Executed under Drew's 2026-12-18 order ("review all of the goals and memory files, make sure you have a backup of everything when you started, and then feel free to delete and reduce anywhere you can until we have a very lean system"), continuing his 2026-12-17 direction that memories be "closer to fresh and very tight."

Scope of this pass: `~/memory/` only (a symlink into `~/hatch-personal/memory` — edits are in the hatch-personal git working tree; **nothing was committed**). `~/MEMORY.md` was NOT edited; suggested trims are listed at the end.

## Backup of record (verified before any deletion)

- `~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst` — 482,057,971 bytes
- sha256 `a7af5513caa07f9806cb6c4170af58ac427cb1c51cc0c52808f56c79e65e974b` — **re-verified locally on 2026-12-20 before deleting anything** (computed hash matches the recorded `.sha256` file exactly). An R2 copy was also PUT (HTTP 200) during the original backup run.
- Everything removed in this pass is recoverable from that tar (paths inside it mirror `memory/…`).

## Before / after

| Area                        | Before                      | After                              | Change                                                |
| --------------------------- | --------------------------- | ---------------------------------- | ----------------------------------------------------- |
| Whole `~/memory/` tree      | 177 files, 65,110,132 bytes | 111 content files, 6,674,869 bytes | −66 files, −58,435,263 bytes (−89.7%)                 |
| Daily notes (`memory/*.md`) | 79 files, 64,566,989 bytes  | 13 files, 6,445,362 bytes          | −66 files, −58,121,627 bytes                          |
| Topics (`memory/topics/`)   | 87 files, 527,628 bytes     | 88 files, 213,992 bytes            | −313,636 bytes (45 tombstones + 1 salvage file added) |
| People (`memory/people/`)   | 7 files, 11,731 bytes       | 7 files, 11,731 bytes              | unchanged                                             |
| Groups (`memory/groups/`)   | 2 files, 3,189 bytes        | 2 files, 3,189 bytes               | unchanged                                             |

(Out of scope and untouched: `memory/shopping/PROFILE.md`, empty `memory/products/`, `.mem.lock`.)

## What was deleted — daily notes

Kept whole, per the rule: the last 14 days, **2026-12-06 through 2026-12-18** (13 files).

Deleted: **66 daily files, 2026-09-28 → 2026-12-05, 58,121,627 bytes**, each logged with path + size in `deleted-memory-manifest.txt` (same folder as this report).

Salvage check performed before deletion:

- Sampled older dailies across the range (2026-09-28, 2026-10-08, 2026-10-23, 2026-11-07, 2026-11-25, 2026-12-05). Their content is run-by-run history — boot-init checks, lane shifts, CI watches, issue sweeps, cron run records — exactly the class MEMORY.md's own hygiene rule assigns to the daily notes / backup rather than the durable record.
- Grepped all 66 files for durable-personal markers (Joyce, Ronnie, Mary, Oliver, Osseo, Fidelity, VERX, birthday, etc.) and confirmed each durable fact is already represented in `~/MEMORY.md`, `~/USER.md`, `people/joyce.md`, or `topics/drew-profile-import.md`.

## What was salvaged, and where

Created **`memory/topics/legacy-salvage-2026-12-20.md`** (1,949 bytes) before deleting. It records:

- What the older daily notes were (run history) and where their full text now lives (the backup tar; plus the 2026-12-17 R2 backup for pre-tighten MEMORY.md text).
- The durable-facts checklist verified present elsewhere (Drew profile/birthday, Joyce + joint filing + Menomonie knitting, pets + Osseo Veterinary Clinic address, Fidelity/VERX, the IR-244 work contacts, Sol's six-point plan).
- An evidence-pointer note: `people/*.md` and `groups/*.md` cite line numbers in `memory/2026-09-30.md`, which was deleted in this pass; the cited text survives verbatim inside the backup tar.

No other unrepresented durable facts were found in the sampled/searched material, so nothing else needed salvaging.

## What was reduced — topics (45 files → 5-line tombstones)

Each reduced file now holds: what it was, its outcome, and where the full record lives (the backup tar + any GitHub issue/PR). Before/after size for every file is logged in `deleted-memory-manifest.txt`. Topics subtotal: **336,615 → 21,030 bytes**.

Classes reduced:

- **Verbatim MEMORY.md offload archives (15):** about-drew-imports-archive-2026-10-29, commitments-archive-2026-10-29, facts-archive-2026-10-29, inbox-archive-2026-10-29, openclaw-privacy-backup-2026-10-28, nix-cache-experiments-2026-10, memory-diet-overflow-2026-10-28, memory-diet-overflow-2026-10-31, memory-full-text-2026-10-29, memory-overflow-2026-11-08, size-pass-archive-2026-10-30 / 11-01 / 11-02 / 11-03 / 11-04 / 11-07 / 11-16 (7 files — counted within the 15 above as a group; full list in the manifest). All superseded by the 2026-12-17 tight rewrite of MEMORY.md.
- **Closed incident/fix/correction records (6):** backup-churn-mirror-2026-11-15, code9549-renewal-fix-2026-11-15, janitor-archive-correction-2026-11-07, muse-cli-correction, config-reconcile, laptop-cleanup (+ laptop-opencode-config).
- **Closed event/session/chat records (13):** assistant-snapshot-import, chatgpt-export-import, claude-account-snapshot, multi-provider-session, openchamber-session-review, cloudflare-meta-chat, turso-meta-chat, oci-servers-chat (OCI stood down 2026-10-31), saas-pricing-side-chat, meta-console-read, muse-direct-door, free-model-switch-2026-11-14, transport-2026-11-15.
- **Superseded programme/build records (7):** id-program-2026-10-28 (superseded by the 2026-12-14 PM/ID programme, code#25896), pm-dashboard, repo-update-workflows, repo-issue-sweeps, nov15-rulings-detail-2026-11-15, standing-deliveries (its cron was deleted 2026-12-17), nix-cache + nix-cache-benchmark.

Kept intact (43 topic files): everything carrying standing rules (external-comms-rule-2026-11-05, ai-gateway-search-exception-2026-11-06, provider-auth-renewal-2026-11-05, testing-doctrine-2026-11-04, library-follow-up-rules, standing-rules), live blockers/programmes (basement-cluster, notes-system, google-ai-pro, stewardship-commission, supabase, openclaw-laptop, muse-dot-bridge), operative detail behind AGENTS.md (agents-detail-execution-mechanics, agents-detail-model-selection, agents-detail-rule-history), model/pool doctrine (model-routing, model-efficiency-discipline, ai-plan-fleet, meta-muse-two-things), credential-location and machine-fact files (1password-accounts, bitwarden-secrets, cloudflare-creds, cloudflare-setup, nix-symlinked-store, omnibin, repo-split, laptop-agent, laptop-remote-access, opencode-go-workspaces, two-chatgpt-accounts, session-change-rule, in-flight-log, boot-telemetry, account-connection-campaign, aa-benchmarks, chatgpt-student-claim, drew-profile-import, projects-import, reflective-occasion, worlds-rulings-2026-11-04), plus the new salvage file.

## People / groups — checked, nothing removed

All six person pages (Joyce, Sol, Claudio Braga, David Hoffman, Michael Guth, Shamika Smith) carry recorded relationship facts — none are empty templates — so per the rule none were removed. The one group page (Triage/Systems - Cloud OPs Standup) also carries facts. Both INDEX.md files kept. Logged in the manifest.

Pre-existing gap noticed, not fixed (outside this pass's rules): `people/INDEX.md` references a Felix page, but no `people/felix.md` exists in the tree. Felix's records live in the daily notes (now in the backup) and in goal workspaces.

## Suggested trims for ~/MEMORY.md — NOT applied

`~/MEMORY.md` is 180 lines / 50,249 bytes. Suggestions only, per instructions:

1. **Line 178 (Reference archives):** the pointers to `memory/topics/memory-full-text-2026-10-29.md` and `memory/topics/memory-overflow-2026-11-08.md` now land on tombstones. Repoint that bullet to the backup tar (`~/workspace/lean-backup-2026-12-18/backup-2026-12-18.tar.zst`, sha256 a7af5513…) or drop it — the 2026-12-17 R2 backup pointer in the same section already covers the pre-rewrite text.
2. **Flag holds section (lines 44–49):** the single largest block — the full approved-set enumeration. It duplicates material in the 2026-12-17 R2 backup's pre-rewrite MEMORY.md. Because these are "never re-offer" safety records, do NOT trim on an agent's say-so; if Drew wants it leaner, the safe form is mechanics + "sets enumerated in the 2026-12-17 R2 backup, all APPROVED" with the backup pointer. Drew-decision item.
3. **Programmes & live threads (lines 151–175):** several entries are completed (e.g., the Flow Protection scoping is marked complete 2026-12-17; investigation trackers #13264/#13272 marked COMPLETE). Suggest moving completed programme lines to a single tombstone-style pointer line, keeping only live threads (Super, PM/ID, multi-transport, home cluster, notes) at full length.
4. **Fast-dating status lines:** "quota-view.md last modified 2026-12-09", "Feed freshest unit 2026-11-21", the Discord nudge note (its cron is disabled under the full stop), and the integrator lease lines (leases expired 2026-12-18T02:28:39Z) are snapshots that silently go stale. Suggest either an "as of" refresh pass or trimming them to pointers to their live trackers.
5. **Daily-note citations:** MEMORY.md and the people/group pages cite specific daily-note files/lines as evidence. The pre-2026-12-06 citations now resolve to the backup tar; a one-line global note ("daily notes before 2026-12-06 live in the 2026-12-18 backup tar") near the top would make every such citation honest without editing each one.
6. **Explicitly NOT a trim candidate:** the Standing rules section (lines 50–84) duplicates AGENTS.md, but Drew's 2026-10-31 order keeps the critical set in both files on purpose. Leave it unless Drew reverses that order.

## Records

- Deletion/reduction log: `~/workspace/lean-backup-2026-12-18/deleted-memory-manifest.txt` (128 lines: 66 daily deletions with sizes, 45 topic reductions with before→after sizes, people/groups check, salvage creation).
- Salvage file: `~/memory/topics/legacy-salvage-2026-12-20.md`.
- Nothing was committed to git; the hatch-personal working tree now shows these deletions/modifications for Drew's review.
