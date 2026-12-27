---
created: 2026-12-08
last-modified: 2026-12-08
revision: 1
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

## Change log

- r1 (2026-12-08): Profile created from the #10192 admission-programme
  evidence (substance audit 2026-12-08): role, hard limits, shaping
  rule, good/poor fit classes, measured landing fix-up rates, and the
  hand-off procedure via the `spec-gen-producer` label and programme
  epic.
