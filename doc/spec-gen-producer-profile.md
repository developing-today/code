---
created: 2026-12-08
last-modified: 2026-12-18
revision: 2
---

# Spec-gen producer profile

The role profile for the **spec-gen producer**: a generation worker that
authors tests, test data, corpora, enumerations, and audits from written
contracts, **without a compiler**, and publishes through the Drive
patch-series exchange for the fleet to land. This document is the
hand-off reference: when work matches this profile, label it
`spec-gen-producer` and link it under the programme epic so it can be
routed to the producer instead of consuming a compile-capable lane.

The exchange mechanics themselves live in
[`doc/living/patch-series-exchange.md`](living/patch-series-exchange.md);
this profile covers **which work fits the worker**, and why.

## Who this worker is

- An authoring seat (the Antigravity-side client) that produces patch
  series and documents into a shared Drive folder.
- It has **no GitHub write access**: it cannot open PRs, comment, or
  label. The fleet's integrator marks its claims, lands its series,
  and files anything it drafts.
- It has **no compiler and no test runner** in its environment. Its
  manifests state this honestly: `compiled_by_producer: false`. It
  authors from design docs, module docs, and specs — the written
  contract is its only oracle.
- It can run **many iterations at low cost**: enumerating hundreds of
  cases, entries, or claims is its comparative advantage.

## Hard limits

1. **Nothing it produces is verified until the fleet lands it.** A
   producer series is a proposal. Landing = replay on the stated base,
   merge-up, compile, run the declared tests on the exact head, merge
   only on green (see the exchange doc and the verification-states
   convention: producer-complete is not done).
2. **Its expectations can be wrong.** Authoring from prose, it
   sometimes misreads shipped semantics. The landing side corrects the
   _test_ to the documented production behaviour; production code is
   never bent to fit a producer expectation inside a landing.
3. **It cannot do feedback-loop work.** Anything whose correctness is
   only discoverable by compiling, running, profiling, or debugging is
   outside the profile (see poor fits).

## The shaping rule

> **Expected outputs must derive from a written contract the landing
> side can check mechanically.**

If a task's expected results can be written down from a spec, a module
doc, an error taxonomy, or an inventory — the producer can generate
against it, and the landing side can verify every row. If the expected
results exist only inside a running system, the task belongs to a
normal lane.

## Good fits

- **Conformance / matrix tests from a documented contract** — the
  #10192 admission programme: pipeline clauses × ingress paths, each
  cell a test whose expectations transcribe the pipeline's module docs.
- **Generated corpora and fixtures** — malformed-input corpora for a
  documented validation step; golden files; table-driven test data
  whose expected outputs the contract determines.
- **Spec-derived test tables for deterministic components** — encoding/
  decoding, canonicalization, policy evaluation: input → expected
  output, derivable by reading.
- **Enumerations and censuses** — ingress-path censuses, inventory
  completeness checks: derive the list from the code, diff it against
  the documented inventory, cite evidence per row.
- **Doc-versus-code drift audits** — extract behavioural claims from
  docs, verify each against the implementation, emit evidence-carrying
  drift lists for the fleet to act on.
- **Research / backlog triage at volume** — clustering, deduping, and
  drafting issue-ready packets from large inventories (e.g. #18437's
  ~365 un-issued entries); a fleet reviewer is the verification gate.

## Poor fits (excluded by design)

- Novel production logic, features, and refactors — correctness needs
  a compiler in the loop.
- Performance work — needs measurement, not generation.
- Debugging and failure diagnosis — needs a running system.
- Anything whose "contract" is unwritten or contested — the producer
  would be guessing, and its guesses land as load-bearing code.
- One-off small tasks — the exchange + landing overhead only pays off
  at generation volume.

## Evidence (2026-12-08, the #10192 admission programme)

The model was proven by the ID admission programme (#10192): ~700
generated series published through the Drive exchange and landed by the
fleet. A substance audit of 26 sampled landed series (fleet record:
`substance-audit-2026-12-08.md` in the drive-patches workspace) found:

- **14 substantive, 8 fitted-at-landing, 4 confirmatory matrix cells,
  0 vacuous** — the work addressed a real, tracked contract, including
  production adapters in the foundational generation.
- **One generated oracle caught a real production bug** (a panic on a
  corrupt outbox record), fixed on main by PR #20574 — the strongest
  evidence the generation is pointed at reality.
- Across the 70 wave-1/2 landings: **61% passed verification exactly as
  authored; 21% needed mechanical compile fixes only** (API drift —
  e.g. calling a method on a `Result`, a private field since exposed
  via an accessor); **17% needed an expectation correction**, from a
  small number of root causes replicated across paths (e.g. the
  empty-domain GatePolicy semantics — production documents that an
  empty admitting set admits every domain; three producer tests assumed
  the opposite).
- Net: **38% of test-only series needed some landing-side fix.** That
  is the cost side of the model, and the baseline the programme tracks:
  work handed to the producer should be worth ≥ that fix-up rate, and
  later audits should show the rate falling as root causes are fed back
  into the producer's instructions.

What made the 700-series programme landable despite the producer never
compiling: every series carried a manifest (base SHA, declared test
commands, honest `compiled_by_producer: false`), the contracts it
generated against were written down in the code's own module docs, and
the landing side verified mechanically on the exact head before merge.

## How to hand work off

1. Write the task so its expected outputs cite a written contract
   (spec section, module doc, taxonomy, inventory). No contract → not
   producer work yet; write the contract first, as a normal task.
2. Open the issue in this repo with scope, the contract it derives
   from, deliverable shape (Drive patch series per the exchange
   contract, or a doc/packet series), and acceptance criteria the
   landing side can check mechanically.
3. Label it `spec-gen-producer` and link it under the programme epic
   ("Spec-gen producer programme — work fitted to a no-compile,
   high-iteration worker").
4. The integrator claims it for the producer (it cannot claim for
   itself); the producer publishes series to Drive; landing lanes
   verify and merge, recording per-series outcomes in the series'
   `LANDING.md` — including every expectation correction and its
   reason, which is how the oracle-correction rate stays measured.

## Empirical Evidence Update (2026-12-08–18, 228-series landing wave)

A second large landing wave (PRs `#27608`, `#27610`–`#27618`, `228` Drive
series landed on `main`) measured producer reliability across multiple
work shapes compared against the `#10192` baseline (`61%` verbatim, `21%`
compile fixes, `17%` expectation fixes):

| Workstream / cohort                         | Outcome                                             | Verbatim pass     | Fixes / attrition                                                                                                                           | Landing evidence                            |
| ------------------------------------------- | --------------------------------------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| `#20793` Spec-derived test tables (`b1–b2`) | **10/10** landed (`29/29` tests pass)               | **60%** (`6/10`)  | `30%` trivial 1-line `HashProfile` arg; **10%** oracle refinement                                                                           | PR `#27614` (beating `17%` oracle baseline) |
| `#20789` Malformed-input codec corpora      | **6/6** remaining landed (`16/16` pass)             | **67%** (`4/6`)   | `33%` single root cause (`Unsupported` vs `Malformed`)                                                                                      | PR `#27616`                                 |
| `#20792` ID docs-vs-code drift audits       | **30/32** unmerged landed (`14` prior on `main`)    | **94%** (`30/32`) | `2` `b7` folders blocked by Google Docs MIME corruption                                                                                     | PR `#27613`, `#27639`, `#27640`             |
| `#20788` & `#20791` Triage / Ingress census | **100%** consolidated on `main`                     | —                 | Resolved via `#21877` (`50/50`) and `#22443`                                                                                                | Closed / consolidated                       |
| `b93`/`b94` Dec 9 Rust contract test suites | **37/58** unmerged landed (`10` prior on `main`)    | —                 | `21` deferred after ~9 days of API drift (`4` hit Rust 2024 `gen` keyword)                                                                  | PRs `#27617`, `#27618`, `#27640`            |
| `#21513` Open-ended research supplements    | `144` (`b306–b341` + `b174-v2`) landed across 3 PRs | —                 | Exhausted ID Phase 1 scope around ~b300; drifted into CLI manpages & duplicated `b74` in `b324` (`1,110` `b1–b305` left to curate)          | PRs `#27610`–`#27612`, `#27642`             |
| `id-18437-pass4-leases-lifecycle-wiring-v1` | **1/1** landed (`92` files, `5` commits)            | —                 | Producer compiled & verified (`compiled_by_producer: true`); required 14-conflict merge-up + BLAKE3 fixture regen (`shell-contract` rev 29) | PR `#27608`, `#27651`                       |

## Best-Fit Work Ranking (Evidence-Backed)

Route new `spec-gen-producer` work according to empirical signal-to-fix ratio:

- **Tier 1 — Highest Fit (Default Producer Queue)**:
  - **Bounded deterministic spec-derived test tables (`#20793`, `#27622`)**: pure codecs, canonical serialization, state-machine transition tables, capability truth tables, and schema boundary cases derived from explicit in-repo contracts.
  - **Bounded malformed-input corpora (`#20789`)**: parser/decoder rejection vectors mapped explicitly to shipped error enums.
  - **Bounded doc-vs-code drift audits (`#20792`, `#27623`)**: additive markdown reports generated against a **finite enumerated checklist** of chapters, CLI surfaces, or crates.
- **Tier 2 — Conditional Fit (Requires Strict Scope Caps)**:
  - **Bounded research supplements & packet triage (`#20788`)**: high throughput only when bounded to a fixed topic list (e.g., 10–30 papers/RFCs) with pre-publish URL/slug deduplication.
  - **Self-contained unit test suites (`b93/b94` style)**: fit only when landed within **48–72 hours** of generation; multi-crate suites left on Drive for >7 days suffer ~36% compile/API drift (`21/58` deferred).
- **Anti-Patterns (Explicitly Excluded)**:
  - **Unbounded open-ended research loops** without an enumerated checklist or termination rule (`#21513` ran 342 batches / 1,380 folders, drifting out of domain and duplicating landed work).
  - **Multi-crate architecture/feature series from stale bases** without a compile-capable daily rebase lane (`id-18437-pass4` succeeded only because it was compiled by the producer and manually reconciled across 14 conflicts; `id-issues-r12` overlaps later closed `#20627`/`#20628`, `#27641`).
  - **Multi-week unlanded test piles**: landing latency above ~72h turns cheap generated tests into expensive manual reconciliation work.

## Observed Failure Modes & Mandatory Guardrails

Tracked under Programme Hardening Epic `#27621` (linked from hub `#20785`):

1. **Mandatory finite scope & `FOCUS-EXHAUSTED` stop condition (`#27624`)**: Every focus issue and `claims/` note must enumerate its exact target checklist/cell budget up front and publish `FOCUS-EXHAUSTED.md` as soon as covered — never loop indefinitely.
2. **Pre-publish deduplication against `main` + `published/` (`#27625`)**: Normalize slugs and check primary source URLs against `doc/`, `doc/living/id-docs-drift-audit/`, `pkgs/id/tests/`, and Drive `published/` before claiming (preventing duplicates like `b324` vs `b74`).
3. **Binary MIME fidelity & atomic `MANIFEST.json` barrier (`#27626`)**: Upload `.patch` and `SHA256SUMS` strictly as `application/octet-stream` (never allow Google Docs conversion, which corrupted 2 `#20792 b7` series) and upload `MANIFEST.json` strictly last.
4. **Rust Edition 2024 static checks & shared error taxonomy (`#27626`)**: Reject reserved Edition 2024 keywords (`gen`, `try`) used as identifiers (`4/58` `b93/b94` failures) and document codebase-wide distinctions such as `Unsupported*` vs `Malformed*` (`admission_gate.rs`, `id_shape.rs`, repeated across `#20789` and `#20793`).
5. **Non-zero test execution guard in batched landing (`#27628`)**: Landing harnesses must assert `running N tests` with `N > 0` for every added test file before merge (catches accidental empty/truncated test targets immediately; see PRs `#27617`/`#27618`).
6. **Post-merge Drive archival & fast landing cadence (`#27627`)**: Move landed folders promptly to `published/landed/` (and superseded duplicates to `published/superseded/`), keeping the active `published/` backlog small.

Related programme epics:

- `#20785` — Core tracking hub (_epic of epics_)
- `#27621` — Programme hardening (shortcomings & guardrails)
- `#27622` — Bounded deterministic conformance test vectors (`id-caps`, Pass 4 wire codecs, `mcpx`, `fleet`)
- `#27623` — Bounded cross-repo contract, schema, and CLI drift audits

## Change log

- r1 (2026-12-08): Profile created from the #10192 admission-programme
  evidence (substance audit 2026-12-08): role, hard limits, shaping
  rule, good/poor fit classes, measured landing fix-up rates, and the
  hand-off procedure via the `spec-gen-producer` label and programme
  epic.
- r2 (2026-12-18): Added 2026-12-08–18 228-series landing-wave evidence
  (`#20789`, `#20792`, `#20793`, `#21513`, `b93/b94`, Pass 4), Tier-1/Tier-2
  vs anti-pattern rankings, observed failure modes & mandatory guardrails
  (`#27621`), and bounded expansion epics (`#27622`, `#27623`).
