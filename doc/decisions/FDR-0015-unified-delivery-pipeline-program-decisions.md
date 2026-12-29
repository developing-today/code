# FDR-0015 — Unified delivery pipeline: program decisions D1–D7

- **Date:** 2026-12-19
- **Status:** accepted (D1–D7 each carry their own status below; D2 has a pending spec amendment)
- **Owner:** Fleet delivery program ([#25896](https://github.com/developing-today/code/issues/25896))
- **Decision maker:** the Teamwork orchestrator for the 2026-12-19 delivery-pipeline request, deciding under [FDR-0013](FDR-0013-no-owner-decision-gates.md) (agents decide and record; nothing waits on the owner). The authority is the request's text (quoted per decision below), not a ruling by a person on these specific choices.
- **Scope:** how the automatic main-to-deploy path tags and records releases, when it wakes, where evidence lives, which Fleet binary it runs, what is out of scope, and how the two-secret bootstrap proof is provisioned.
- **Supersedes:** none. It narrows [`.github/ci-policy.md`](../../.github/ci-policy.md) (adds one deploy push venue) and amends one clause of the version-algebra spec (D2) — both stated below, neither done silently.
- **Superseded by:** none
- **Related records:** [FDR-0013](FDR-0013-no-owner-decision-gates.md); the design of record's own rulings C1–C12 ([design.md §5](../2026-12-15T08-58-05Z_design_unified-deploy-pmid/design.md)).
- **Implementation:** milestones M1–M5 and M7 of the program (unit registry and planner, version/tag/release engine, delivery workflow, Fleet bootstrap, migration waves, docs). Each decision names its owner milestone.

## Context and problem

The 2026-12-19 request asks for one automatic delivery path for `main`: batched, affected-unit-only, per-unit promotion, SemVer tags as the record, a reusable workflow and a two-secret bootstrap. The design of record
([`design.md`](../2026-12-15T08-58-05Z_design_unified-deploy-pmid/design.md)) and the version-algebra spec
([`spec.md`](../2026-12-15T12-07-22Z_design_version-algebra/spec.md), 29 oracles) settle the tag grammar, bump algebra, attestation and concurrency. A survey of the repo then listed ten open questions where the spec's assumptions (a deploy is one whole-run transaction, the gate is green for the exact commit, version files live in the deploy commit) do not map one-to-one onto per-unit promotion from a batch. Q1–Q4 and Q8–Q10 are answered here; Q5 (what the Fleet GitHub App can do) is verified in M0(b), and Q6 (environments/channels) and Q7 (laptop as deploy target) stay open (see Open questions).

## Source links

- Request: Original request of 2026-12-19, paragraphs 1–4 (quoted per decision). Epic [#25896](https://github.com/developing-today/code/issues/25896); version spec [#25899](https://github.com/developing-today/code/issues/25899) (closed); oracle implementation [#25900](https://github.com/developing-today/code/issues/25900).
- Design of record: [`design.md`](../2026-12-15T08-58-05Z_design_unified-deploy-pmid/design.md) §4, §5 (C1–C12), §6; [`spec.md`](../2026-12-15T12-07-22Z_design_version-algebra/spec.md) §5–§6, §9–§11.
- Policy touched: [`.github/ci-policy.md`](../../.github/ci-policy.md) (nightly-CI ruling 2026-11-16, trigger contract, release gate #1782) and [`../fleet-schedule-registry.md`](../fleet-schedule-registry.md) (any optional D3 scheduled fallback workflow added under `.github/workflows/` must be registered on Surface 4 in the same pass).
- Evidence: the program's survey of the repo, workflows and deploy inventory (team state, not committed), open questions Q1–Q10.
- PR: the PR that lands this record.

## Options considered

Per decision below; each lists the alternatives and why they lost.

## Decisions

### D1 — One repo tag per batch promotion transaction (answers Q1)

**Question.** The spec treats "deploy" as one run that mints one repo tag plus a tag per changed unit. A batch promotes units independently, so is the repo tag per unit, per batch, or per passing set?

**Decision.** One repo tag `repo/vX.Y.Z` per batch **promotion transaction**, covering only the units that passed in it. Its annotation lists the unit tags it minted (`<unit>/vX.Y.Z`). All tags of one transaction point at the **same immutable batch SHA**. A unit that failed or was skipped is carried forward and tags later, in a later transaction at a later batch SHA, with its own repo tag.

**Rationale.** Request ¶2 ("Keep repo and per-unit tags tied to the same source commit for a release"; "A failure blocks that unit … not unrelated passing units"). It reuses the spec unchanged: a transaction is a deploy, so R-BUMP-6 (same commit), R-CON-1/R-CON-2 (tag push is the atomic commit point; repo bumps serialize) and design C1 (repo tag on every deploy, annotated with unit tags) apply as written. The deploy kind is derived, not declared (R-KIND-1): a transaction whose target set is a strict subset of enrolled units is `standard` (repo patch bump); only a transaction covering every enrolled unit is `full` (minor).

**Alternatives considered.**
(a) A repo tag per unit: floods the repo line and breaks "one tag = what was tested together", contradicting C1's annotation model. (b) One repo tag for the whole batch including failed units: the tag would claim a tested set that did not pass, which is the claim the attestation exists to keep honest (design C3). (c) No repo tag for partial batches: contradicts spec §11.2 ("no deploy so small that the repo record does not move").

**Status.** accepted. Owner: M2 (tag engine), M3 (transaction boundary).

### D2 — Tag the immutable verified batch SHA; mirror version files in a post-promotion record commit (answers Q2)

**Question.** Spec R-BUMP-7 says the deploy commit contains each changed unit's version file at the new clean version. But a per-unit version is only known at promotion, after the batch SHA was built and tested; editing a file then would deploy a different, unverified commit.

**Decision.** Tags point at the immutable, verified batch SHA. Version files (e.g. `Cargo.toml` `version`, `pkgs/mcpx/VERSION`, `release.properties`) are mirrored by a **record commit** made after promotion, pushed with the GitHub App token and race-safe in the way `record-worker-deploy.sh` is, with a mirror-equality check (version file equals the tagged version). The record commit is never the deployed SHA: no unverified post-hoc commit is ever what runs.

**Rationale.** Request ¶2 ("Resolve one immutable main SHA per batch"; "Reuse a verified artifact for the exact inputs rather than rebuilding"; "If a unit wasn't built/tested … don't release it"). Rewriting a file and tagging the result would be a new input that was never built or tested.

**Conflict with the spec, and what changes.** R-BUMP-7 and its oracle `version-file-mirrors-tag` ("at any clean tag's commit, the version file equals the tagged version") cannot hold at the tagged commit under D2. R-BUMP-7 already says "on any disagreement between a version file and the line's tags, the tag wins". D2 therefore **amends** the oracle: the mirror equality is asserted at the record commit (the first descendant of the tagged commit that carries the version file for that tag), and the spec reads the tag, not the file, as authoritative in between. The spec text change belongs to M2 and must land in the same body of work as the engine; until then this record is the stated deviation, and `spec.md` is not edited by this PR.

**Alternatives considered.**
(a) Pre-bump the version file in the batch commit (predict the next version): the bump kind and number depend on tags present at mint time (R-BUMP-5 exactly-next), so a prediction can be wrong, and the commit would be built before it is known to be right. (b) Tag the record commit instead: the tag would then name a commit that was never built or tested. (c) Drop version files: Cargo and Nix packaging read them; the request says "Git tags and version files are the record".

**Status.** accepted; spec amendment pending (M2).

### D3 — Event-driven wake-up with a tiny gate job; measured, with a no-build-runner fallback (answers Q3)

**Question.** How can a 15-minute coalescing window start a run without polling runners or running builds on every commit?

**Decision.** A `push: branches: [main]` event wakes a tiny **gate job** that does no build or test. It exits on no-op, non-deployable, or bot/record commits, and otherwise coalesces through a concurrency group and batch-window logic. An optional scheduled fallback is allowed only for missed events, and its no-change path exits in the gate job before any build runner is allocated. M3 must prototype and **measure** the design, reporting queue delay and build, test and deploy time separately.

**Rationale.** Request ¶1 ("event-driven, coalesced wakeup"; "Don't run build/test suites on every commit or start an Actions run every 15 minutes just to discover there is no work"; "a scheduled fallback … no-change path exit before allocating build runners"; "Report queue delay and build/test/deploy time separately").

**Ties to repo policy.** [`ci-policy.md`](../../.github/ci-policy.md) stopped CI on every push (2026-11-16) but states that deploys are not CI and keep their push trigger, restricted to exactly `branches: [main]`. D3 is a deploy venue of that kind, so it conforms; it still requires M3 to add the workflow to the policy's trigger contract and agreement registry in `check-ci-policy-agreement.sh` in the same PR. Tag-push triggers stay disabled: tags this path mints must not start tag-triggered release workflows, and [`release-gate.sh`](../../.github/scripts/release-gate.sh) (tag commit must be the current `main` head) belongs to those disabled workflows and must not be reused for overlapping batches, whose older SHAs are legitimately not the head. `main` has no required status checks, so promotion safety (ancestry guard, per-unit-and-environment concurrency) lives in the workflow, not in branch protection.

**Alternatives considered.**
(a) A cron every 15 minutes with a no-op exit: allowed by the request only as a fallback and explicitly discouraged as the primary mechanism. (b) An external debouncer (the `webhook-gateway` Worker calling `workflow_dispatch`): adds a deploy dependency whose Worker source the survey found outside this repo's tree; kept as an option if the gate's measured queue delay misses the window. (c) A run per push: rejected by the request.

**Status.** accepted; the measured result of the prototype may reopen it (see Revisit triggers). Owner: M3.

### D4 — Per-unit evidence and last-released inputs live in tags plus a committed ledger, never laptop-local (answers Q4)

**Question.** Where do each unit's evidence and its "last successfully released inputs" live? The existing `deploy.py` ledger is laptop-local.

**Decision.** Annotated tags carry the `release-attestation:v1` block (design §6.5, spec R-ATT-1), which M2 extends with the unit's input digest and evidence summary (R-ATT-1 does not yet carry either). A machine-readable **per-unit release ledger** is committed (a data file) or published as a release asset, mirroring the attestations; **tag wins on disagreement**, and disagreement is reported (spec §9). M2 specifies the schema and location. Nothing in the comparison path may read laptop-local state.

**Rationale.** Request ¶2 ("Compare each unit to its own last successfully released inputs, not just the previous commit"; "Record each unit's SHA, artifact identity, checks, outcome, and destination"). Runners are ephemeral, so the baseline must be re-derivable from git and GitHub alone.

**Alternatives considered.** Git notes (not fetched by default, easy to lose); a data branch (a second writable line to protect); the laptop ledger (violates the no-laptop-builds posture and is invisible to Actions).

**Status.** accepted; location and schema to be fixed by M2.

### D5 — Default Fleet is the latest verified Fleet release; fix fleet-static first (answers Q8)

**Question.** `fleet-static-release` has been red since 2026-12-12/16. Which binary is "latest verified": re-verify and promote the last good `fleet-static-835ae76`, or fix the build and publish a new one?

**Decision.** The default Fleet for the pipeline is the latest verified Fleet release artifact. The first action (M0a) is to fix the `fleet-static` build, re-run it remotely, publish a verified Fleet, and record its exact version and digest; the bootstrap pin follows. The new binary is built and published by the already verified bootstrap Fleet, so Fleet's first build never depends on an unpublished copy of itself.

**Rationale.** Request ¶3 ("Default to the latest verified Fleet release binary artifact, and record its exact version and digest"; "Use the already verified bootstrap Fleet binary to build, test, and publish a new Fleet binary"). Design C8 retires the `fleet-static-<sha7>` tag plus hand-moved pin in favor of `fleet/vX.Y.Z`.

**Facts versus inference.** The red run and the last good release (`835ae76`) are observed. The cause — `fleet-cert` tests needing `git` in the nix `checkTools` — is an inference; if the remote re-run shows another cause, M0a records it and this decision stands unchanged (only its fix differs).

**Alternatives considered.** Promote `835ae76` unchanged: it predates the program's fixes and leaves the red release workflow, which Fleet's self-publish needs, unrepaired.

**Status.** accepted. Owner: M0(a), then M4 for bootstrap modes.

### D6 — #25909–#25913 are out of scope unless they bypass the delivery path (answers Q10)

**Decision.** The feature-flag service ([#25909](https://github.com/developing-today/code/issues/25909)), PM and ID apps, R2-to-Drive, and the push-unification build ([#25913](https://github.com/developing-today/code/issues/25913)) are siblings under the epic [#25896](https://github.com/developing-today/code/issues/25896) and are not built by this program. An item in that range enters scope only if it is a deployment that bypasses the GitHub Actions/Fleet path, in which case it is filed and migrated as an ordinary unit.

**Rationale.** Request ¶4 limits scope to deployments: "File deduplicated, linked issues for every deployment that still bypasses this GitHub Actions/Fleet path". Feature work on those products does not change how code is delivered. **Alternative:** absorb them for completeness — rejected, it enlarges the program without serving a request requirement.

**Status.** accepted.

### D7 — Two-secret clean-room proof: build everything else, escalate once for the operator secrets (answers Q9)

**Decision.** The proof that a full deploy bootstraps from only a scoped Bitwarden credential and a 1Password credential needs both as repo secrets (`BWS_ACCESS_TOKEN`, `OP_SERVICE_ACCOUNT_TOKEN`); the survey found neither present. The program builds and tests everything else first. If the secrets are still absent when the proof is due, the orchestrator makes **one** request to the sentinel agent for a credential card; it does not park, and secrets are never asked for in chat or committed. The GitHub App (id 5612056) credentials are obtained through Fleet, never as a third bootstrap secret.

**Rationale.** Request ¶3 ("bootstrappable from only two operator-provided repo secrets"; "obtain its credentials through Fleet … so they don't become mandatory additional bootstrap secrets"; "Prove the two-secret setup works from a clean environment"). [FDR-0013](FDR-0013-no-owner-decision-gates.md): only a hands item — one action only a person can do — may wait, and entering two secret values is exactly that, so it is recorded as one hands item while all other work continues.

**Alternatives considered.** Block the program until the secrets exist (forbidden by FDR-0013); substitute test credentials in the proof (would not prove the two-secret claim).

**Status.** accepted.

## Rationale and evidence

**Sourced facts:** the spec's R-BUMP-6/7, R-CON-1..3 and §11.2; design C1, C3, C8, §6.5; the policy sections quoted in D3; the request paragraphs quoted per decision.
**Inference:** the `fleet-static` cause (D5); that the gate job meets the 15-minute window (D3, to be measured, not assumed).

## Consequences

- Behavior changes: a batch yields one repo tag; version files land after the tag; the delivery workflow is a new deploy push venue; the Fleet default moves from a hand-moved pin to the latest verified release.
- Compatibility / migration: `spec.md` R-BUMP-7 and the `version-file-mirrors-tag` oracle need an amendment (D2); `ci-policy.md` and `check-ci-policy-agreement.sh` need a row for the delivery workflow (D3). Neither is edited here.
- New failure modes: a failed record commit leaves tag and version file briefly out of sync (tag wins, mismatch reported); a missed push event leaves queued work until the fallback or the next event.
- Tests required: oracles for tag-set atomicity, idempotent redeploy and mirror equality (M2); no-op-change-starts-no-heavy-run and overlapping-batch ordering proofs (M3/E2E); timing split reported per run.

## Revisit triggers

- D1: the spec's deploy-kind derivation (R-KIND-1) turns out to classify most batches as `full`, or tag volume makes the repo line unusable.
- D2: M2 finds a unit whose package build reads its own version file at build time, so the build would differ before and after the record commit.
- D3: measured queue delay of the gate design exceeds the 15-minute window on realistic traffic.
- D4: tag annotations plus the ledger cannot recompute a unit's last-released inputs after a gap (for example, a deleted release).
- D5: the remote fleet-static re-run fails for a reason other than the inferred one, or no run can be verified.
- D7: the operator secrets are provided (the escalation is then closed) or a hands item proves impossible to satisfy.

## Open questions

- **OQ-1 — Q5: what can the Fleet GitHub App do on this repo (contents, actions, releases)?** Default: assume push and release rights as observed with the installation token; M0(b) verifies and documents the exact boundary. Settled by: the M0(b) report.
- **OQ-2 — Q6: which environments/channels exist (`prerelease` versus `production`)?** Default: `main` produces prereleases promoted by `fleet release`, matching spec §6.2 and request ¶3's protected-main rule. Settled by: M3's workflow input contract.
- **OQ-3 — Q7: how do laptop-hosted units promote when builds must be remote?** Default: build and publish remotely; the laptop only pulls the verified artifact. Settled by: the M5 laptop migration wave.
