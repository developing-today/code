# Fleet CLI command reference

This reference covers the commands dispatched by the `fleet` multicall binary. It follows `fleet-registry` for top-level domains and the domain handlers for real verbs and nested groups. Update this file and the registry help inventory in the same change whenever the shipped command surface changes.

## Find the exact usage

```sh
fleet --help
fleet capabilities
fleet help queue
fleet queue --help
fleet queue dispatch --help
fleet queue dispatch --dispatch --help
```

Use `fleet <domain> --help` to see a domain inventory and a supported leaf's `--help` for its exact flags. The binary variants share the full help registry, but a command may be unavailable in a particular build or disabled by host config; check `fleet capabilities` before assuming it can run. Capability-unavailable commands exit 69.

Invocation is `fleet <domain> <verb> [args...]`. The executable aliases `repo-queue`, `queue-broker`, `secrets-broker`, `laptop-agent-broker`, `atlas-search`, and `laptop-agent` route to their Fleet domain surfaces.

## Built-in commands

| Command                | Purpose                                                                                                                                                                                                                                                                                                                                            |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet init`           | Start this host's configured Fleet roles when they are not already running.                                                                                                                                                                                                                                                                        |
| `fleet session bind`   | Validate and persist this worktree's session identity (`--session-id ID` or `--session-id=ID`; `--force` replaces a dead binding in place). Resolution: the explicit id, then `$FLEET_SESSION_ID`, then the OpenCode environment, then the `.fleet-session-id` marker at the worktree root — a marker is used only when the named session is live. |
| `fleet version`        | Print the build, derived version, source revision, and enabled capabilities. `--version` and `-V` are supported.                                                                                                                                                                                                                                   |
| `fleet pre-release`    | Mint `-dev.N+meta` prerelease tags only (spec §7.2); never mints clean tags or marks a release latest.                                                                                                                                                                                                                                             |
| `fleet release`        | Validate evidence and atomically mint annotated unit+repo tags plus `refs/fleet/ledger` (`attempt`, `records`, `audit` subcommands; `--dry-run`, `--from`, `--format json`).                                                                                                                                                                       |
| `fleet build`          | Compute the local derived build version (R-PRE-5) and enforce the dirty-tree gate (exit 3 unless `--dirty` or `--commit`). Does not compile locally.                                                                                                                                                                                               |
| `fleet capabilities`   | Print the full registry and this binary's effective capability set as JSON.                                                                                                                                                                                                                                                                        |
| `fleet help [DOMAIN]`  | Print all-domain help or the registry entry for one domain.                                                                                                                                                                                                                                                                                        |
| `fleet git-credential` | Git credential helper over the gh token rotation: answers git's credential queries for github.com, skipping credentials that cannot see the target repo (code#16577).                                                                                                                                                                              |

## `queue` — work queue and remote execution

Client for the repo-queue broker. It supports direct broker transport and the configured proxy path; broker unavailability is an execution error, not a successful empty result.

| Verb                  | Purpose                                                                                                                                                                                                                                                                                 |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `validate`            | Validate a queue packet without enqueueing it.                                                                                                                                                                                                                                          |
| `enqueue`             | Submit a packet to the queue.                                                                                                                                                                                                                                                           |
| `list`                | List queue items using the requested filters.                                                                                                                                                                                                                                           |
| `show`                | Read the full record for one item.                                                                                                                                                                                                                                                      |
| `meta`                | Get, set, unset, or list a task's metadata keys (merge-patch semantics; values are JSON).                                                                                                                                                                                               |
| `claim`               | Atomically claim the highest-priority eligible item for a worker and lane; also the by-id, by-ids batch (`--tasks`/`--take-over`), and manual-override (`--manual-override`) forms (#9178 §§2–3).                                                                                       |
| `release`             | Release a held claim; requires a reason. A release whose claim consumed the last attempt fails the item at the cap (reason in `last_error`) instead of returning it to queued unclaimable.                                                                                              |
| `lane`                | Inspect lane state or change a lane's state.                                                                                                                                                                                                                                            |
| `bind`                | Bind an item to its task/session reference.                                                                                                                                                                                                                                             |
| `heartbeat`           | Extend the current claim lease.                                                                                                                                                                                                                                                         |
| `checkpoint`          | Save progress and the next action for a claimed item.                                                                                                                                                                                                                                   |
| `reprioritize`        | Change a task's priority (a number, or a category name the validator maps to one); the reason is recorded with the change.                                                                                                                                                              |
| `resume-update`       | Set or clear a live task's resume-session hint (`resume_session_id`); terminal tasks are refused.                                                                                                                                                                                       |
| `manual-only-update`  | Set or clear a live task's manual-only flag: automatic pick paths skip it; it can still be claimed by id. Terminal tasks are refused.                                                                                                                                                   |
| `park`                | Park an item until a delay or wake. Waiting on a person requires a hands item and a concrete action.                                                                                                                                                                                    |
| `wake`                | Return a parked item to eligibility.                                                                                                                                                                                                                                                    |
| `block`               | Block an item with a reason class. Human waits follow the same hands-item rule as `park`.                                                                                                                                                                                               |
| `unblock`             | Clear an item's block.                                                                                                                                                                                                                                                                  |
| `link`                | Add, remove, or list normalized issue, pull-request, and task relationships.                                                                                                                                                                                                            |
| `note`                | Add, list, edit, or remove a task's notes — an append-only, authored stream.                                                                                                                                                                                                            |
| `dep-recheck`         | Re-evaluate recorded dependency edges.                                                                                                                                                                                                                                                  |
| `quarantine-recheck`  | Re-evaluate quarantined items.                                                                                                                                                                                                                                                          |
| `time-recheck`        | Re-evaluate items blocked until a time; requeue the ones whose time has passed (#14212).                                                                                                                                                                                                |
| `repair`              | Repair a quarantined item's malformed packet in place (dedupe stamp re-derived live; `--dry-run` reports only).                                                                                                                                                                         |
| `resolution-backfill` | Run the idempotent, evidence-only Q2 terminal-resolution backfill and print its census.                                                                                                                                                                                                 |
| `cancel`              | Cancel an item.                                                                                                                                                                                                                                                                         |
| `revive`              | Reopen a failed or cancelled item.                                                                                                                                                                                                                                                      |
| `fail`                | Mark a claimed item failed with a reason class.                                                                                                                                                                                                                                         |
| `complete`            | Complete a claimed item with a structured result.                                                                                                                                                                                                                                       |
| `verify-disposition`  | Verify a recorded disposition.                                                                                                                                                                                                                                                          |
| `timeline`            | Print one item's event timeline.                                                                                                                                                                                                                                                        |
| `history`             | Alias for the item event timeline.                                                                                                                                                                                                                                                      |
| `staleness`           | List stale tasks (no status transition inside the threshold) and claims near their lease cap. JSON includes `mode_line`: `normal/cloud` when served, `db-degraded/unavailable` with a nonzero exit on failure (no replica or GitHub fallback).                                          |
| `lane-share`          | Daily lane-share measurement (#1657): tally the broker's terminal-task lane rows into the lane-share.json document — per-day/per-queue counts, rolling 7-day executed share, and below-floor alert dates with a miss breakdown.                                                         |
| `needs-user`          | List blocked and parked tasks carrying a question for the user (the stewardship needs-user read).                                                                                                                                                                                       |
| `models`              | Show model catalog and pool information.                                                                                                                                                                                                                                                |
| `health`              | Show broker health and queue counts.                                                                                                                                                                                                                                                    |
| `signal`              | Send a signal to a worker or item.                                                                                                                                                                                                                                                      |
| `fallback`            | Use the GitHub-issue fallback claim workflow; see the nested commands below.                                                                                                                                                                                                            |
| `dispatch`            | Plan or submit one remote command on an eligible Fleet runner. Dry-run by default; details and caching rules are in the [remote build and test runbook](../doc/agents/remote-build-and-test.md).                                                                                        |
| `session`             | Inspect, list, or retrieve results for remote dispatch sessions.                                                                                                                                                                                                                        |
| `surfaces`            | Print the placement surface registry as JSON; accepts `--registry PATH` for another registry file.                                                                                                                                                                                      |
| `placement-load`      | Print the placement coordinator's true load view (broker `/placement-load`): per owner, GitHub running/queued counts, active claims, occupancy vs cap, and the sweep read's time/source; `--json` prints the broker answer verbatim. Read-only; a down or disabled coordinator exits 3. |
| `outbox`              | Inspect and drain the creation outbox.                                                                                                                                                                                                                                                  |
| `stack`               | Record and operate on dependent pull-request stacks.                                                                                                                                                                                                                                    |

### `queue fallback`

| Subcommand  | Purpose                                                                             |
| ----------- | ----------------------------------------------------------------------------------- |
| `scan`      | Scan fallback repositories for live or stale claim markers.                         |
| `status`    | Show the folded claim state for one repository issue.                               |
| `claim`     | Claim a fallback issue using a worker marker.                                       |
| `heartbeat` | Refresh the claim with a progress marker.                                           |
| `release`   | Release a claim; `done` keeps its terminal state and `free` returns it to the pool. |

### `queue dispatch`

`fleet queue dispatch --repo OWNER/REPO --command COMMAND` plans a remote run. The default is a dry run; add `--dispatch` to submit. Automatic placement uses eligible GitHub Actions capacity (Blacksmith was a budgeted fallback until its disable on 2026-12-28; it is no longer selectable). Linux is the default. Request macOS only when required. `--surface ID` pins a registered surface; `--followup HANDLE_OR_OWNER/REPO#RUN_ID` links a previous run for host affinity and artifact reuse. `--laptop-tiers t1,t2,t3` names which laptop tiers the `fleet-command` job provisions by name inside the runner; it carries tier names only and is eligible only on surfaces that declare `laptop_tiers_input`. Container and Actions-cache flags are available; use the runbook for complete examples, outputs, supported runner behavior, and fallback details.

### `queue session`

| Subcommand                           | Purpose                                                                                                |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| `inspect HANDLE [--json]`            | Read stored session and coordinator claim-status response/errors without refresh, dispatch, or writes. |
| `status HANDLE_OR_OWNER/REPO#RUN_ID` | Refresh and show run state and URL.                                                                    |
| `result HANDLE_OR_OWNER/REPO#RUN_ID` | Show the run result and whether it is terminal.                                                        |
| `list`                               | List locally recorded sessions; `--mine` filters to the current submitter.                             |

`inspect` reads a stored handle (local or backend mirror, newest `updated_at` wins) and returns JSON with `session`, raw `coordinator` response, and nullable `local_read_error`, `session_read_error` (mirror), and `coordinator_read_error`. Missing sessions and absent claim handles produce null data; read failures remain named even when another source succeeds. It does not resolve portable run IDs through GitHub, refresh/expire sessions, dispatch granted claims, confirm/release/settle claims, or persist anything. `status`/`result` retain their refreshing behavior and can dispatch a newly granted queued job.

Use the portable `OWNER/REPO#RUN_ID` form with `status`/`result` or follow-up from another workspace with GitHub access. Stored `fp_...` handles use the local session store and backend mirror.

### `queue outbox`

| Subcommand | Purpose                                                        |
| ---------- | -------------------------------------------------------------- |
| `enqueue`  | Add a creation request with its payload and deduplication key. |
| `list`     | List requests, optionally filtered by repository or state.     |
| `metrics`  | Show outbox metrics.                                           |
| `claim`    | Claim the next outbox request for a drainer.                   |
| `resolve`  | Record the outcome of a claimed request.                       |
| `drain`    | Process pending creation requests.                             |

### `queue stack`

| Subcommand   | Purpose                                                                                                                                     |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `record`     | Record one branch's position and ownership in a stack.                                                                                      |
| `list`       | Read a stack and its recorded intents.                                                                                                      |
| `transition` | Change a stack intent's state. A conflicted state requires resolution detail.                                                               |
| `restack`    | Record the new base after a branch is restacked.                                                                                            |
| `replay`     | Execute the recorded stack walk, including Git operations and PR actions. Run with `--dry-run` to inspect the plan before allowing changes. |

## `serve` — daemon roles

`fleet serve ROLE` runs a daemon role in the foreground. Roles are `queue-broker`, `secrets-broker`, `search`, and `proxy`. Two or more distinct roles may be listed together in one invocation. Role availability depends on the binary's capabilities. The standalone aliases `queue-broker` and `secrets-broker` are also supported.

| Command                      | Purpose                                                             |
| ---------------------------- | ------------------------------------------------------------------- |
| `fleet serve queue-broker`   | Run the repo-queue broker.                                          |
| `fleet serve secrets-broker` | Run the Fleet secrets broker.                                       |
| `fleet serve search`         | Run the Atlas search service.                                       |
| `fleet serve proxy`          | Run the session proxy broker. `fleet proxy serve` is the same role. |

## `proxy` — session proxy

| Verb      | Purpose                                                                                                                                                                                                                                                                                                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `serve`   | Run the proxy broker in the foreground.                                                                                                                                                                                                                                                                                                                      |
| `connect` | Connect to the proxy, ensure a broker answers, synchronize PATH shims, and optionally use stdio or issue a request.                                                                                                                                                                                                                                          |
| `init`    | Start this host's configured Fleet roles, as with the root `fleet init`.                                                                                                                                                                                                                                                                                     |
| `ssh`     | Open the configured recovery SSH path through the proxy.                                                                                                                                                                                                                                                                                                     |
| `splice`  | Relay a raw TCP stream through the proxy.                                                                                                                                                                                                                                                                                                                    |
| `get`     | Copy a remote laptop path to a local destination.                                                                                                                                                                                                                                                                                                            |
| `put`     | Copy a local file or stdin to a remote laptop path.                                                                                                                                                                                                                                                                                                          |
| `copy`    | Copy one file between any two hosts (`NAME:PATH` sides, scp-style): local↔remote is a get/put with the same hash-verified transfer, remote-to-remote on the same host is delegated to that host's daemon (relaying through this host is the fallback for a daemon without the copy route and for copies between different hosts), local-to-local is refused. |

`connect`, `get`, `put`, and `copy` have argument-specific help. File transfers support mode and resume controls; see the leaf usage before scripting them.

## `dispatch` and `dispatch-test`

| Command                             | Purpose                                                                  |
| ----------------------------------- | ------------------------------------------------------------------------ |
| `fleet dispatch status`             | Check pm-dispatch service health.                                        |
| `fleet dispatch launch`             | Launch an agent session with a repository and prompt.                    |
| `fleet dispatch enqueue`            | Enqueue a titled task and prompt for a repository.                       |
| `fleet dispatch-test scan`          | Find eligible Fleet repositories with available GitHub Actions capacity. |
| `fleet dispatch-test submit`        | Submit the configured test job for a named submodule.                    |
| `fleet dispatch-test status JOB_ID` | Read a previously submitted dispatch-test job.                           |

`fleet dispatch` is the pm-stack agent-session API. `fleet queue dispatch` is the runner placement and command API; use the latter for builds and tests.

## `secrets`

| Verb       | Purpose                                                                                                               |
| ---------- | --------------------------------------------------------------------------------------------------------------------- |
| `get NAME` | Resolve one secret by name.                                                                                           |
| `list`     | List available secret names without exposing their values.                                                            |
| `set NAME` | Store a secret in one store (Bitwarden by default, 1Password with `--store 1password`); value on stdin.               |
| `put NAME` | Dual-write a secret to both stores (Bitwarden primary, 1Password mirror) with write-time sync stamps; value on stdin. |
| `refresh`  | Force the local broker to refresh now and report the serving leg.                                                     |

The resolver uses the configured Fleet secrets broker and supported fallback stores. Request a secret by name; do not put its value into command arguments or build artifacts.

## `gh` — GitHub CLI wrapper

`fleet gh <gh args...>` passes normal arguments through to the installed `gh` CLI with Fleet's token rotation and cache. The supported Fleet-specific commands are:

| Command                     | Purpose                                                                      |
| --------------------------- | ---------------------------------------------------------------------------- |
| `tiers [--all]`             | Show token-source rate-limit headroom; `--all` lists every App installation. |
| `cache-serve [--bind ADDR]` | Run the local GitHub-token cache daemon.                                     |
| `cache-status`              | Probe configured token-cache daemons.                                        |
| `closures [ITEM]`           | Read locally recorded closure records, optionally filtered by item number.   |
| `--raw <gh args...>`        | Run the real `gh` with ambient credentials and no Fleet token injection.     |

Leading `--cache-addr ADDR` options and `--no-cache` control the token cache for a call. Normal `gh` flags and subcommands pass through unchanged.

## `ci` — read-only default-branch health

`fleet ci status [--repo OWNER/NAME] [--json] [--allow-fail] [--fixture PATH]` folds the newest completed run on that repository's default branch for each workflow from one 200-run window, joins open `source/ci-watch` issues, and resolves each workflow name against active GitHub workflow objects. Retired, missing, ambiguous, or runless workflows are marked `UNVERIFIED`; failures sort first. It exits 1 for failures or unverified workflows unless `--allow-fail` is passed, 2 for usage errors, and 3 when GitHub or fixture input cannot be read. `--fixture` reads a JSON object with `default_branch`, `workflows`, `runs`, and `issues` and performs no network calls.

The `sync-*` verbs are the typed Queue/GitHub sync surface for scripted flows (#10973, step 2.2 of #9016): each declares its whole command line, validates it strictly, and rewrites to the canonical `gh` call before the close guard, closure and metadata layers run, inheriting the rotation and the retry-safety rule. All take `--repo OWNER/REPO`.

| Verb                                                                                | Purpose                                                                                               |
| ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `sync-labels <issue\|pr> <number>`                                                  | Print the item's label names as a JSON list.                                                          |
| `sync-view <issue\|pr> <number>`                                                    | Print the item's labels, state and title as JSON.                                                     |
| `sync-comment <issue\|pr> <number> --body TEXT \| --body-file PATH`                 | Post a comment on the item.                                                                           |
| `sync-issue-create --title TITLE (--body TEXT \| --body-file PATH) [--label LABEL]` | Create an issue; the metadata create path stamps the body as usual.                                   |
| `sync-issue-get <number>`                                                           | Print one issue's API JSON.                                                                           |
| `sync-labels-add <number> --label LABEL [--label LABEL]`                            | Add labels to an issue.                                                                               |
| `sync-label-ensure --label LABEL --color COLOR --description TEXT`                  | Create a label, or update it when it already exists.                                                  |
| `sync-issue-close <number> --reason REASON`                                         | Close an issue with a fleet closure reason (implemented, superseded, cancelled, started-incorrectly). |

## `git-credential` — git credential helper

`fleet git-credential [--cache-addr <addr>...] [--no-cache] <get|store|erase>` implements the git credential protocol over the `fleet gh` token rotation (code#16577), so plain git gets the same skip-and-try-next failover `fleet gh` has. Upstream `gh auth git-credential` offers the single credential gh resolves as active, with no rotation and no repo check; when that credential cannot see the target repo, git dies with `Repository not found`.

`get` walks the rotation in order and, when the query names the target repo (the `path` attribute, sent when git is configured with `credential.useHttpPath`), skips a candidate whose token provably cannot see that repo (the repos API answers 404 for it) and offers the next one. A candidate is skipped only on that proof — an inconclusive check (transport error, rate limit, 5xx) never skips. When no candidate can be proven to see the repo, the first resolvable credential is offered anyway, so git surfaces its own truthful error. `store` and `erase` are no-ops: fleet keeps no credential store, and every `get` resolves fresh. Hosts other than github.com are declined silently (empty answer), so the helper can sit in a global git config.

Seats configure it in place of `gh auth git-credential` (the canonical seat gitconfig in hatch-personal `configs/gitconfig` carries this):

```ini
[credential "https://github.com"]
	helper = !fleet git-credential
	useHttpPath = true
```

## `bridge` — Fleet messaging

| Verb              | Purpose                                                                                                                                                                                                                                                     |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `send`            | Send a message or command to agents, groups, or all agents using the owner token. Names may be globs (`agent:f*`); `--limit N` caps delivery and the answer is the match report. `send --broaden <batch>` delivers a pattern send's remainder on its batch. |
| `offer`           | Post a message or command as a claim offer with `--slots N`: the next N eligible agents to claim it are delivered it.                                                                                                                                       |
| `offers`          | List every offer with its claims.                                                                                                                                                                                                                           |
| `agents`          | List registered agents and groups with unread counts.                                                                                                                                                                                                       |
| `log`             | Read bridge message history with filters.                                                                                                                                                                                                                   |
| `pipeline`        | The unified owner feed over connector messages, fleet mailboxes and notes, with real senders shown; filterable by kind, sender, receiver, surface, batch and work state.                                                                                    |
| `directory`       | The unified agents list: fleet registry and note identities, each row marked by surface.                                                                                                                                                                    |
| `credentials`     | Per-agent credential state (active or revoked, live scopes; never a hash).                                                                                                                                                                                  |
| `revoke`          | Revoke an agent's fleet credentials (`--agent`) or a notes identity's tokens (`--identity`) — the owner's kill switch.                                                                                                                                      |
| `mint-enroll`     | Mint a bootstrap enroll token bound to an agent (and kind, groups, notes identity); the value is printed once, in that answer only.                                                                                                                         |
| `enroll-tokens`   | List every minted bootstrap token's state (pending, used, expired, revoked; never a hash or a value).                                                                                                                                                       |
| `revoke-enroll`   | Revoke unused bootstrap tokens: an agent's pending ones, or one token by its stored hash.                                                                                                                                                                   |
| `wake-hooks`      | List every wake hook (address, kind, host; never the token or the path), or set/remove one.                                                                                                                                                                 |
| `mint-credential` | Mint a per-agent credential directly; the value is printed once, in that answer only.                                                                                                                                                                       |
| `hello`           | Register or refresh an agent and its groups.                                                                                                                                                                                                                |
| `inbox`           | Read unread messages or commands; can mark returned rows read or wait for arrivals.                                                                                                                                                                         |
| `post`            | Reply to central or send a message/instruction to an address.                                                                                                                                                                                               |
| `ack`             | Mark one or more inbound messages read.                                                                                                                                                                                                                     |
| `work`            | Record the work-item lifecycle of your own instructions (acted, queued, done); states move only forward, from received.                                                                                                                                     |
| `exchange`        | Trade a single-use bootstrap token for the agent's own credentials, stored in the vault by name; the values are never printed.                                                                                                                              |
| `notes`           | Send, read and ack notes to class/name identities with the calling identity's notes token.                                                                                                                                                                  |
| `health`          | Check the bridge health endpoint.                                                                                                                                                                                                                           |

`fleet bridge --help` lists the central and agent forms and their accepted flags.

## `agent` — agent front door

| Verb        | Purpose                                                           |
| ----------- | ----------------------------------------------------------------- |
| `kinds`     | List agent kinds that can be enrolled.                            |
| `enroll`    | Register an agent and save its profile.                           |
| `doctor`    | Report which work-intake legs are reachable from this seat.       |
| `next`      | Return the next available task from the configured intake ladder. |
| `shortlist` | Manage the local task shortlist; nested commands are below.       |

`fleet agent next` can use pushed commands, the queue, the local shortlist, and GitHub priority sources. A no-work result is exit code 5; unavailable required legs use exit code 3.

### `agent shortlist`

| Subcommand | Purpose                                              |
| ---------- | ---------------------------------------------------- |
| `status`   | Show the local shortlist.                            |
| `take`     | Take the next shortlist item.                        |
| `clear`    | Clear the local shortlist.                           |
| `add`      | Add one issue with an optional rank and explanation. |
| `fill`     | Populate the shortlist from the selected repository. |

## `shell` — laptop, Codespaces, or local

`fleet shell [OPTIONS] [-- COMMAND...]` plans or runs a command. `fleet shell targets` reports laptop and Codespace reachability and what automatic selection would choose.

| Option | Purpose |
| ------------------ | --------------------------------------------------------------------- | --------- | ------ | ----------------------------------------------------------- |
| `--target auto     | laptop                                                                | codespace | local` | Select the execution target; default is automatic fallback. |
| `--codespace NAME` | Select a named Codespace; otherwise the first available is used. |
| `--cwd DIR` | Set the working directory on the selected target. |
| `--build` | Take a laptop `fleet-build-lock` slot and allow a long build timeout. |
| `--timeout SECS` | Set a laptop command timeout. |
| `--detach` | Start a laptop command as a job and return its job ID. |
| `--print` | Print the selected plan as JSON without running it. |

Automatic selection honors `FLEET_SHELL_TARGET`, then prefers the current laptop seat, a reachable laptop, a Codespace, and finally the local environment. An explicit target does not fall back. `--detach` is for laptop jobs; use `fleet laptop-agent poll JOB --wait N` to follow one.

## `search` — Atlas

`fleet search` is the Atlas corpus search surface: hybrid FTS+vector
search over the fleet's session history and notes, with classification
filters. It is the client half of the Atlas search service; the service
itself runs on the laptop (`fleet serve search`, 127.0.0.1:18760), and
the Cloudflare worker surface (pkgs/atlas-search/worker) forwards to it.

## `orgs` — GitHub organization registry

| Command                   | Purpose                                                                                                                          |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `fleet orgs list`         | List the locally stored org/App/installation snapshot as a table or JSON; supports `--app`, `--org`, and `--permission` filters. |
| `fleet orgs sync`         | Refresh the Turso registry from each configured GitHub App's own installation listing.                                           |
| `fleet orgs list --drift` | Re-read GitHub and name every installation whose granted permissions differ from its App's declared set; exits 1 on any drift.   |

The registry only makes coverage claims from `GET /app/installations` authenticated
with that App's JWT and follows every Link page. OAuth-token
`/orgs/<org>/installations` reads are not authoritative. See
[`orgs-registry.md`](../doc/fleet/orgs-registry.md) for configuration and schema.

| Command                                                          | Purpose                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `fleet search QUERY` or `fleet search search QUERY`              | Search the Atlas corpus using its filters and output modes.                                                                                                                                                                                                                                |
| `fleet search get-chunk ...`                                     | Fetch a chunk from the Atlas corpus.                                                                                                                                                                                                                                                       |
| `fleet search serve`                                             | Start the search service role; prefer the equivalent `fleet serve search` spelling.                                                                                                                                                                                                        |
| `fleet search backup [--date YYYY-MM-DD] [--skip-dedupe] [DATE]` | Back up the canonical Atlas DB to laptop + R2 + Google Drive and the extracts CAS/manifests to laptop + R2. Verify every copy by SHA-256 and restore the laptop extracts archive to verify manifest-referenced CAS sizes and hashes. DB and extracts dedupe independently (#14129, #3125). |

The `atlas-search` executable alias is supported. `init` and `fetch-model` belong to the standalone `atlas-search` artifact, not the Fleet client.

### Usage

`fleet search --help` prints the full client usage (every flag). The
working set:

- `fleet search 'queue broker lease' --k 5 --text` — top 5 hits,
  human-readable (the default output is JSON).
- Filters: `--kind`, `--topic`, `--project`, `--client` (CSV),
  `--since` / `--until` (session dates), `--mode hybrid|fts|vector`,
  `--group-by-session`, `--expand N` (neighboring chunks),
  `--hydrate N` (full content for the top N), `--with-message`.
- Retrieval controls (#5774): `--shard_top_k N` and `--global_top_k N`
  bound vector candidates per shard and globally (1–400, default 100);
  `--rrf_k N` sets the reciprocal-rank fusion constant (1–10000, default 10).
  The CLI forwards the corresponding `shard_top_k`, `global_top_k`, and
  `rrf_k` JSON fields to the service; standalone/fallback passes the same
  flags through. Invalid values fail before a service attempt. These limits
  do not replace `--k` (final results) or `--pool` (branch candidates).
- Freshness and disclosure (#18936): `--realtime` serves only a
  cache entry fresh against the current snapshot (else it runs);
  `--context fleet-internal|hosted-per-user|public-surface|local-owner`
  names the destination surface, and the service filters results to
  that context's ceiling — use `--context public-surface` for anything
  headed to GitHub (shareable only). Both are off by default; an
  unknown context is a usage error (exit 2).
- `fleet search get-chunk 112081 --neighbors 2 --text` — one chunk
  with its provenance. get-chunk always runs through the standalone
  atlas-search artifact (it is job-scoped in the protocol), with a
  loud note when via-service is in effect.

### Routing

- Laptop seat (the serving host, marked by
  `~/.local/state/atlas-search/service.json`): standalone by default.
- Any other seat: via-service by default — the client reaches the
  laptop's service through the loopback forward on the shared SSH
  control connection (bootstrapped from `~/tools/laptop-ssh-real.sh`),
  with a loud standalone fallback when the service is unreachable.
- Explicit routing always wins: `--via-service` / `--standalone`,
  then `ATLAS_SEARCH_VIA=service`, then fleet.toml `[search] via`.

### Provisioning and ceilings

The via-service client presents a per-seat bearer token:
`ATLAS_SEARCH_TOKEN`, else `~/.config/atlas-search/client.json`
(`{"token": "..."}`, mode 0600). Client identities are named in the
service config — `drew-cli` (the laptop seat), `openchamber`,
`fork-server`, `sandbox-scripts` (sandbox seats), `cf-worker` (the
Cloudflare worker). The server clamps `--max-sensitivity` to the
identity's ceiling (drew-cli: secret-bearing; sandbox-scripts:
personal); the client adds no ceiling logic of its own. A seat with
no client.json cannot use the service route. The worker's gate token
and the cf-worker service token are vaulted
(`atlas.search-worker-gate-token`, `atlas.search-cf-worker-token`);
Every seat client token is vaulted the same way, as
`atlas.search-<client>-client-token` (for example
`atlas.search-sandbox-scripts-client-token`), so a seat
self-provisions during its normal secret sync: fetch its client's
token (`fleet secrets get atlas.search-<client>-client-token`) and
write it to `~/.config/atlas-search/client.json` as
`{"token": "..."}` with mode 0600. Tokens are minted in the laptop's
service config; on rotation, update the value there and re-vault it
under the same name.

### Exit codes

0 ok · 1 service-job/backend failure surfaced without a fallback ·
2 usage/validation · 3 routing unavailable (no service and no
standalone artifact).

## `cert` — PKI / X.509 (`fleet pki`)

`fleet cert <group> <verb> [options]` (alias `fleet pki`) is the CLI over the library-first `fleet-cert` API: CA hierarchy material, leaf certificates, chains, bundles, and read-only inventory. Signing never discovers keys from ambient locations — root and issuer creation name their key destination/source explicitly. Unknown groups, verbs, options, or malformed values are usage errors (exit 2); operational, validation, and policy failures exit 1. `--json` emits one JSON value instead of text.

| Group        | Verbs                                                                            | Purpose                                                                                                                                                                                                                                                                                                            |
| ------------ | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `root`       | create, renew, rotate, replace, inspect, list, validate                          | Root sets, including their cross-signing graph.                                                                                                                                                                                                                                                                    |
| `issuer`     | create, renew, rotate, replace, inspect, list                                    | Issuer sets under a named root.                                                                                                                                                                                                                                                                                    |
| `leaf`       | issue, renew, rotate, inspect, list                                              | Leaves for the built-in `server`, `client`, `saml-signing`, and `oidc-signing` profiles.                                                                                                                                                                                                                           |
| `ocsp`       | sign, inspect, test                                                              | RFC 6960 responses, signed by an issuer directly or a delegated `ocsp-responder` leaf.                                                                                                                                                                                                                             |
| `revoke`     | leaf, issuer, root                                                               | Revoke a leaf, an issuer, or a root.                                                                                                                                                                                                                                                                               |
| `crl`        | generate, inspect, verify                                                        | Certificate revocation lists.                                                                                                                                                                                                                                                                                      |
| `chain`      | build, test                                                                      | Signature-verified certificate paths under selected trust sets.                                                                                                                                                                                                                                                    |
| `bundle`     | inspect                                                                          | Verify and read a bundle manifest and its indexed artifacts.                                                                                                                                                                                                                                                       |
| `format`     | convert, verify                                                                  | Convert and verify certificate and key formats (PEM/DER, PKCS#12 identity archives, public JWK).                                                                                                                                                                                                                   |
| `inventory`  | list, show, search, audit                                                        | Read-only inventory across certificate bundles; audit reports drift, missing/orphaned material, and upcoming expiries (exit 1 on expired material or drift).                                                                                                                                                       |
| `key`        | generate, inspect, import, export, escrow, restore, rotate                       | Keys. Import takes an unencrypted PKCS#8 key checked against the named algorithm; public export is the default, private export and escrow use an explicit post-quantum age recipient, and restore validates decrypted PKCS#8 before creating a new owner-only file. Production root escrow remains gated by #9155. |
| `publish`    | plan, apply, status, verify                                                      | Offline planning/verification; `apply --bundle DIR --staging-dir DIR` writes public artifacts locally; `status` with the same required flags is read-only (0 clean, 1 drift/error, 2 usage), even if staging is absent. Live publication/status remain production-gated.                                           |
| `dns`        | plan, render, verify                                                             | Offline CAA + TLSA/DANE change-sets.                                                                                                                                                                                                                                                                               |
| `batch`      | validate, plan, apply, status                                                    | Reviewed, all-or-nothing batch operations.                                                                                                                                                                                                                                                                         |
| `trust`      | export, stage, ack, activate, retire, status, inspect, pin, verify, install-plan | Trust over a root set (documentation/output only; nothing installs trust).                                                                                                                                                                                                                                         |
| `profile`    | list, show, validate, scaffold                                                   | The built-in profiles.                                                                                                                                                                                                                                                                                             |
| `algorithms` | list, describe, benchmark, doctor                                                | Supported signature algorithms.                                                                                                                                                                                                                                                                                    |
| `explain`    | [topic]                                                                          | Explain a topic (for example `signer-source`, the exact signing-key rule).                                                                                                                                                                                                                                         |
| `doctor`     | —                                                                                | Distinguish implemented capabilities from deferred ones.                                                                                                                                                                                                                                                           |

Full contract: [`fleet cert`](../book/reference/cert.md).

## `kv` — key/value bytes, local first

`fleet kv` stores arbitrary bytes for this session in the host-local store (`<state dir>/kv/local.db`, SQLite WAL). Every row is keyed by the caller's full identity `(owner, context, session, namespace, key)`, so one session never reads another's rows. Values of any size are accepted: up to 1 MiB they are stored inline, and larger values stream into a content-addressed working file beside the store (`local.db.working/`), which `get` streams back and checks. Design: [fleet-kv](../../../doc/2026-11-23T12-45-00Z_design_fleet_kv/2026-11-23T12-45-00Z_design_fleet_kv.md); phase 1 is #13314 and phase 2 (the central store) is #13316.

| Command                                                           | Purpose                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet kv get --namespace NS KEY`                                 | Print the value's bytes exactly: the local overlay first, then the central head (see below). A missing or masked key exits 1 with `not_found`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `fleet kv set --namespace NS KEY VALUE`                           | Store VALUE (or `--stdin` bytes) as a new local version queued for the sweep; prints the version.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `fleet kv list --namespace NS`                                    | One line per key: `KEY<TAB>VERSION<TAB>ORIGIN` with origin `local`, `central` or `both`. `--include-tombstones` adds masked keys; `--verbose` also shows each central row a local row hides (`shadowed-by-local`).                                                                                                                                                                                                                                                                                                                                                                                                            |
| `fleet kv delete --namespace NS KEY`                              | Write a masking tombstone: the key reads absent here and sweeps as a mask.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `fleet kv clear-override --namespace NS KEY`                      | Drop the local overlay row, advance its fence and cancel unsent intents; busy for over 5 s is `clear_busy_try_again`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `fleet kv rebase --namespace NS KEY`                              | Resolve a conflicted key: adopt central's head as its base, cancel its pending intents and queue one new intent for the overlay's value (none after `clear-override`). Prints `rebased onto=V requeued=V\|none`.                                                                                                                                                                                                                                                                                                                                                                                                              |
| `fleet kv revert --namespace NS KEY --to V`                       | Append a new version equal to version V (also `fleet kv revert NS KEY --to V`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `fleet kv sync`                                                   | Pull this host's namespace definitions from central, then sweep this session's pending intents into central by compare-and-swap; prints a summary, then each conflict and waiting key. When the last archive checkpoint is over 15 min old (`--archive` forces one), it then archives the writes that did not sweep.                                                                                                                                                                                                                                                                                                          |
| `fleet kv backup`                                                 | `fleet kv sync --archive`: checkpoint this session's unswept writes to the central survival archive now. Inline values up to the namespace threshold only; larger ones are listed `protection_unavailable_needs_phase3` and never uploaded. 15 min is an online target, not a recovery point.                                                                                                                                                                                                                                                                                                                                 |
| `fleet kv --global <get\|set\|list\|delete>`                      | Read the authoritative central head or write central directly by compare-and-swap; `--expect VERSION` (0 for absent) makes a write conditional. A moved head exits 1 with `conflict`.                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `fleet kv snapshot DEST`                                          | Write a one-file snapshot of the whole host store (WAL included) with a manifest row; never overwrites DEST.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `fleet kv restore SNAPSHOT`                                       | Restore a snapshot as this host's store after checking it; refuses when a store already exists.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `fleet kv restore --archive`                                      | Adopt this session's last archive checkpoint as new local writes queued to sweep; keys with local history keep it; no checkpoint is `archive_not_found`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `fleet kv namespace define NS (--shared SCOPE \| --private)`      | Operators: define NS on central, or update it (`--global-flag`, `--blob-threshold BYTES` up to 1 MiB). Needs the door's `kv-admin` role and never opens the local store. Defining again keeps unchanged settings and raises the policy epoch; changing shared to private or back is refused with `namespace_scope_change`. Hosts see it after their next `sync`.                                                                                                                                                                                                                                                              |
| `fleet kv namespace list`                                         | Operators: one line per central namespace, `NS<TAB>SCOPE<TAB>EPOCH<TAB>THRESHOLD<TAB>global\|-`, where SCOPE is `shared:ID` or `private`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `fleet kv grant list GROUP` / `fleet kv grant revoke GROUP DB NS` | Operators: verbs over a group's central grants; needs the central store and the door's `kv-admin` role and never opens the local store. `list` prints one line per grant row (`GROUP<TAB>DB<TAB>NS<TAB>OPS<TAB>EPOCH`); a group with no grant rows is refused with `unknown_group`. `revoke` removes GROUP's grant for NS in DB and prints `revoked group=GROUP database=DB namespace=NS`; an ungranted namespace refuses `namespace_not_granted`, and revoking the group's last grant dissolves the group. This verb never creates a grant row — admitting a grant stays with the kv-admin door statement (`grants.upsert`). |
| `fleet kv blob gc JUR/TIER [--grace-ms MS] [--purge]`             | Operators: one central GC pass over a blob partition. Marks published blobs no key references, clears marks that gained a reference, and fences the delete of each candidate unreferenced for the grace (default 24 hours). `--purge` then has the blob door remove the bytes of deleted blobs no published row names. Needs `kv-admin`; never opens the local store. Prints `partition=JUR/TIER marked=N cleared=N deleted=N`, `deleted content=DIGEST epoch=N` per delete, and with `--purge` `purged content=DIGEST` lines and `purged=N released=N`.                                                                      |

The owner and context come only from the launch-identity record the session launcher writes at `<state dir>/kv/launch/<session id>.identity` (a regular file owned by this user, not group- or world-writable, naming the bound session). With no such record every verb but help refuses with `identity_unavailable` (exit 69); `FLEET_CTX_*` and other client-supplied values are never used. The central store is `FLEET_KV_URL` with a bearer token in the file named by `FLEET_KV_TOKEN_FILE`; without them `--global` and `sync` exit 69 with `central_not_configured` before anything is opened, and plain reads stay local. After the first `sync` the host knows which namespaces exist and refuses any other with `unknown_namespace`; a plain `get` that misses locally then reads the caller's central head, cached for at most 1 s. When central cannot be reached a read refuses with `unavailable`, or `stale` when its cached head is older than 1 s; `--allow-stale` reads that cached head anyway and prints its age. `set --global` streams a value above the inline threshold, or any value with `--force-blob`, through the blob upload door and lands its reference by the same compare-and-set as an inline write; a namespace with no blob placement refuses with `no_blob_placement` (exit 69). The whole command line is parsed before anything is opened: unknown arguments are usage errors (exit 2) and touch nothing. Backups: see [Backing up `fleet kv`](../book/operations/kv-backup.md).

## `opencode`, `openchamber`, `mcpx` — pass-1 tool adapters (#10390)

The same two verbs serve `fleet opencode`, `fleet openchamber`, `fleet mcpx` and, as extra verbs, `fleet id`. Design: [pass 1](../../../doc/2026-11-24_design_id10390_fleet-subcommands-pass1.md), slice S1. Book chapter: [Tool adapters](../book/reference/tools.md).

| Command                                                                                                                                                                   | Behaviour                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet <tool> endpoint [--endpoint X] [--json]`                                                                                                                           | Print the endpoint an invocation would use and its source: `flag`, `setting` (`[<tool>].endpoint`), `env` (`FLEET_<TOOL>_ENDPOINT`), `standard`, or `delegate` when the tool has no fleet-owned standard. Also shows the credential source and whether it is present (never the value). `--json` adds `remote` and `credential`.                                                                                                                                                                                                                                                                                                               |
| `fleet <tool> raw --raw-path P [--raw-body B \| --raw-body-file F\|-]`                                                                                                    | Send P and the body exactly as given to the resolved base (URL = base + P). `--method` (default GET, POST with a body), `--allow-remote` for a non-loopback host, `--dry-run` for method, URL, credential source and body length. Credentials are per tool (OpenCode Basic from `OPENCODE_AUTH_FILE`, mcpx Bearer from `MCPX_TRANSPORT_BEARER_TOKEN`, `fleet id --admin` for `x-world-admin-token`, none for OpenChamber); `--no-auth` sends none. The body and credentials are never printed. `--subprogram NAME [--subprogram-field path\|homepage\|unique-id-path]` takes P from `[<tool>.subprograms.NAME]` (slice S3); `--raw-path` wins. |
| `fleet opencode session list\|get\|active\|messages\|message\|create\|prompt\|interrupt\|forms\|form\|form-reply\|form-cancel\|log`, `fleet opencode model list\|default` | Typed OpenCode API commands (slice S4a): one request each to the matching `/api/session` or `/api/model` route, with raw mode's endpoint, remote and credential rules and `--dry-run`. Ids are limited to letters, digits, `_` and `-`. `--via acp` (slice S4c) carries `session create` and `session prompt` over ACP to a local `opencode acp` child (`--acp-command` / `FLEET_OPENCODE_ACP_COMMAND`); permission requests are declined.                                                                                                                                                                                                     |
| `fleet opencode generate text\|image\|video\|video-get\|decisions`, `fleet opencode media get`                                                                            | Typed commands for OpenCode's experimental generation and media routes (slice S4b). `--model provider/model[#variant]`; decisions sends a JSON object from `--request-file`; `media get` writes the blob's bytes to stdout.                                                                                                                                                                                                                                                                                                                                                                                                                    |

## `laptop-agent` — laptop job broker

| Verb                                                    | Purpose                                                     |
| ------------------------------------------------------- | ----------------------------------------------------------- |
| `health`                                                | Check laptop-agent broker reachability.                     |
| `jobs`                                                  | List laptop jobs.                                           |
| `kill JOB`                                              | Stop a laptop job.                                          |
| `exec [--cwd DIR] [--timeout SECS] [--shell] -- CMD...` | Execute a guarded command and wait for its result.          |
| `exec-batch FILE.json`                                  | Execute the batch of guarded commands named in a JSON file. |
| `run [--cwd DIR] [--shell] -- CMD...`                   | Submit a guarded laptop command as a job.                   |
| `poll JOB [--wait SECS]`                                | Read a job result or wait for it to finish.                 |
| `fetch REMOTE_PATH LOCAL_PATH`                          | Fetch a file from the laptop.                               |

Use `fleet laptop-agent --help` for exact forms. This daemon interface is distinct from `fleet queue dispatch --surface laptop`, which currently records a handoff and does not execute arbitrary laptop commands.

## The laptop route forms — `laptop`, `commander`, `http`, `ssh` (#13717)

The codified matrix for reaching the laptop: tier 0, 3 methods × 2
shapes, and the `laptop-ssh` wrapper (T7, a shell script, not a
Fleet domain). Circumstance decides the form; every form is tried
as its own literal command; every result names the form that
served it. The raw shapes (T4 raw curl to the commander endpoint,
T5 raw curl to the daemon API, T6 raw `ssh`) are documented as
literal recipes in the laptop mechanics doc, not here.

## `laptop` — tier T0, the generic tiered command

| Verb                                                              | Purpose                                                                                                                                                                   |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tiers`                                                           | Print the codified form table (T0–T7) and the composition doctrine.                                                                                                       |
| `exec [--form T1\|T2\|T3] [--timeout SECS] [--cwd DIR] -- CMD...` | Walk T1 → T2 → T3 (or one pinned tier), advancing only when a tier fails to serve; reports the serving tier. `--timeout` is per attempt and always applies (default 120). |

## `host` — registry-backed host selection

`fleet host <name> [--class <agent-class>]` resolves a host through the
compiled machine registry, builds candidates for each enrolled transport
and invocation form, then selects through `fleet-pool`. The default class
is `muse-seats`; supported classes are `muse-seats`, `opencode-lanes`, and
`external-mcp-clients`. The name `laptop` resolves to the `amd` record.

```sh
fleet host amd
fleet host laptop --class opencode-lanes
```

This command takes a host name directly; it has no `resolve` subcommand.
It prints the available candidates, the selected transport/form, and the
pool decision. Before selecting, it fetches the host's fresh offers from
the queue broker's live overlay (`POST /overlay`, #14716) on a short
best-effort budget: a non-empty view governs selection (stale or
unhealthy offers excluded, measured load feeding least-loaded), while
no answer or an empty view leaves registry-only selection unchanged.
Unknown hosts or classes with no enrolled offers exit 1;
usage errors exit 2; a build without the laptop capability exits 69.

Direct iroh offers use I1 (fleet subcommand shape) and I2 (raw command
shape), separate from the T0–T7 laptop route forms. The resolver only
emits them for an iroh offer that is present in the host registry and
enrolled for the requested class. The production `amd` record remains
without an iroh offer until the host-identity and relay deployment
criteria are ready.

## `commander` — tier T1 (commander/fleet)

| Verb                                          | Purpose                                                                                                                                                                                                                                                                |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `health`                                      | Initialize an MCP session, run `hostname`, report latency as JSON.                                                                                                                                                                                                     |
| `exec [--cwd DIR] [--timeout SECS] -- CMD...` | Run a command line on the laptop through the Desktop Commander MCP endpoint; the remote exit code propagates. The bearer is resolved from the secrets broker by name at call time; spawned processes are polled to completion or force-terminated (timeout exits 124). |

## `http` — tier T2 (http/fleet)

The laptop-agent daemon's HTTP API as its own subcommand. The
ladder is HTTP legs only (broker socket → direct Tailscale when this
is the laptop seat → Cloudflare tunnel → Tailscale CONNECT): this tier
never falls through to ssh. The direct leg uses the same TLS and
authenticated daemon endpoint, and lets a laptop caller fetch files
without an egress proxy. The direct leg is enabled by a laptop location
label or by OS route selection proving that the daemon IP belongs to this
host; a logical nonlaptop label does not veto physical address ownership.
Other remote seats keep the broker, Cloudflare and Tailscale proxy legs. The verb set mirrors `laptop-agent`'s; the difference is the contract —
this domain is the route-form surface, `laptop-agent` is the
daemon's general client.

| Verb                                                    | Purpose                                                                                                          |
| ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `health`                                                | Check daemon reachability through the HTTP ladder.                                                               |
| `jobs`                                                  | List daemon jobs.                                                                                                |
| `kill JOB`                                              | Stop a daemon job.                                                                                               |
| `exec [--cwd DIR] [--timeout SECS] [--shell] -- CMD...` | Execute a guarded command and wait; exit codes propagate (daemon timeout exits 124).                             |
| `run [--cwd DIR] [--shell] -- CMD...`                   | Submit a guarded command as a job.                                                                               |
| `sessions [--json]`                                     | List daemon jobs as connect sessions: id, origin, state, start, spooled bytes, bytes dropped, owning context id. |
| `poll JOB [--wait SECS]`                                | Read a job result or wait for it to finish.                                                                      |
| `attach JOB [--wait S]`                                 | Stream a session's output from the saved cursor; a finished session is read to the end.                          |
| `fetch REMOTE_PATH LOCAL_PATH`                          | Fetch a file from the laptop.                                                                                    |

## `ssh` — tier T3 (ssh/fleet)

| Verb                                          | Purpose                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `health`                                      | Run `hostname` over ssh; exit 0 iff the host answers.                                                                                                                                                                                                                                                                                                                                    |
| `sessions`                                    | List only tmux sessions named `fleet-*`; read-only.                                                                                                                                                                                                                                                                                                                                      |
| `sweep --idle-for DURATION [--dry-run]`       | Remove detached `fleet-*` sessions idle longer than the supplied duration, comparing tmux activity against the laptop host's clock read over SSH. Duration supports seconds (`s`), minutes (`m`), hours (`h`), days (`d`), or bare seconds. Before each removal, the command rechecks that the exact session has no attached client. Without `--dry-run`, eligible sessions are removed. |
| `exec [--cwd DIR] [--timeout SECS] -- CMD...` | Run a command line over ssh under the binary-owned client contract (pinned host key, proxy CONNECT, fleet-owned multiplex master); the remote exit code propagates; the binary deadline exits 124. ssh's own failure exit is 255.                                                                                                                                                        |
| `close`                                       | Tear down the fleet-owned multiplex master, if any.                                                                                                                                                                                                                                                                                                                                      |

## `id` — iroh-native ID transport (design #10391 pass 2)

`fleet id session-key [--id-secret <hex>] [--stamp | --node-id]`

Slice 1 (#15430, design §4.1): the session key lifecycle. Mints a
fresh ephemeral ed25519 node key per session from the OS RNG, or
adopts the caller-supplied secret verbatim (`--id-secret` /
`FLEET_ID_SECRET`, 64 hex chars; never persisted). The default
rendering is the dot-sourced env: `FLEET_ID_NODE_ID` plus
`FLEET_ID_SECRET` (in-session only). `--stamp` prints the queue
stamp JSON (`{"fleet_node_id": …}`, public key only — the secret
never enters the stamp, a log, or a trip record); `--node-id`
prints just the NodeId hex. The secret lives in process memory
only and is zeroized at exit. The `postcard` and `stream`
verbs land as slices 3–4 of the same design (#15435, #15436);
`serve-ws` (slice 5, #15399) has landed — see below.

`fleet id proxy-mode [--raw] [--raw-endpoint] [--opaque] [--alpn <alpn>] [--mode <1|2|3|name>]`

Slice 2 (#15434, design §4.2): prints the proxy mode the §4.2
first-match rule selects — `--mode` override first, then
`--raw`/raw endpoint → `1 raw`, then `--opaque` or an ALPN the
initiator does not speak → `2 relay-aware`, else `3 initiator`.
The initiator speaks `/iroh-meta/3` only; every other ALPN
selects mode 2. Dial failures are distinct and never downgrade:
`relay_unreachable` vs `identity_mismatch` (fail closed on a
peer NodeId that is not the pinned one).

`fleet id proxy [--raw | --opaque | --mode <1|2|3>] [--alpn <alpn>] [--relay <url>] [--expect-node-id <hex>] <target>`

Slice 2 (#15434, design §4.2): byte-moves a caller-held ticket
through the selected proxy mode. Mode 1's target (`tcp://host:port`,
`unix:///path`, or bare `host:port` / `/path`) is spliced to this
process's stdin/stdout byte for byte; fleet parses nothing and holds
no iroh key for the flow. Mode 2 takes a peer NodeId as `<target>`,
plus `--alpn`, `--relay https://…`, and `--expect-node-id`; it dials
that peer through the configured relay and uses `HTTPS_PROXY` or
`HTTP_PROXY` (including lowercase spellings) as the CONNECT tunnel
when set. The post-dial QUIC stream stays opaque. Peer identity and
relay failures are distinct and fail closed; mode 2 never retries
through a direct transport. `--relay` / `--expect-node-id` on a
mode-1 selection are refused, not ignored. Mode 3 through this verb
is a usage error (the initiator verbs own it). Exit codes: 0 ok ·
2 usage · 71 relay unreachable · 72 identity mismatch ·
73 target unreachable.

`fleet id serve-ws [--bind <addr>] [--token <bearer> | --id-secret <hex>]`

Slice 5 (#15399, design §4.5): the conversion + WebSocket serving
socket. Serves the `{ v, seq, kind, alpn, payload, digest? }`
envelope over WebSocket in CBOR (`fleet-id-cbor-v1`) or MessagePack
(`fleet-id-msgpack-v1`), negotiated per connection. Binds localhost
by default (127.0.0.1:9473); a non-local bind requires a session
credential (`--token`, or `--id-secret` to derive the NodeId
session token from a slice-1 session key), which clients then
present as `Authorization: Bearer <token>`. The built-in bridge is
the fixture echo bridge; the live iroh dial plugs into the same
bridge seam. Exit codes: 0 ok · 2 usage · 3 non-local serve
without credentials · 4 bind/serve failure.

## `mcp` — fleet as an MCP server (design #10405)

`fleet mcp serve --standalone` speaks MCP (newline-delimited JSON-RPC 2.0) on stdin/stdout. Its tools are this invocation's effective domain set, one per command, named `fleet_<domain>_<verb>` with hyphens folded to underscores; `mcp` itself is never listed. Each fleet tool takes `{"args": [...]}` and runs `fleet <domain> <verb> <args...>` under the same invocation name with stdin closed, returning stdout and stderr as text and `isError` on a non-zero exit. The server declares `tools.listChanged: true`. `--attach-id <endpoint>` and `--attach-mcpx <endpoint>` (repeatable; a second attach under an alias in use becomes `mcpx_1`) start a command that speaks MCP on stdio, once, and add its tools as `id_<tool>` / `mcpx_<tool>`, which keep the upstream's own `inputSchema` and are forwarded as given; an upstream's `tools/list_changed`, the `fleet_mcp_refresh` tool (no arguments) and SIGHUP re-read only those upstreams, and the client gets one `tools/list_changed` per real change. An `http://` or `https://` endpoint attaches over MCP Streamable HTTP (POST per message, JSON or SSE replies, `Mcp-Session-Id` kept and ended with DELETE). A failed attach exits 69. Without `--standalone` (design #10393 S1) it finds mcpx through the installed `mcpx` CLI (`--mcpx-endpoint`, the `[mcpx]` endpoint, `FLEET_MCPX_ENDPOINT`, handed to mcpx as `MCPX_DAEMON_ENDPOINT`), registers `fleet mcp serve --standalone` with `mcpx servers add --scope user` under `fleet` (else `fleet_<hostname>`, then `_1`, `_2`; never over an entry fleet did not register; idempotent), names the namespace on stderr and becomes `mcpx serve`; with mcpx unreachable it exits 69 naming `--standalone`, with no fallback. Full build only. Book: [fleet mcp](../book/reference/mcp.md).

## `remote` — named connections to other fleet instances (design #10393)

`fleet remote add <alias> <endpoint> [--identity KEY] [--auth ROUTE] [--promotable] [--replace]`, `remove <alias>`, `list [--json]`, `show <alias> [--json]` and `stats [<alias>] [--json]` keep the remotes file (`remotes.json` beside `fleet.toml`, owner-only, written atomically) and per-remote counters (`remote-stats.json` in the state dir). An alias matches `[A-Za-z_][A-Za-z0-9_-]*`; an endpoint is `ssh://[user@]host[:port]`, an http(s) URL or an iroh node ID or ticket; `--auth` stores a fleet secret route name, never its value; `--identity` pins the peer's ssh host key or iroh node ID, and an `ssh://` remote needs one. Each dial runs remote `fleet` with the same argv once over ssh with the pinned key (`StrictHostKeyChecking=yes`, a private known_hosts, `BatchMode=yes`): a mismatch is `unreachable` with no retry, an unresolved auth route is `failed` naming the route without a dial, and iroh and HTTP endpoints are `unreachable` until pass 2's identity code lands. `fleet --on <selector> [--mode map|collect|any|some|first] [--only ok|failed] [--tee FILE] [--select EXPR] [--walk [--max-depth N]] <subcommand> ...` (slice S3) dials every remote the selector matches (`all`, aliases, globs, comma lists) in parallel and prints one `fleet.result/v1` NDJSON line per target; `collect` prints one array, `any`/`some` stops on the first `ok`, `first` stops on the first failure, and the exit is 0 when the mode succeeds, else the first non-zero code. `--select EXPR` (slice S3b) runs a jq filter (jaq) over each line's `data`: one output replaces it, none gives `null`, several give an array; a filter that does not compile exits 2 before any dial, and one that errors on a line marks only that line `failed`. A selector part may be a dotted path (`B.C`), run through B. `--walk` (slice S4) also runs on each `ok` target's own remotes through it, breadth first to `--max-depth` (default 3), once per machine by identity; a second path prints `duplicate` with `duplicate_of`. `fleet remote promote B.D [--as ALIAS]` makes B's connection D addressable here, only when this fleet's record of B and B's record of D are both `promotable`; the refusal names the owner, and a promoted remote reports its real path. Full build only. Book: [fleet remote](../book/reference/remote.md).

## `actions` — live exec sessions in Actions runners

For `start` and `once`, an explicit `--repo` pins the workflow host.
The default workflow for `--target-repo developing-today/code` runs on
`developing-today/fleet`. Other targets, a custom workflow name or an
explicit workflow ref default to `dezren39/fleet`. A rejected dispatch
ends the attempt on that host. There is no retry under another identity.

Automatic reuse requires the same host, workflow, target checkout,
workflow and target refs, broker, task context and log visibility.
Use an explicit handle for a session recorded before scope tracking.

`fleet actions exec start [--repo OWNER/REPO] --timeout S
[--max-lifespan S] [--ref R] [--target-repo OWNER/REPO]
[--hide-logs] [--detach] [--broker-url URL] [--context TEXT]`

Open a session at the queue broker, attempt the #13765
coordinator claim (the singular fallback names itself in the
output as `placement_path` while those verbs are not live),
dispatch `fleet-exec.yml` with only the handle and non-secret
inputs, bind the run, and print the handoff: the handle plus the
portable `OWNER/REPO#RUN_ID` form and the run attempt. `--timeout`
is the session lease and is required — there is no default;
`--max-lifespan` defaults to 1800 s and caps at 7200 s.
`--context` records a task/issue link for the session, carried
into extension pushes. Without `--detach`, start attaches and
streams session IO.

`fleet actions exec run <ref> [--timeout S] -- <command...>` —
enqueue one command on the session's runner, stream its output,
exit with the command's exit code (default command timeout
600 s). `<ref>` is a handle or the portable `OWNER/REPO#RUN_ID`
form.

`fleet actions exec once [--repo OWNER/REPO] [--target-repo
OWNER/REPO] [--lease S] [--max-lifespan S] [--timeout S]
[--broker-url URL] [--context TEXT] [--hide-logs] [--close] --
<command...>` — the one-shot sugar over start+run: find a live
session for `--repo` in the local store or start one with the
start path (same #13765 claim, same handoff — new sessions take
`--lease`, default 1800 s, where start requires `--timeout` by
construction), run one command, exit with its code (default
command `--timeout` 600 s). The session stays open for the next
`once` unless `--close`.

For both `run` and `once`, the number of arguments after `--`
determines how Fleet sends the command to the runner.

- One argument is a Bash script. Quote it locally so the runner
  expands variables and handles pipelines.
- With two or more arguments, the first names the program. Fleet
  quotes each word for the runner's shell, preserving spaces, empty
  arguments and literal punctuation. To supply a script with data,
  use `bash -c` and pass the data as positional arguments.

```sh
fleet actions exec run "$handle" -- 'printf "one\ntwo\n" | wc -l'
fleet actions exec once -- printf '<%s>\n' 'two words' '' '$(printf literal)'
fleet actions exec run "$handle" -- bash -c 'printf "%s\n" "$1"' probe "Ada's test"
```

Keep secrets out of both forms. The runner logs command text.

`fleet actions exec attach <ref>` / `fleet actions exec watch
<ref>` — stream the session's IO after handoff (watch also
reports run/session status). `fleet actions exec renew <ref>
--timeout S` extends the lease, clamped at the max lifespan;
the reply names `extension_required` when the ask passed the
max. `fleet actions exec extend <ref> [--minutes M] [--reason
TEXT]` requests an extension past the max, decided by the
tiered policy (#13774 design amendment): the first extension
within the auto caps (single ask ≤ 30 min, cumulative ≤ 60
min) is granted by the broker itself and Drew is only notified
(tier 1); the second pends under a 10-minute deny window —
the push (source `fleet-actions-exec`, key
`actions-exec-ext:<handle>:<n>`) states it approves itself at
window end unless denied (tier 2); a third extension, an
oversized ask, or one past the cumulative cap needs Drew's
manual approval (tier 3). `fleet actions exec decide <ref>
--approve|--deny` records the answer (approval adds the
minutes to the max and the lease). `fleet actions exec close
<ref>` closes the session.

`fleet actions agent --handle H --broker-url URL
--lease-seconds S --max-seconds S --workdir D --outbox D
[--hide-logs]` — the runner half, invoked by the
fleet-exec-session composite action: registers with the job's
GitHub OIDC token (never logged), long-polls for commands, runs
them in the workdir, streams IO through the broker (echoed to
the run log unless `--hide-logs`), installs `fleet-exec-put` on
the session PATH, and exits at lease expiry even if partitioned.

`fleet actions put <file>` — the egress helper (session PATH
name `fleet-exec-put`): copies the file into the session outbox
(the run's `fleet-exec-out` artifact) and, when the session
carries `FLEET_EXEC_R2_*` credentials, PUTs it to R2 under
`fleet-exec/<handle>/` with a SigV4 signature. Credential values
are never printed.

## `deploy` — deployable-unit planning and registry checks

| Command                                                                                                                                                                        | Purpose                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet deploy plan --sha SHA [--repo DIR] [--registry FILE] [--records FILE] [--base-sha SHA] [--units a,b,...] [--no-dependents] [--force] [--format json\|text] [--explain]` | Compute the deterministic `deploy-plan/v1` plan comparing each unit against its own `last_released.input_hash` (`fu-hash/1`) at immutable commit `SHA`. |
| `fleet deploy registry check [--repo DIR] [--sha SHA] [--registry FILE] [--format json\|text]`                                                                                 | Validate `deploy/units.json` (`deploy-units/v1`) and verify snapshot coverage of tracked paths, `wrangler.*`, IaC files, workflows, and `services.nix`. |

Arguments are parsed strictly before any filesystem read or `git` subprocess (`--opt=value` and `--opt value` are equivalent; unknown flags, duplicates, missing/empty values, non-immutable SHAs, and `--no-dependents` without `--units` exit 2). Exit codes: `0` ok, `2` usage error, `3` plan contains `blocked` or `promote_allowed: false` (plan still written to stdout), `4` invalid registry/records or registry coverage failure. Full build only.

## Exit and availability

Usage errors generally exit 2. Capability stubs exit 69. Some domains define additional statuses, such as queue transport unavailable or `agent next` having no work. A successful command's exit code and output belong to its handler; preserve both when wrapping Fleet in scripts.
