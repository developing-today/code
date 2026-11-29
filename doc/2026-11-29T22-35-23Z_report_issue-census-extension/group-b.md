# Issue census extension — group B records (2026-11-29)

Assignment: developing-today/nix-cache #12, #11, #10, #9, #8, #7; developing-today/chip #2, #1.
All access via `fleet gh` only. No issue closed; no closing keywords used. Every issue was re-verified live (state check) in the same run immediately before its edits, and re-viewed after edits to verify labels, body tail, and that the census comment is the latest comment. All 8 verified clean.

Labels created in repo (same 12-label taxonomy set created in EACH repo before applying; verified present in both repos' label lists afterward):
kind/ci, kind/design, kind/feature, kind/refactor, kind/question, priority/normal, priority/low, status/needs-triage, effort/xs, effort/s, effort/m, effort/l — exact names/colors/descriptions per the brief taxonomy.

Tallies:

- developing-today/nix-cache: audited 6 / edited 6 / verified complete-as-is 0 / closed-since-enumeration 0
- developing-today/chip: audited 2 / edited 2 / verified complete-as-is 0 / closed-since-enumeration 0
- Blockers recorded: none — no real blocker (named person/decision/external wait) found in any of the 8 bodies or comments (all 8 had zero comments at audit).

### developing-today/nix-cache#12 — replicate: format auto-fix workflow (auto-format) from developing-today/code PoC (#2015)

- Verdict: edited
- Live state: OPEN, created 2026-11-15, updated 2026-11-15. Labels before: []
- Strengths: Proven PoC cited with verified evidence (workflow run + bot commit in developing-today/code); four explicit invariants (formatting never gates a merge, pass never cancelled mid-commit, success-marker loop guard, bot commits direct to default branch); parent developing-today/code#2015 and decision developing-today/code#2230 (tier FULL-lite) recorded; fallback stated if no formattable sources.
- Gaps: No labels at all. Acceptance substance already present under the body's "Acceptance" heading.
- Blockers: none
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/ci, priority/normal, status/needs-triage, effort/m]; labels removed []; acceptance criteria appended no — already present in substance under "Acceptance"; census comment posted yes. Verified: labels exactly the target set, census comment latest.

### developing-today/nix-cache#11 — nix-cache presigned R2 upload URLs (shipped — tracking home)

- Verdict: edited
- Live state: OPEN, created 2026-11-12, updated 2026-11-12. Labels before: [design, epic/design-register, design/nix-cache, epic/turso-cloudflare] (all repo-specific, retained)
- Strengths: Shipped/completed 2026-10-07 with end-to-end verification (presign 200 → signed R2 URL → PUT 200); Drew's 2026-10-06 approval and rationale recorded; living document README.md (Architecture) + /presign route in src/index.ts; register entry C1.3, tracking epic developing-today/code#8805.
- Gaps: No acceptance criteria section; no taxonomy kind/_/priority/_/status/_/effort/_ labels.
- Blockers: none (standing condition in body — stays open until Drew parks/abandons or a successor supersedes — is not a blocker)
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/design, priority/low, status/needs-triage, effort/xs]; labels removed []; acceptance criteria appended yes (from shipped facts in the body only); census comment posted yes. Verified: target labels present alongside retained repo-specific labels, AC at body tail, census comment latest.

### developing-today/nix-cache#10 — nix-cache zstd push path (shipped — tracking home)

- Verdict: edited
- Live state: OPEN, created 2026-11-12, updated 2026-11-12. Labels before: [design, epic/design-register, design/nix-cache, epic/turso-cloudflare] (all repo-specific, retained)
- Strengths: Shipped/completed 2026-10-06; Drew's approval recorded; measured results in body (20 MB artifact: push 8s, pull 6s) with reason for custom script (nix copy hardcodes xz); living documents nix-cache-push-zstd.sh + BENCHMARK.md; register entry C1.2, tracking epic developing-today/code#8805.
- Gaps: No acceptance criteria section; no taxonomy kind/_/priority/_/status/_/effort/_ labels.
- Blockers: none (standing park/supersede condition is not a blocker)
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/design, priority/low, status/needs-triage, effort/xs]; labels removed []; acceptance criteria appended yes; census comment posted yes. Verified clean.

### developing-today/nix-cache#9 — nix-cache benchmark program — ours vs Cachix vs Attic, speed + cost model (shipped — tracking home)

- Verdict: edited
- Live state: OPEN, created 2026-11-12, updated 2026-11-12. Labels before: [design, epic/design-register, design/nix-cache, epic/turso-cloudflare] (all repo-specific, retained)
- Strengths: Shipped/completed 2026-10-06; scope and headline results in body (2 large + 12 small packages; cost model 1/10/50/100 GB + 1 GB daily churn; cachix-push skips cache.nixos.org finding); living document BENCHMARK.md; register entry C1.1, tracking epic developing-today/code#8805; Attic dead end honestly recorded (client cannot be built here, no path forward).
- Gaps: No acceptance criteria section; no taxonomy kind/_/priority/_/status/_/effort/_ labels.
- Blockers: none (Attic item is a recorded dead end, not a live blocker)
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/design, priority/low, status/needs-triage, effort/xs]; labels removed []; acceptance criteria appended yes; census comment posted yes. Verified clean.

### developing-today/nix-cache#8 — nix-cache — Nix binary cache on Cloudflare (shipped — tracking home)

- Verdict: edited
- Live state: OPEN, created 2026-11-12, updated 2026-11-12. Labels before: [design, epic/design-register, design/nix-cache, epic/turso-cloudflare] (all repo-specific, retained)
- Strengths: Shipped/completed 2026-10-05 with end-to-end verification (CA derivation round-tripped from the cache alone in 1.8s); shipped surface itemized (Worker, R2 nix-cache-nars, KV INDEX, D1 nix-cache-db, Queue nix-cache-indexing, daily cron orphan sweep); living document README.md (Architecture); register entry C1, tracking epic developing-today/code#8805; open follow-up correctly pointed at nix-cache#7.
- Gaps: No acceptance criteria section; no taxonomy kind/_/priority/_/status/_/effort/_ labels.
- Blockers: none (the follow-up named in the body is tracked in nix-cache#7)
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/design, priority/low, status/needs-triage, effort/xs]; labels removed []; acceptance criteria appended yes; census comment posted yes. Verified clean.

### developing-today/nix-cache#7 — nix-cache: retention/LRU GC — churned objects accumulate ~30GB/mo, orphan-sweep only

- Verdict: edited
- Live state: OPEN, created 2026-11-12, updated 2026-11-12. Labels before: [enhancement, design, epic/design-register, design/nix-cache, epic/turso-cloudflare]
- Strengths: Origin quoted (Drew's 2026-10-05 order); gap quantified (~30GB/mo, orphan-sweep only); tight 3-item scope (retention+LRU keeping KV/D1 consistent, extend existing daily cron, delete two probe objects with a real S3 client); register §C1 / epic developing-today/code#8805 linkage.
- Gaps: No taxonomy kind/_/priority/_/status/_/effort/_ labels; bare default "enhancement" duplicated the kind slot. Acceptance substance already present under "Acceptance check".
- Blockers: none (probe cleanup needing a real S3 client is a tooling note inside the scope, not a named wait)
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/feature, priority/normal, status/needs-triage, effort/l]; labels removed [enhancement — bare default duplicating kind/*]; acceptance criteria appended no — already present in substance under "Acceptance check"; census comment posted yes. Verified: target labels present, repo-specific labels retained, census comment latest.

### developing-today/chip#2 — woeds

- Verdict: edited
- Live state: OPEN, created 2022-02-23, updated 2022-02-23. Labels before: []
- Strengths: Two concrete references preserved: pinned code link (dezren39/chiploxide src/lang/syntax/trees/mod.rs L165 @ e4cc4e6) and the 1000 most common English words list, with shorthand "branch-fork" / "parse->build".
- Gaps: Fragmentary 2022 personal note; title and shorthand do not state an actionable ask; no labels, no acceptance criteria. Census did not guess the intended change — appended criteria include expanding the note into an explicit statement.
- Blockers: none
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/question, priority/low, status/needs-triage, effort/m]; labels removed []; acceptance criteria appended yes (kept to what the note references); census comment posted yes. Verified clean.

### developing-today/chip#1 — unify

- Verdict: edited
- Live state: OPEN, created 2022-02-23, updated 2022-02-23. Labels before: []
- Strengths: One concrete reference preserved: pinned code link (dezren39/chiploxide src/lang/syntax/trees/leafs.rs L3 @ e4cc4e6) under the title "unify".
- Gaps: Fragmentary 2022 personal note; a single link + one word do not state what should be unified; no labels, no acceptance criteria. Census did not guess the unification target — appended criteria include spelling it out on the issue. Classified kind/refactor from the title verb.
- Blockers: none
- Actions: labels created in repo [12-label taxonomy set]; labels added [kind/refactor, priority/low, status/needs-triage, effort/s]; labels removed []; acceptance criteria appended yes; census comment posted yes. Verified clean.

## Notes

- No duplicates within the assignment; no upstream noise (neither repo is a fork bucket in this group).
- No channel failures: every `fleet gh` call eventually succeeded, though the channel was slow (individual calls took ~10–90s; the label-creation batch of 24 calls took ~17 minutes). No repo hit the repeated-failure stop rule.
- nix-cache #8–#11 are a coherent shipped-design register set (entries C1, C1.1, C1.2, C1.3 under epic developing-today/code#8805); their only remaining action is Drew's park/abandon/supersede call, recorded in each body — deliberately not labelled status/parked, following the main census precedent of status/needs-triage for shipped tracking homes.
- chip #1 and #2 are stale (2022) fragmentary notes pointing into a different repo (dezren39/chiploxide); both now carry criteria requiring the ask to be spelled out before work.
