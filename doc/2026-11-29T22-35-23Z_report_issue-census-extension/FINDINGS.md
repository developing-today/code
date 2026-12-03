# Issue Census — Extension Findings (remaining repos)

- **Date:** 2026-11-29
- **Author:** Archer
- **Scope:** every open issue in the twelve repos the main 2026-11-29 census did not cover — developing-today/hardware-doc, developing-today/opencode-auto-continue, developing-today/nix-cache, developing-today/cli, developing-today/scoop-developing-today, developing-today/MastodonFriendCheck, developing-today/chip, developing-today-forks/scoop-charmbracelet, dezren39/hatch-drawer, dezren39/dezren39, dezren39/chunk-text (30 issues, enumerated by search API 2026-11-29 ~15:45 CST and re-verified live one by one). This extends the main census record (`doc/2026-11-29T18-23-02Z_report_issue-census/` in developing-today/code; 906 issues across seven repos) to full coverage of the estate's open issues.
- **Method:** GitHub access via `fleet gh` only. Four census workers (groups A–D), staggered, each re-verifying every issue live (full body + all comments read firsthand) before any edit, and re-verifying after. Same treatment as the main census: one census comment per issue (title `Issue census — 2026-11-29 (extension)`), `## Acceptance criteria` appended where missing with the original body preserved verbatim, the fleet label taxonomy applied (exactly one kind/_, one priority/_, one status/_, one effort/_ per issue), missing taxonomy labels created in each repo with the exact name/color/description used in developing-today/code, conflicting labels fixed. Nothing was closed by the census, no closing keywords were used anywhere, and no underlying work was implemented.

## Totals per repo

| Repo                                       | Enumerated | Audited | Edited | Verified complete | Closed since enumeration | Not edited (reason)                   |
| ------------------------------------------ | ---------- | ------- | ------ | ----------------- | ------------------------ | ------------------------------------- |
| developing-today/hardware-doc              | 1          | 1       | 1      | 0                 | 0                        | 0                                     |
| developing-today/opencode-auto-continue    | 2          | 2       | 2      | 0                 | 0                        | 0                                     |
| developing-today/cli                       | 1          | 1       | 1      | 0                 | 0                        | 0                                     |
| developing-today/nix-cache                 | 6          | 6       | 6      | 0                 | 0                        | 0                                     |
| developing-today/chip                      | 2          | 2       | 2      | 0                 | 0                        | 0                                     |
| developing-today/scoop-developing-today    | 7          | 7       | 6      | 0                 | 0                        | 1 (#2, Renovate dashboard)            |
| developing-today/MastodonFriendCheck       | 4          | 4       | 4      | 0                 | 0                        | 0                                     |
| developing-today-forks/scoop-charmbracelet | 2          | 2       | 0      | 0                 | 0                        | 2 (#1, #2 — repo archived, read-only) |
| dezren39/hatch-drawer                      | 1          | 1       | 1      | 0                 | 0                        | 0                                     |
| dezren39/dezren39                          | 2          | 2       | 1      | 0                 | 0                        | 1 (#3, Renovate dashboard)            |
| dezren39/chunk-text                        | 2          | 2       | 2      | 0                 | 0                        | 0                                     |
| **Total**                                  | **30**     | **30**  | **26** | **0**             | **0**                    | **4**                                 |

Notes on the table:

- **No issue was verified complete as-is.** Unlike the main census (29% complete), every writable issue in these repos needed at least labels — most carried no labels at all (see gap pattern 1).
- **The two Renovate Dependency Dashboards** (scoop-developing-today#2, dezren39/dezren39#3) received the main census's dashboard treatment: a census comment recording the audit and the deliberate non-edit, no label or body changes (Renovate rewrites those issues itself; criteria and taxonomy labels do not fit).
- **scoop-charmbracelet is archived** (`isArchived: true`, verified live by the coordinator after the group pass). Both its open issues were fully audited; the first label-create attempt returned `HTTP 403: Repository was archived so is read-only`, writes stopped immediately per the census safety rule, and the prepared body/comment treatment is preserved in the group-D record for if the repo is ever unarchived. Neither issue is an upstream package request — both are this fork's own bucket work (manifest checksum recording; bucket tooling printing "updated" for unchanged versions) — they are frozen with the repo, not misdirected.
- **Post-census closures (not by the census):** dezren39/chunk-text issues 15 and 16 were edited and verified open during the pass, then claimed by work-loop lane 1552-E (agent notes 2026-11-29T22:04Z) and closed by that lane's work at 22:23Z and 22:34Z respectively, after the census pass completed. The census itself closed nothing.

## Fix counts

- **Labels created: 66 across 10 repos** (none possible in the archived repo; none needed beyond what is listed): hardware-doc 4 (kind/ci, priority/normal, status/needs-triage, effort/s); opencode-auto-continue 6 (kind/ci, kind/bug, priority/normal, priority/high, status/needs-triage, effort/s); cli 4 (kind/enhancement, priority/low, status/needs-triage, effort/s); nix-cache 12 and chip the same 12 (kind/ci, kind/design, kind/feature, kind/refactor, kind/question, priority/normal, priority/low, status/needs-triage, effort/xs, effort/s, effort/m, effort/l); scoop-developing-today 6 (kind/enhancement, kind/chore, priority/low, status/needs-triage, effort/s, effort/m); MastodonFriendCheck 9 (kind/feature, kind/bug, kind/question, priority/low, priority/normal, status/needs-triage, effort/xs, effort/s, effort/m); hatch-drawer 4 (kind/ci, priority/normal, status/needs-triage, effort/m); dezren39/dezren39 3 (kind/security, priority/high, effort/m — status/parked already existed there); chunk-text 6 (kind/feature, kind/enhancement, priority/low, status/needs-triage, effort/m, effort/s).
- **Labels applied:** every edited issue now carries exactly one kind/_, one priority/_, one status/_, one effort/_. **Labels removed: 2** — the bare GitHub defaults `enhancement` on nix-cache#7 and `bug` on dezren39/dezren39#23, each superseded by its kind/* form. Repo-specific labels (the nix-cache design-register set, app/readme-scribe, queue/parked) were kept everywhere.
- **Acceptance criteria appended: 21** (opencode-auto-continue 1, cli 1, nix-cache 4, chip 2, scoop-developing-today 6, MastodonFriendCheck 4, dezren39/dezren39 1, chunk-text 2), always with the original body preserved verbatim (including CRLF endings where present). On 5 issues (hardware-doc#3, opencode-auto-continue#7, nix-cache#12, nix-cache#7, hatch-drawer#1) acceptance substance already existed under an `Acceptance` / `Acceptance check` heading and was recorded as present, not duplicated.
- **Census comments posted: 28** (every issue except the two in the archived repo, where posting is impossible).
- **Blockers recorded: 1** — dezren39/dezren39#23 (security: pin readme-scribe's transitive Docker image): the fix is parked because open PR #34 in that repo changes the same workflow file; the resume condition (re-read the issue and PR #34, confirm no overlap) was already recorded in the issue's comments and its status/parked + queue/parked labels, so the census restated the park in its comment and added no body section. Every other issue was checked for a concrete wait (a named person, decision, external service, or issue/PR); none exists — the nix-cache shipped tracking homes' "stays open until Drew parks/abandons/supersedes" remainder is a lifecycle note, not a blocker, and was recorded as such.

## Most common gap patterns

1. **Whole repos outside the taxonomy.** Ten of the twelve repos had no kind/_, priority/_, status/_, or effort/_ labels at all — only GitHub defaults or nothing. All 4 group-A issues, all 11 group-C issues, and both chip issues carried zero labels before the census. These repos were effectively untriaged.
2. **Missing acceptance criteria** — 21 of 30 issues needed the section appended; where substance existed it sat under a bolded `Acceptance` line rather than the standard heading.
3. **Thin or empty bodies.** MastodonFriendCheck#8/#9/#10 have completely empty bodies (title-only asks from Feb 2023, untouched since); chunk-text#15/#16 have empty bodies with all substance in the author's single comment (a worked failing example; a complete mini-design); chip#1/#2 are fragmentary 2022 one-link notes into dezren39/chiploxide whose intent the census did not guess — the appended criteria require the ask to be spelled out on the issue before work. MastodonFriendCheck#11 is a bare link with no stated ask.
4. **Bot dashboards in scope** — two Renovate Dependency Dashboards (see above), the same class the main census met once in dezren39/fleet.
5. **An archived repo still holding open issues** — scoop-charmbracelet's 2 issues can receive no treatment at all while the repo is archived; unarchiving or transferring the asks is an owner decision, recorded here rather than actioned.
6. **The replication pattern.** The developing-today/code#2015 format auto-fix replication ask appears once per repo (hardware-doc#3, opencode-auto-continue#7, nix-cache#12) — per-repo instances of one programme, not duplicates; each was labelled in its own repo and the kinship noted in its census comment.

## Strengths worth naming

- The replication/register issues are well-evidenced: hardware-doc#3 and opencode-auto-continue#7 link the landed PoC and its verification; the nix-cache design-register set (#8–#11, under epic developing-today/code#8805) records shipped facts precisely, which let the census derive criteria from the record without inventing scope.
- dezren39/dezren39#23 is an exemplary security issue: line-linked evidence, impact in plain words, a suggested fix, and two independent re-verifications on the thread.
- hatch-drawer#1 already carried acceptance substance and verified PoC evidence with its parent (developing-today/code#2015) named — it needed labels only.

## Duplicates and upstream noise

- **Duplicates: none.** All seven scoop-developing-today asks are distinct packages/topics; chunk-text#15/#16 are distinct asks; the three replication issues are per-repo instances, not copies.
- **Upstream noise: none.** Even the archived fork's two issues are the fork's own bucket work, and cli#1's link-only filing reads as a bucket-add request for that repo itself.

## Verification

Coordinator spot-checks after the group passes (live, via `fleet gh`): hardware-doc#3 (exact label end state; census comment latest), nix-cache#9 and #7 (taxonomy labels applied alongside the retained design-register set; the bare `enhancement` default gone from #7), scoop-developing-today#2 (no labels, body untouched, census comment latest — dashboard treatment as designed), MastodonFriendCheck#8 (body is the appended criteria; labels correct), chunk-text#15/#16 (labels correct; both since closed by their owning lane — see the post-census note above), scoop-charmbracelet (repo `isArchived: true` confirmed; issue #1 untouched — its only comment is the author's from 2023).
