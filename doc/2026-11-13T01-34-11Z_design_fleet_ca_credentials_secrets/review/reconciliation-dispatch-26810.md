# Independent scoped review — reconciliation dispatch-26810

2026-12-02. All reviewers were explicitly launched on `opencode-route/summit`,
read-only in `/home/user/git/fleet/dispatch-code-26810`; no second writers/worktrees.

## Acceptance and plan review

Reviewer `ses_e5dc993141affetXp4HrbjWZ9Z` first required:

1. Complete permitted run/guard/new-create/no-op transition paths.
2. Do not retry a negative lookup if acceptance may be late or visibility lagged;
   require provider dedup/uniqueness or definitive finality + authoritative absence.
3. Give foundation explicit dependency-manifest/lockfile ownership before parallelism.
4. Permit genuine null pre-plan digest only for observational events, never effects.
5. Replace self-fulfilling experiment sections with a finite reducer, positive and
   negative independent expectations, and actual generated item commits.

All addressed. Final return: **“Agreed—no remaining concrete must-fixes in the
reviewed scope.”** Independently checked T38, step-8 new additions, T01–38 references,
85 IDs, added schema effect kinds; ran model `--check` → 864/256/24/198/85 and plan
checker → 11 steps / 6 waves. Full anchored restore fails closed; unanchored replay
only reports limited consistency/rollback unproven. This is NOT expert approval of
global traceability, provider behavior, implementation or production readiness.

## Cold handoff read

`ses_e5dc98d0053ffeEixZbazRAmyT`: eleven drafts each implementable, **no blocking
handoff questions**. Incorporated advisory refinements (event interface owner,
partial-history authorization refusal, injected fixture backup gate avoiding a
reverse dependency, limited/anchored mode wording, per-PR red→green receipts).
Native parent/dependency and live broker readback are subsequent publication gates,
not claimed by that content review.

## Local digest witnesses before numeric publication additions

| File | SHA-256 |
|---|---|
| `designs/reconciliation-acceptance-2026-12-02.md` | `33ec725dfaded2e776ce939ef1ed41152b99c889bad5f56ee3e3d9f1c4ad9ff1` |
| `designs/reconciliation-event-v1.schema.json` | `53177c4d6d9b5a7eaa77ef45ef2fae6f055b5f1100cc650ed5e1b18d8acdcdd7` |
| `experiments/reconciliation_contract.py` | `9fae9b7e2dce22e11170f63b55d169471dca93ed0468b9cadcebb3b9815956f4` |
| `planning/plans/fleet-reconciliation-9159.md` | `abae0ca5cf767b71f35ccc6ef0654752ccaf8e5a88b83ead9fd7d09c97a1274b` |

## Parent scope audit and final strict-CLI correction

Parent's independent Summit reviewer `ses_e5dc983fd95ffe4OYeIFSuSOqw` found no
substantive design/plan contradiction, but reproduced undeclared argparse prefix
acceptance (`--ch`, `--chec`). Fixed with explicit `allow_abbrev=False`. Fresh
negative checks unknown flag, stray positional, `--check=yes`, `--ch`, `--chec`, and
missing `--check` all exit 2; intended `--check` still returns 864/256/24/198/85.
Current checker SHA-256 after that one-line correction:
`b2c195f398a83236779e1026039e672079db8b549367e9f869bc822d3c70565b`.
The earlier checker digest above remains the pre-correction review witness, not a
claim that its parser was strict enough. Parent's targeted final auditor then
returned **agreed/no remaining must-fixes**, independently verifying abbreviated/
unknown flags fail before artifact-resolution/read/model calls. Parent independently
read back all native children/edges and exact live broker coverage; no outstanding
review comment or hidden owner-answer gate remains for this scoped deliverable.

The plan later gains only numeric publication/progress receipts. Reviewed original
`designs/reconciliation.md`, `designs/secrets.md` and old global mappings/rulings are
unchanged. See `evidence/dispatch-26810.md` for exact verification limits and external
receipts. No owner-answer gate, vault operation, production action or whole-program
completion claim was introduced.
