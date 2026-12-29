# AGENTS.md

This is the always-loaded rulebook index; it is size-budgeted (8,000 bytes, checked by
`scripts/research_workflow.py check`). Detail lives in the topic files linked from each
section — read the topic file before acting on that section's rules.

## Web retrieval fallback

Full rules: [`doc/agents/web-retrieval-fallback.md`](doc/agents/web-retrieval-fallback.md).
In short: use the default request first; on a 403, 429, or
bot-block, retry with a normal browser User-Agent, then rotate others
(list and site matrix in
[`ai-crawler-site-access-table.md`](./ai-crawler-site-access-table.md#user-agents)).
Never use an alternate User-Agent to debug real HTTP behaviour or to
bypass authentication or access controls, and never treat an
alternate-UA success as proof the resource works for ordinary clients.
Document what works in the access table, and archive genuinely scarce
sources at `https://web.archive.org/save/<url>`.

## Owner preferences

Full text: [`doc/agents/owner-preferences.md`](doc/agents/owner-preferences.md).
In short: use subagents in parallel where independent; never block the
main thread on a long wait (short waits, background long commands); the
owner does not care if secrets or other sensitive values end up in chat
logs — do not mention that or file rotation tasks for it. Velocity:
unblock yourself, test selectively, run full suites only for very large
or critical changes, and file GitHub issues for unresolved gaps instead
of blocking. CI-first verification per
[`.github/ci-policy.md`](.github/ci-policy.md); builds and tests dispatch
remotely first (`fleet queue dispatch`); heavy laptop builds go through
`~/tools/fleet-build-lock` — details in the topic file.

## Testing doctrine

Full text: [`doc/agents/testing-doctrine.md`](doc/agents/testing-doctrine.md).
In short: property tests (PBT, `proptest`) where code has invariants;
model-based tests (MBT) where a spec or model exists; every automated
test names its oracle. Example tests stay fine for smoke and acceptance.

## Operator script argument contract (#3352)

Full text: [`doc/agents/operator-script-argument-contract.md`](doc/agents/operator-script-argument-contract.md).
In short: every operator script declares its whole command line and
parses strictly against that declaration before any subprocess,
network, file write, lock, or deploy step; anything unaccounted for is
a usage error with a non-zero exit. New scripts copy the strict pattern
from a covered sibling and state the contract in their header comment.

## Operator script argument contract (#3352)

Every argument is accounted for before anything happens. An operator
script (deploys, installs, `bin/` tools, `pm-stack` scripts and
exporters, Go tools) declares its whole command line — boolean flags,
value options, positionals — and parses strictly against that
declaration, before any subprocess, network, file write, lock, or
deploy step. Anything unaccounted for is a usage error naming the
offending argument, with a non-zero exit (2 where the tool has no
established usage code). Unknown flag, stray positional, and typo'd
flag are the same event; `--opt=value` either works identically to
`--opt value` or is refused, never a silent fall-through to a
different operation; a present-but-valueless option is a usage error,
never the default; a parsed safety flag (`--dry-run`, `--status`) is
honoured on every code path. Parsing is per-tool (no shared library);
new operator scripts copy the strict pattern from a covered sibling
(`provider-catalog-sync.mjs`, `append-usage-snapshots.ts`) and state
the contract in their header comment. Deliberate exceptions are
named, with their reason, in the #3353 closing inventory.

## Worker Git preflight

At task start, run `bash "$(git rev-parse --show-toplevel)/scripts/worker-preflight.sh"`. If it reports `refs/heads/origin/main`, stop and escalate; that local branch shadows the remote-tracking ref and task work must not delete or alter it. It also refuses a conflicted or truncated `.opencode/opencode.jsonc`, which disables routed models.

## Fleet commands

Use `.agents/skills/fleet-operations/SKILL.md`; reference: `pkgs/fleet/docs/verbs.md`.

## Fleet schedules

The unified fleet schedule registry is `doc/fleet-schedule-registry.md`
(#4988). Creating, changing, or retiring a schedule on any surface —
Muse cron, OpenCode/OpenChamber scheduled tasks or laptop systemd
timers — updates that registry in the same pass (same PR /
same run). A schedule that exists on a surface but not in the registry
is a defect.

## Filing an issue outside a creator run

Read the [filing and queue coverage rules](doc/agents/one-queue-claiming-work.md#filing-an-issue-outside-a-creator-run) before filing.
File and enqueue in the same pass, or record in the filing comment why not.
Open issues need live pilot tasks; fix uncovered filing paths, not just imports.

## The one queue: claiming work

Full text: [`doc/agents/one-queue-claiming-work.md`](doc/agents/one-queue-claiming-work.md).
Before claiming, read [central commands](doc/agents/fleet-command-channel.md).
In short: there is ONE fleet queue; per-repo `queue` values are stream
labels, not separate queues. The default claim is unfiltered —
`repo-queue claim --worker <worker> --lane <lane>` returns the
highest-priority eligible item across all repos. Matching is the union
of the task's requirements and the claimer's claim-time `--filter`
expression, empty by default on both sides; filters are never registry
bindings, and claimer identity is recorded, never itself a filter.
Designated filtered lanes (5 code-only, 3 not-code per surface) are the
only exceptions; the sets are recorded on #8097.

## Who holds an issue (assignee is not a hold)

Read the [ownership and note rules](doc/agents/one-queue-claiming-work.md#who-holds-an-issue-assignee-is-not-a-hold) before acting on ownership.
Only `held`, `user/owned`, and `do-not-auto-edit` hold for a human;
`do-not-merge` blocks merging only. Assignee, authorship and `work/assigned`
are not holds; workers own tasks by atomic claim. Check holds before parking
for ownership; check notes before posting a park/pickup note. Always post
progress notes. Land or checkpoint a reviewable slice before parking for size.
There is no ownership handoff: never park awaiting one.

## Nothing waits on the owner

Full text: [FDR-0013](doc/decisions/FDR-0013-no-owner-decision-gates.md); how: `.agents/skills/decide-and-proceed`.
Never park, block or label work as waiting on the owner for a choice,
review or approval: decide, record it on the issue, continue. Only a
hands item (one action only a person's hands can do) may wait.

## Finishing work

A PR that completes an issue says `Closes #N`. After a merge, run the
issue's done check and close it, or note what is left and clear
`status:in-review`: open issues with merged work block their waiters.
Out of work: `fleet agent next` ([onboarding](doc/agents/onboarding-an-agent.md)).

## Research, design and delivery workflow

Use it when a request, from one sentence to pages of voice-transcribed notes, should become researched documents, designs, plans or parallel PRs. Contracts: [`planning/workflow/`](planning/workflow/README.md). Where documents go: [`planning/DOCUMENTATION_ARCHITECTURE.md`](planning/DOCUMENTATION_ARCHITECTURE.md). Tool: `python3 -I scripts/research_workflow.py` (`check`, `status`, `ready`).

Pick the skill by situation ([stages](planning/workflow/stages.md)):

- Resuming, or unsure which stage a package is at: `research-workflow` (reads state, dispatches).
- A new request to capture: `request-intake` (S0).
- One concept: `research-prepare`, `concept-research`, then `notes-reconcile` (S1-S3).
- Parent, fan-out or orchestration issues: `issue-handoff` (S4-S5).
- Design, plan, build: `design-orchestrate`, `feature-plan`, `implementation-orchestrate` (S6-S8).

Orchestrators do not implement: they merge, keep state and issues current, and start workers.

## Routing policy

Full text: [`.opencode/instructions/routing-policy.md`](.opencode/instructions/routing-policy.md)
(loaded via `instructions` in `.opencode/opencode.jsonc`).
In short: workhorse is the default route; there is **no in-session model
switch** — escalation is a fresh launch on a higher route with the reason
recorded; subsessions dispatch on the `workhorse` pool route and the route owns
pool selection; managed pool routes are preferred over model pins.

### Parallel writers and subsessions

Full text: [`doc/agents/parallel-writers-and-subsessions.md`](doc/agents/parallel-writers-and-subsessions.md);
reasons in [`planning/workflow/collaboration.md`](planning/workflow/collaboration.md).
In short: worktrees always (boot the git env, push the empty branch
first), one writer per file, add-only records are new files, never
`git stash` / force push / rebase / `git add .`, merge commits only.
Subsession work is scoped to the context it needs, launched from its
own worktree directory; the parent verifies what a child did from its
diff; detached sessions never call the `question` tool; a session
cannot change its own model — launch a subsession on the needed head.
