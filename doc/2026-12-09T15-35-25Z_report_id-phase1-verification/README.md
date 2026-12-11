# ID research fan-out — Phase 1 start approval and verification of record

_Report, 2026-12-09. Author: Archer (Phase 1 intake lane). Refs #18437._

## What happened

On 2026-12-08 Drew asked for a long-term, difficult programme item from the ID research fan-out (#18437) and was told Phase 1 (research fan-out) was tracked but unstarted. On 2026-12-09 09:29 CST he approved: **"Start Phase 1 research fan-out on #18437."**

Before any launch, Phase 1's actual state was verified against `main` and the GitHub API — per Drew's standing rule (restated 2026-12-09) that seeing patches, published folders, or merged PRs is not confirmation that real work happened; work is confirmed only by reading the outcome back.

## Phase 1's scope, from the governing prompt

`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`, section "Phase 1 — Research fan-out": nine parallel tracks — (A) history and prior art; (B) data: stores, graphs, blobs, journals; (C) the graph layer: access, query, OCAP; (D) platforms: components, specializations, capability composition; (E) protocols and transports; (F) apps and a starter library; (G) purity/reproducibility taxonomy; (H) scale, hosting, the long horizon; (I) gap areas. Each track produces a research document (in depth, sourced) plus new inventory entries and candidate issues for Phase 2. The deliverables checklist requires each track document to end with "ideas for the inventory" and "candidate issues."

## Verdict

**Phase 1 was already executed on 2026-12-02/03. No duplicate fan-out was launched.** The "unstarted" framing Drew was given on 2026-12-08 was wrong; the evidence below is the correction.

## Evidence (all read back 2026-12-09)

1. **Nine dated track records exist on `origin/main`** at `doc/2026-12-02T19-30-00Z_research_track-*/README.md`, sizes measured via `git cat-file -s`: A 225,747 B; B 172,217 B; C 145,518 B; D 198,380 B; E 149,023 B; F 178,597 B; G 162,303 B; H 113,023 B; I 173,253 B (~1.52 MB total). Every record contains a candidate-issues section; Track A was read in full at its tail (candidate issues with labels, linked inventory IDs, dependencies, evidence, acceptance criteria) and Track E carries explicit "Ideas for the inventory" (§ at line 394) and "Candidate issues" (line 584) sections.
2. **Book chapters exist on main**: `pkgs/id/book/research/research-{history,data,graph-access,platforms,platform-composition,transports,apps,purity,scale-hosting,gaps}.md`, 12–36 KB each, indexed by `pkgs/id/book/research/research-fanout-records.md`, which maps each chapter to its dated record.
3. **All nine track PRs are MERGED**, verified by two independent legs:
   - GitHub GraphQL API (2026-12-09): #18818 merged 2026-12-03T05:40:28Z; #18824 05:52:02Z; #18829 05:57:38Z; #18831 06:10:09Z; #18625 2026-12-02T23:05:24Z; #18821 05:41:43Z; #18749 03:22:03Z; #18823 06:06:16Z; #18822 06:11:15Z.
   - Local `origin/main` history: merge commits 0e7aab325 (#18818), 199125b6a (#18824), f0aced290 (#18829), c814c7d40 (#18831), f85a41c42 (#18821), bfbb143bb (#18823), a39073cce (#18822); squash commits 573b11d26 (#18625) and f9e89fc3f (#18749) — timestamps matching the API to the second.
4. **Inventory accounting cross-checked against the TOML on main** (`pkgs/id/book/research/idea-inventory.toml`): 652 `[[idea]]` entries; status counts 512 `recorded` / 105 `open-issue` / 17 `partially-landed`, matching `research-idea-inventory.md` exactly. All 132 provisional Phase 1 entries are accounted for: 109 canonical entries (IDEA-0542..0650) plus merges/absorptions itemised in the Phase 2 aggregation record (`doc/2026-12-03T00-15-00Z_design_id-phase2-aggregation/`).
5. **The tracker's own comment history** (read 2026-12-09) records the 2026-12-03 lane fan-out: per-track claims and `track-landed` notes naming the same PRs.

## What remains open (downstream, not Phase 1)

- 512 of 652 inventory entries carry status `recorded` with no GitHub issue. Filing them is Phase 2's remainder (Phase 2's aggregation record itself landed 2026-12-03). This is the programme's largest unlaunched block and the natural next commission.
- Phase 3 book expansion and Phase 4 build-out are partially underway per the tracker (Phase 4: 17 `partially-landed` entries, 0 fully `landed`).

## Actions taken under Drew's approval

- Verification above (no research tracks dispatched — there was nothing unlaunched in Phase 1 to dispatch).
- Kickoff/verification comment posted on #18437 and read back: https://github.com/developing-today/code/issues/18437#issuecomment-7556393878
- This record.

## Reflection (standing requirement, abbreviated for a verification pass)

- **3 months:** the inventory's 512 unfiled entries are the visible debt; a reader will want the filing remainder commissioned or the `recorded` status renamed so it doesn't read as neglect.
- **1 year:** a second fan-out pass (per `research-fanout-records.md`'s own reflection) should write new dated records rather than edit these; this index will need a per-pass column.
- **2–5 years:** the dated records are the design rationale of record; keeping their index (`research-fanout-records.md`) accurate is what makes them findable once the authors are gone.
