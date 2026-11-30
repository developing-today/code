# Issue census extension — 2026-11-29 — Xaltha

Provenance: ordered by Drew 2026-11-29 15:42 CST (relayed in his five-step seat-fix prompt, main chat 2026-11-29 20:38 CST). This extends the 2026-11-29 census ([Issue census — 2026-11-29](2026-11-29_issue-census_xaltha.md), 896 issues across six repos) to the 40 open issues it did not cover, using the same method (pool skill `issue-census`): every issue verified firsthand — full body + comments via pooled fleet gh only — findings fixed with a census **comment** and labels where the repo has them; no bodies edited, nothing closed. Four parallel lanes (EXT-G1–G4). Author: Xaltha.

## Scope and verdicts

| Group     | Scope                                                                                                                                                                                     | ready  | blocked | stale | needs-detail |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ | ------- | ----- | ------------ |
| EXT-G1    | dezren39/fleet — all 10 open                                                                                                                                                              | 6      | 3       | 1     | 0            |
| EXT-G2    | developing-today/nix-cache #7–#12; developing-today/scoop-developing-today #2, #4–#9 (13)                                                                                                 | 7      | 0       | 5     | 1            |
| EXT-G3    | developing-today/MastodonFriendCheck #8–#11; developing-today/chip #1, #2; developing-today/opencode-auto-continue #3, #7; developing-today/cli #1; developing-today/hardware-doc #3 (10) | 3      | 0       | 0     | 7            |
| EXT-G4    | developing-today-forks/scoop-charmbracelet #1, #2; dezren39/hatch-drawer #1; dezren39/dezren39 #3, #23; dezren39/chunk-text #15, #16 (7)                                                  | 2      | 0       | 3     | 2            |
| **Total** | **40**                                                                                                                                                                                    | **18** | **3**   | **9** | **10**       |

## Work applied

- **38 census comments posted**, each read-back verified (EXT-G1: 10, EXT-G2: 13, EXT-G3: 10, EXT-G4: 5). Each comment records the detail/evidence gaps, names the blocker explicitly (or states none found), and records the priority call with reasoning.
- **2 comments undeliverable**: developing-today-forks/scoop-charmbracelet is **archived/read-only** — comment POSTs return HTTP 403 and label adds fail with "Repository was archived so is read-only". Both issues (#1, #2) were fully verified (verdict needs-detail, priority normal); any action on them requires the owner to unarchive the repo first.
- **Label operations**: dezren39/fleet#88 gained `stray-work` + `audit-7` (matching its sibling leg trackers) and `status/triaged` → `status/blocked`; dezren39/dezren39#23 lost `queue/parked` + `status/parked` (see below). Everywhere else, existing priority/kind/status labels were checked against each repo's own label set and ratified in the comments rather than churned — most had already been set by the day's earlier passes.

## Notables

- **dezren39/fleet#88 (build leg) — blocked on an account-holder act**: the terminal failure is a GHCR push denial ("token does not match expected scopes") pushing into the developing-today org namespace. Fix: replace or re-scope the org GHCR PAT. Latent secondary defect: ftpmirror.gnu.org bash-patch fetch timeouts.
- **dezren39/fleet#87 (sync-upstream on new org forks) — blocked on the install step**: the 2026-11-29 decision to install the fleet App on the new org forks is taken; the browser/sudo-gated install itself (account holder) is the sole remaining blocker. The workflow slice already landed in fleet PR #101.
- **dezren39/fleet#127 (TLS UnknownIssuer on dispatch) — blocked on live re-verification**: the code fix merged (developing-today/code PRs #15841, #16190). The Xaltha seat's binary now reports a local build `0.1.0-dev.15618+gf7f45d6...` (previously the pre-fix build), but no live dispatch evidence has been posted yet, so the wake condition stands. Twin: developing-today/code#15575.
- **dezren39/fleet#128 — ready**: fully specified T1 credential-provisioning feature, no blockers. Its `status/needs-triage` label predates two written census triages; flagged on the issue for the picker-upper to move on pickup.
- **dezren39/fleet#35–#39 (standing leg trackers) — ready by design**: all green in the two newest gated runs, long green trails; they stay open as trackers.
- **dezren39/dezren39#23 — unparked**: its 2026-11-24 park named one reason (open PR #34 touching the same readme workflow); PR #34 merged 2026-11-24T18:45:12Z, so the resume condition is met and the issue is ready (digest-pin + persist-credentials items the expected remaining core). Park labels removed.
- **Stale pile**: nix-cache #8–#11 are shipped tracking homes (register C1/C1.1/C1.2/C1.3) — close-ready for the owner's closure pass, or to be parked by his decision. dezren39/chunk-text #15 and #16 closed as completed during the day (lane 1552-E; #15 cross-references PR #36). Two stale verdicts are **explicitly not close-ready**: dezren39/fleet#133 and scoop-developing-today#2 are Renovate Dependency Dashboards, which Renovate maintains and needs open.
- **Needs-detail concentration**: all four MastodonFriendCheck issues (#8–#11), both chip issues (#1, #2), and cli#1 are bare-link or originally-empty-body notes from 2022–2024 whose destination/bindings/behaviour/intent is recorded nowhere; each census comment names exactly what a picker-upper would need recorded. scoop-developing-today#6 (hash check) needs one line naming the in-scope goreleaser-published manifests.

## Overlap on record

A parallel census-extension pass (posting identity `developing-today-backup`, ~21:53–22:31Z on 2026-11-29) had already commented on most of these 40 issues and applied taxonomy labels before these lanes ran — and on several scoop-developing-today and chunk-text issues it **appended acceptance criteria to issue bodies**, which the census method forbids (comments + labels only; bodies are the author's). The EXT lanes re-verified every issue independently regardless and based their verdicts on the live state; the two runs must not be double-counted as separate censuses, and the body-append practice is recorded here so it is not repeated.
