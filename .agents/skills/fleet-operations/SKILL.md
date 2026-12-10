---
name: fleet-operations
description: Use when operating or documenting the Fleet CLI, selecting where a command should run, dispatching builds/tests to Fleet GitHub Actions or Blacksmith, targeting laptop or Codespaces, tracking runs, reusing follow-up artifacts and caches, or adding Fleet command surfaces.
---

# Fleet operations

## Read the repo's command contracts

- Read `pkgs/fleet/docs/verbs.md` for the complete shipped CLI inventory, including nested queue and agent groups.
- Read `pkgs/fleet/doc/agents/remote-build-and-test.md` before submitting or following up on a build, test, or runner command.
- Read the relevant domain source and run `fleet --help`, `fleet capabilities`, and the exact leaf `--help` when flags, outputs, or availability are uncertain. Help inventory can be broader than the capabilities compiled into the current binary.
- Keep the registry help inventory, command reference, and any changed workflow/runbook examples in sync in the same change.

## Choose an execution location

- Run `fleet shell targets` first when laptop, Codespaces, or local placement matters. It reports reachability and the automatic choice.
- Use `fleet shell --target TARGET --cwd DIR -- COMMAND...` to pin an interactive command. Use `--codespace NAME` to choose a specific Codespace.
- Use `fleet shell --build` for a heavy laptop build so it takes the laptop build lock. Use `--detach` only with `--target laptop`, then track it with `fleet laptop-agent poll JOB --wait N` and retrieve files with `fleet laptop-agent fetch REMOTE_PATH LOCAL_PATH`.
- Do not treat `fleet queue dispatch --surface laptop` as laptop execution; the current surface records a handoff. For arbitrary laptop commands use `fleet shell` or `fleet laptop-agent` when reachable.

## Submit remote builds and tests

- Use `fleet queue dispatch --repo OWNER/REPO --command 'COMMAND'` for a Fleet runner command. Target the repository to build; let Fleet choose the runner repository and surface.
- Inspect the default dry-run placement first. Add `--dispatch` to submit the work. Keep Linux and `--runner auto` unless the task requires another platform or runner.
- Prefer GitHub Actions placement; allow automatic placement to use eligible Blacksmith capacity as fallback. Do not pin Blacksmith unless the work specifically needs it. Request macOS only when the command needs macOS.
- Use `--container IMAGE` only for a required build environment. Add `--actions-cache KEY:PATH` and restore-key prefixes for reusable dependencies. Put follow-up files in `target/fleet-output/`; the workflow publishes and restores the `fleet-output` artifact. Use `--push-nix-cache` when the build needs to publish Nix cache output.
- Do not wait for the target pull request or main CI: the Fleet command workflow is dispatched directly.

## Track and continue a run

- Preserve the returned local handle, run ID, runner repository, portable ID, and run URL. Use the URL for logs and `fleet queue session status|result` for structured status.
- Prefer the portable `OWNER/REPO#RUN_ID` ID for handoffs across agents or workspaces; local `fp_...` handles need the originating session store.
- Wait for the previous run to finish before scheduling a dependent follow-up. Pass its handle or portable ID with `--followup`; automatic placement prefers the prior surface when eligible and falls back if it is busy, unavailable, or above its queue threshold.
- Keep build products needed by a follow-up under `target/fleet-output/`. The follow-up can download them while reusing the same repository's dependency cache. Cargo and Go caches use scoped keys plus broader restore prefixes so a new branch can restore a compatible default-branch cache.
- Report the run ID and run URL, terminal status, selected surface, and any artifact/cache handoff result. Do not report a submitted command as successful until its run reaches a successful terminal result.

<!-- atlas-search-section r1 -->

## Search Atlas before re-deriving

Atlas is the fleet's corpus of past sessions, notes, designs, reports and
issue comments. Search it when the answer is history; read the live source
when the answer is state.

- **Search first** when you are about to: decide something that may already be
  decided; write a design or a diagnosis; debug a failure that looks familiar;
  or rebuild context on an issue whose comments do not explain how it got
  here.
- **Read live instead** for: open/closed state, labels, claims, CI results, the
  queue, and file contents on `main`. Live reads always win over a search
  hit. A hit is evidence of what was said, not of what is true now.

**How**

- `fleet search 'QUERY' --k 5 --text`, then
  `fleet search get-chunk ID --neighbors 2 --text` for the full chunk and its
  source.
- Narrow with `--since YYYY-MM-DD`, `--project`, `--kind`, `--mode fts` (exact
  words, names, error strings) or `--mode vector` (paraphrase).
- `--max-sensitivity` is a request; the service clamps it to your seat's
  ceiling. Say which ceiling you searched under. A miss is not proof that
  nothing exists.
- `--realtime` when a result older than a few minutes would mislead you (you
  just landed the thing you are searching for). `--no-cache` when you suspect
  the cached answer itself. Neither is the default; most searches need
  neither.

**Disclosure: where the result is going decides what you may search**

- Anything you will paste onto GitHub (issues, PRs, comments, commit
  messages) is public. Search with `--context public-surface`; it returns only
  `shareable` results. Never paste, quote or paraphrase a result from a
  wider search onto a public surface.
- Working notes that stay inside the fleet use the default context
  (`fleet-internal`).

**Provenance**

- Each search is recorded with its parameters, context and tool versions; you
  do nothing for that. When a search result drives a decision, put the
  `query_id` from the output in your issue note next to the decision.

**Atlas or /ask**

- Atlas: "what did we decide / try / find before?"
- `/ask` on the PM aggregator: "what is the state of X right now?" from
  registered operational sources, each answer cited and dated.
- GitHub and the queue directly: anything you are about to act on.

<!-- /atlas-search-section -->

## Extend the Fleet surface

When adding a command, runner, container, or build target, inspect `pkgs/fleet/fleet-surfaces.json`, the workflow that implements the selected surface, and the registry adapters before changing placement. Keep Linux/macOS eligibility, owner/repository balance, capacity limits, artifact transfer, cache restore/save behavior, and failure fallback explicit. Update the registry help inventory, this CLI reference, the relevant runbook, and the skill only where the reusable procedure changes.
