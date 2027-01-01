# pm-dispatch

Authenticated intake for the fleet: launch an OpenCode session on Drew's
laptop **now**, or just enqueue work into the repo-health queues via the fleet queue broker —
either way the work is tracked by a queue task and (usually) a GitHub
issue, so nothing runs untracked and no queue worker double-books it.

Lives in `pm-stack/dispatch/`. On the laptop (`amd`), the
`pm-dispatch.service` user unit is declared by the NixOS pm-stack
module (`nixos/services/pm-stack`) and runs from the primary code
checkout (`~/git/code/pm-stack/dispatch`), like the aggregator;
`install.sh` (below) is the fallback installer and still renders
the env files. Port 4879, loopback + tailnet bind only, plus the
public tunnel hostname (see Public reachability).

## Endpoints

### `GET /health`

Unauthenticated. `{ ok: true, status: "ok", version: <build version> }`
(the source commit of the deployed checkout).

### `POST /v1/driver/cycle` — one laptop fallback probe

Loopback/tailnet only. Requires the dedicated laptop driver token in
`~/.config/fleet/pm-dispatch-laptop-driver-token` (or the path named by
`PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE`) as the bearer token. This token is
separate from `DISPATCH_API_TOKEN` and is scoped to the hosted door's
`driver:read` and `driver:write` routes.

The request body must be `{}`. The process reads the hosted lease, stands
down with `409` while another driver holds it, then conditionally claims
the `laptop` lease, records one zero-count control-plane cycle, and releases
the lease. It does not read, evaluate, or launch jobs. The response is
`201` after both the cycle write and release succeed; an uncertain write or
release returns `502` with the cycle id and observed outcomes.

### `POST /v1/sessions` — launch now

Launches an OpenCode session on the laptop's standing server
(127.0.0.1:13420) and assigns the tracking queue task immediately.

Body:

```jsonc
{
  "repo": "developing-today/code", // required, allowlisted fleet repo
  "prompt": "Fix the flaky widget test", // required
  "title": "fix(widget): flaky test", // optional; default: prompt's first line
  "model": "opencode-go/gpt-5.6-luna", // optional "provider/model" or {"providerID","id"}
  "directory": "/home/user/git/code", // optional; default: the repo's laptop primary.
  // Callers may only omit it or use the repo's primary or a directory
  // inside it — anything else is rejected (400) before any side effect
  // (issues #2903, #2664).
  // Bearer callers are scoped by the same containment rule (issue #2664).
  "priority": "high", // optional: integer 1..=999 (number or decimal string), or critical|high|normal|low → customary anchors 10/20/40/70
  "issue": true, // optional; default true
  "wait": true, // optional; default true
}
```

Callers that may retry a request should send one Idempotency-Key header
for the entire invocation. The key is scoped to the target repository and
bound to the canonical request body: a replay returns the original status
and receipt, while reusing the key with a changed body returns 409.
Successful receipts are stored under PM_DISPATCH_SESSION_IDEMPOTENCY_DIR
(default ~/.local/state/pm-dispatch/session-idempotency). A matching key
whose record is still in progress returns 503 without repeating side
effects. Requests without the header keep the legacy behavior.

Flow:

0. Scope the directory: OIDC callers must omit `directory` or repeat
   the repo's laptop primary clone — anything else is a 400 with no
   issue, task, or session created (issue #2903).
1. Create the tracking GitHub issue (`source/dispatch` label; body = the
   prompt + a dispatch footer). Skipped with a `warnings` entry for
   developing-today/zettel, where the pm-stack GitHub App is not installed.
2. Enqueue a repo-task/v1 queue task (`small_fix` with the canonical
   `repo-health:v1:fix:<repo>:issue:<n>` dedupe key when an issue exists,
   else `triage` with a unique `repo-health:v1:triage:<repo>:dispatch:<rand8>`
   key). The payload carries `origin: "dispatch"`, the caller identity,
   the model hint, and the directory.
3. Create the OpenCode session (directory + model when given) and send
   the prompt, prefixed with `[dispatch] Queue task #<id> · Issue <url> ·
Repo <repo>` so the session knows its tracking ids.
4. **Assign immediately**: the task row is PATCHed to `status: claimed`,
   `worker_id: dispatch-opencode`, `claimed_at` now, `lease_until` +6h,
   `progress: {lane: "opencode", session_id, issue_number, launched_by}`.
5. Comment the task/session ids on the issue; label it `queue/claimed` +
   `work/assigned`.

Before step 3, the packaged service runs `placement-record` for explicit
OpenCode Go account routes and `cline-pass` model hints. For the bare
`opencode-go` provider it reads the active OpenCode Console account, checks
that account's quota row, and pins the session to that explicit account
provider so a concurrent account switch cannot change the result. It reads
the policy shipped with the package and the quota gatherer's
`QUOTA_CURRENT_PATH` snapshot (default
`~/.local/state/pm-aggregator/quota-current.json`). A refusal is written to
the dispatcher journal verbatim and fails the pre-commit launch, so the
existing failure path cancels the queue task and records the reason on its
issue before any worktree or OpenCode session is created. The emitted
record is written to the dispatcher journal as a `placement-record: {json}`
line carrying the #4986 record fields (option, rule, pool_read_at,
supervision) — the OpenChamber dispatcher half of #4986 acceptance item 2
(#16612). The steward hard-stop registry can be wired with
`PM_DISPATCH_PLACEMENT_HARD_STOPS`, the same source the queue-claim path
consumes (#15851): a stopped pool refuses pre-commit exactly like a
monthly-guard refusal. A request with no model hint is resolved against
the dispatcher's own default route before the guard runs when
`PM_DISPATCH_PLACEMENT_DEFAULT_MODEL` ("provider/model") is configured:
the guard records that route and the session is seated on it, so the
record names the pool the launch actually draws on. With no default
configured, no-model requests stay unrecorded (a countable
`placement-guard: skipped` line in the journal), as do providers whose
pool is credential-split or otherwise unmapped.

If both fresh quota reads fail but a valid last-known monthly measurement
exists, `placement-record` records B4 reliance, writes that fallback to the
dispatcher journal, and proceeds. A fresh monthly threshold refusal still
stops the launch. If the snapshot has no valid prior measurement, the
service refuses because it cannot make a truthful B4 record.

Stage/failure semantics (design #2668): step 4's claim PATCH is the
launch's commit point. Steps before it are pre-commit — a failure
cancels the task and fails the launch. Step 5 is post-commit: the
comment and the labels are each guarded independently, a failure is
recorded on the task and (for `wait: true`) returned as a response
`warnings` entry, the remaining annotation steps still run, and the
launch itself never fails because of an annotation.

Responses: `wait: true` → `201 {task_id, session_id, issue_number|null,
queue, status: "claimed"}` after the launch. `wait: false` → `202
{task_id, issue_number|null, status: "launching"}` right after the
enqueue; steps 3–5 finish asynchronously.

If the launch fails after the enqueue, the task is cancelled via
`cancel_repo_task` and the failure is noted on the issue — the same
handling for both wait modes. For `wait: true` the response is
`502 {task_id, error}`; for `wait: false` the `202` has already been
returned, so the cancellation and the issue note are the record — a
task is never left `queued` for a session that did not launch, nor
`claimed` without a session id, nor claimed-and-running reported as
failed.

### `POST /v1/agent-wake` — start a Fleet agent run

Use this as the Message Bridge wake hook for an `agent:<name>` address.
Set the hook URL to `https://dispatch.security.cab/v1/agent-wake` and its
bearer token to the dispatch API token. The bridge sends its generic wake
event:

```json
{
  "event": "message.created",
  "address": "agent:agent-next-20-local",
  "message_ids": [42]
}
```

The endpoint starts an OpenCode session in the code checkout and sends a
fixed prompt to run `fleet agent next --agent <name>`. The agent reads the
bridge inbox through the normal intake ladder and claims the actual task;
the wake request creates no separate issue or queue task. The webhook's
summary text is ignored. A successful session start returns
`202 {agent, session_id, status: "started"}`. If sending the prompt fails,
dispatch logs the failure and leaves the session available to inspect. The
OpenCode server may have accepted the prompt before the client saw the
failure, so the session is retained and the bridge messages remain unread
for a later poll or wake.

### `POST /v1/tasks` — enqueue only

```jsonc
{
  "repo": "developing-today-forks/opencode", // required
  "title": "investigate the red build", // required
  "prompt": "…", // required ("body" accepted as an alias)
  "kind": "triage", // optional: triage|small_fix|pr_shepherd|ci_investigation
  "priority": 40, // optional, same mapping as above
  "model": "deepseek/deepseek-chat", // optional; stored as payload.model_hint only
  "issue": false, // optional; default false
  "dedupe_key": "…", // optional; default: canonical key from the
  // created issue, else a unique dispatch key
  "issue_number": 123, // optional; attach to this existing issue
  // in repo instead of creating one (see below)
}
```

Returns `201 {task_id, issue_number|null, queue}`. With `issue: true`
the issue is created first (labels `queue/queued` + `source/dispatch`)
and gets an agent-note comment naming the task id.

With `issue_number` set, no issue is created: the task attaches to
that existing issue in `repo` — the canonical dedupe key is derived
from it, and after the enqueue the issue gets the same agent-note
comment naming the task id plus the `queue/queued` and
`source/dispatch` labels. The response is `201 {task_id,
issue_number, issue_url, queue}`, where `issue_url` is
`https://github.com/<repo>/issues/<issue_number>`. `issue_number`
takes precedence over `issue` when both are sent. For
developing-today/zettel, where the GitHub App is not installed, the
attach is skipped with a `warnings` entry; the task is still enqueued
and `issue_number` is still returned.

### `GET /v1/tasks/:id` — task status (issue #5555)

Authenticated read of the queue task row dispatch (or a worker)
created: `{task_id, queue, title, status, worker_id, lane_id, repo,
kind, attempts, max_attempts, claimed_at, lease_until, created_at,
updated_at, completed_at, progress, result, last_error, dedupe_key}`.
The packet body and payload are NOT returned — this is a status
surface, not a packet dump; only the payload's `repo`/`kind` are
surfaced, and a task whose packet names a repo is readable only by
callers allowed for that repo (the same gate as the write routes).
Unknown id → `404`; non-numeric id → `400`; unauthenticated → `401`.

### `GET /v1/sessions/:id` — session status (issue #5555)

Authenticated read proxied from the OpenCode server:
`{session_id, title, directory, time}`. A session the OpenCode
server does not know → `404`; an OpenCode-side failure (server down,
auth) → `502`, never conflated with "session gone".

### Why assignment is a direct PATCH

The queue's `claim_repo_task` RPC claims the _next_ task in a queue —
it cannot claim a specific row. A dispatch launch knows exactly which
task it created and which session owns it, so it PATCHes that row
directly (the service-role key can), setting the same fields a claim
would. This is deliberate and is the only place dispatch writes task
rows outside the RPCs. One FK wrinkle: `tasks.worker_id` references
`agent.workers`, so dispatch idempotently registers its own worker row
(`dispatch-opencode`, role `build`) before the first claim PATCH.
Right after the PATCH it also calls `assign_repo_task_lane` — the lane
ledger assignment the queue workers record after claiming — reading
the lane from the progress the PATCH just set, so dispatch tasks are
indistinguishable from worker-claimed ones downstream (including
completion with an execution record).

## Auth

Every endpoint except `GET /health` requires `Authorization: Bearer …`:

- **GitHub Actions OIDC** (preferred): a JWT from
  `token.actions.githubusercontent.com`, RS256-verified against GitHub's
  JWKS (cached), `aud` = `pm-dispatch` (env `DISPATCH_OIDC_AUDIENCE`).
  The token's `repository` claim must be in the allowlist. **Grants
  mesh:** every allowlisted repo may target every allowlisted repo —
  the claim need not equal the request body's `repo`. Repos outside
  the allowlist can neither call nor be targeted. Bearer callers are
  bound only by the allowlist on the target.
  **Directory scoping (issues #2903, #2664):** every caller
  (OIDC and bearer alike) may only omit `directory` (or send a blank
  one, which resolves to the default) or use the target repo's laptop
  primary clone or a directory inside it — any other value (relative
  paths, other repos' clones, arbitrary absolute paths) is rejected
  with 400 before the issue, task, or session is created.
  See `examples/dispatch-workflow.yml`.
- **Static bearer secret**: `DISPATCH_API_TOKEN` (in the laptop's
  `~/secrets/dispatch.env`), compared in constant time — the shape a
  repo stores as a GitHub Actions secret. The vault home for the
  value by name is Bitwarden **`pm-dispatch.api-token`** (filed
  under issue #5555, verified byte-identical to the service's by
  hash): a rotation updates the vault entry and
  `~/secrets/dispatch.env` together, and then restarts
  `pm-dispatch.service` — the unit reads the env file only at
  start, so without a restart the new token is rejected and the
  old one stays valid. If `~/secrets/dispatch.env` is lost,
  restore the token from this vault item before running
  install.sh: a missing file makes the installer generate a fresh
  token, desyncing the vault copy and every client (401s) until
  they are updated to match.

The caller identity (`{type:"bearer"}` or `{type:"oidc", repository,
actor, workflow_ref}`) is recorded in the task payload.

## GitHub Actions (reusable)

Four composite actions in this repo wrap dispatch so call sites do
not hand-roll the OIDC + curl plumbing. Two are low-level primitives
that wrap the dispatch endpoints directly; the third is the
task-level entry point built on top of them, and the fourth is a
thin in-CI wrapper over that entry point:

- `.github/actions/pm-dispatch-start` ("the starter") — POSTs to
  `/v1/sessions`; outputs `task_id`, `session_id`, `issue_number`
  and `issue_url`. A `409` that names a task (a fleet worker claimed
  it before the launch could) is not a failure: the step succeeds with
  that `task_id` and an empty `session_id`, since the work runs under
  the worker that claimed it.
- `.github/actions/pm-dispatch-queue` ("the queuer") — POSTs to
  `/v1/tasks`, including the `issue` / `issue_number` inputs;
  outputs `task_id`, `issue_number` and `issue_url`.
- `.github/actions/pm-dispatch-task` ("the task action") — dispatches
  a named, recurring task (`bolt`, `palette`, `suggestions`,
  `ci-fix`, …) through the starter/queuer as `uses:` steps, using the
  prompt library bundled with the action. It contains no OIDC or HTTP
  plumbing of its own. Outputs `task_id`, `session_id`,
  `issue_number` and `issue_url`, whichever apply to the path taken.
- `.github/actions/pm-dispatch-ci-fix` ("the ci-fix wrapper") — a
  thin wrapper over the task action with `task: ci-fix` (one step,
  no logic of its own). Its ci-fix context inputs default from the
  caller's own run context, so a `ci-fix` job inside a repo's main
  CI workflow needs no `with:` block. Outputs `task_id`,
  `session_id`, `issue_number` and `issue_url`, mapped from the
  task action step.

Alongside the actions sits one reusable workflow,
`.github/workflows/pm-scheduled.yml` ("pm-scheduled", below), which
runs the scheduled tasks through the task action so per-repo
callers carry only their triggers.

Usage, pinned to `@main` so fleet call sites pick up central updates:

```yaml
jobs:
  dispatch:
    runs-on: ubuntu-latest
    permissions:
      id-token: write
      contents: read
    steps:
      - uses: developing-today/code/.github/actions/pm-dispatch-start@main
        with:
          title: "fix(widget): flaky test"
          prompt: "Fix the flaky widget test"
      - uses: developing-today/code/.github/actions/pm-dispatch-queue@main
        with:
          title: "investigate the red build"
          prompt: "…"
          issue_number: "123" # optional: attach instead of creating
```

The calling job MUST grant `permissions: id-token: write`; without
it the OIDC token-request environment is absent and the actions fail
with a clear error. `repo` defaults to the caller's repository, and
under the grants mesh any allowlisted repo may target any
allowlisted repo. See `examples/dispatch-workflow.yml` for a
complete workflow.

### Prompt sources (the primitives)

Both primitives take the prompt from one of three inputs. `prompt`
is not required at the YAML level (a composite action cannot express
one-of); the action's step enforces that one source yields text.
The sources are resolved in this order:

1. `prompt-file` — a path to a file containing the prompt, relative
   to the caller's workspace. The action reads it at runtime, so the
   calling job must check out its repo first (e.g.
   `actions/checkout`). A missing or empty file fails the step. This
   is the form scheduled workflows use to keep prompts in repo files
   instead of inline YAML strings.
2. `prompt-url` — an https URL the prompt is fetched from at
   runtime (`curl -fsS`). A fetch error or an empty body fails the
   step.
3. `prompt` — the inline prompt text.

A selected source that is missing, empty or unfetchable fails
loudly rather than falling through to a lower-priority source, and
if none of the three yields non-empty text the step fails with a
clear error. For example, with a prompt kept in the calling repo:

```yaml
steps:
  - uses: actions/checkout@v4
  - uses: developing-today/code/.github/actions/pm-dispatch-queue@main
    with:
      title: "nightly triage"
      prompt-file: "prompts/nightly-triage.md"
```

The primitives keep these overrides unchanged. The task action
below uses the same three overrides and adds its prompt library as
a fourth, final source.

### pm-dispatch-task — the task-level entry point

`.github/actions/pm-dispatch-task` is the entry point callers
should normally use. A call names a task and a target repo, and the
action supplies the prompt from its bundled library:

```yaml
jobs:
  bolt:
    runs-on: ubuntu-latest
    permissions:
      id-token: write
      contents: read
    steps:
      - uses: developing-today/code/.github/actions/pm-dispatch-task@main
        with:
          task: bolt
          repo: developing-today/code
```

Inputs: `task` (required), `repo` (default: the caller's
repository), `title`, `model`, `priority`, the prompt overrides
`prompt` / `prompt-file` / `prompt-url`, the ci-fix context inputs
below, and `default-branch` (default: the caller's repository's
default branch). `task` accepts ANY string: the name selects the
library prompt, so a future library entry works with no change to
the action. For non-ci-fix tasks an empty `title` defaults to
`Scheduled <Task> — <repo>`, and the task is dispatched through the
starter with `wait: "true"`.

#### The prompt library

The library lives in `.github/actions/pm-dispatch-task/prompts/`,
one Markdown file per task:

- `bolt.md` — one small, measurable performance improvement, with
  before/after evidence.
- `palette.md` — one micro-UX / accessibility improvement.
- `suggestions.md` — a verified code-review pass (Cleanup /
  Performance / Security / Code Health / Testing) that files at
  most 5 issues with file/line evidence.
- `ci-fix.md` — the ci-fix prompt template (see "ci-fix mode"
  below); it carries `{{workflow}}`, `{{run_id}}`, `{{run_url}}`,
  `{{branch}}`, `{{sha}}` and `{{pr}}` placeholders that the action
  substitutes from the ci-fix context inputs before dispatching.

Prompt resolution in the task action follows the primitives' order
and adds the library as the final fallback:

1. `prompt-file` (relative to the caller's workspace),
2. `prompt-url` (`curl -fsS`),
3. `prompt` (inline),
4. the library file `prompts/<task>.md`.

The first non-empty source wins. If none yields text — an unknown
task with no override — the step fails with
`no library prompt for task '<task>'`.

To add a common task: drop a `prompts/<task>.md` file into the
library in this repo, and add one step/call for it in the caller.
No change to the action itself is needed.

#### ci-fix mode (`task: ci-fix`)

`task: ci-fix` replaces the old standalone `pm-dispatch-ci-fix`
action (removed; no caller ever used it). Give the task action the
failed run's context — `workflow`, `run-id`, `run-url`, `branch`,
`sha`, and optionally `pr` — and it:

1. Resolves the prompt (normally the `ci-fix.md` library template)
   and substitutes the run-context placeholders.
2. Dedupes on the conventional tracking-issue title
   `ci-fix: <workflow> failing on <branch>`: it searches the target
   repo's open issues for that exact title.
3. Dispatches by case, with priority `high` when the failed branch
   is the repo's default branch and `normal` otherwise (unless the
   caller passes an explicit `priority`):
   - an open issue with the conventional title already exists — the
     queuer attaches a new `ci_investigation` task to that issue
     (`issue_number`), so repeat failures of the same workflow on
     the same branch do not pile up duplicate issues;
   - no such issue and the failed branch is the default branch —
     the starter runs with `wait: "true"`, creating the tracking
     issue (titled with the conventional title) and launching a
     session immediately;
   - no such issue and the failed branch is any other branch — the
     queuer runs with `issue: "true"`, queueing a
     `ci_investigation` task and creating the tracking issue.

```yaml
jobs:
  ci-fix:
    runs-on: ubuntu-latest
    permissions:
      id-token: write
      issues: read
      contents: read
    env:
      GH_TOKEN: ${{ github.token }}
    steps:
      - uses: developing-today/code/.github/actions/pm-dispatch-task@main
        with:
          task: ci-fix
          workflow: ${{ github.event.workflow_run.name }}
          run-id: ${{ github.event.workflow_run.id }}
          run-url: ${{ github.event.workflow_run.html_url }}
          branch: ${{ github.event.workflow_run.head_branch }}
          sha: ${{ github.event.workflow_run.head_sha }}
```

On top of the starter/queuer requirement (`permissions: id-token:
write`), a ci-fix calling job MUST also provide `GH_TOKEN` in the
job environment (as above) with issues read permission in the
target repo; the dedupe search fails loudly without it. The step
summary records the task, the path taken, and the dispatched task /
session / issue ids.

#### pm-dispatch-ci-fix — the in-CI wrapper

For a repo's own CI, `.github/actions/pm-dispatch-ci-fix` wraps the
call above in a single step with `task: ci-fix`. All of its context
inputs (`repo`, `workflow`, `run-id`, `run-url`, `branch`, `sha`,
`pr`) default from the calling run's own context, and all dedupe /
routing behavior stays in the task action's ci-fix mode — the
wrapper adds none. The intended shape is a `ci-fix` job inside the
repo's main CI workflow, gated on the main jobs failing and kept
from failing the workflow itself:

```yaml
jobs:
  ci-fix:
    needs: [<the main CI jobs>]
    if: failure()
    continue-on-error: true
    runs-on: ubuntu-latest
    permissions:
      id-token: write
      issues: read
      contents: read
    env:
      GH_TOKEN: ${{ github.token }}
    steps:
      - uses: developing-today/code/.github/actions/pm-dispatch-ci-fix@main
```

### pm-scheduled — the reusable scheduled workflow

`.github/workflows/pm-scheduled.yml` is the fleet's single
scheduled-agents runner: a reusable workflow (`workflow_call` +
`workflow_dispatch`) with exactly one job, `run`. Before dispatching,
the job resolves the commit SHA it is running from via OIDC
(`job_workflow_sha`) or `github.sha` (self-pinning, #15764) and checks
out `developing-today/code` at that exact SHA into `.pm-central` so
the resolver script and `./.pm-central/.github/actions/pm-dispatch-task`
run locally (#4742). A run dispatches each task in its resolved task
list through one `pm-dispatch-task` step per task (THE LIST in the
workflow: `bolt`, `palette`, `suggestions`, in that order). When the
target repo is `developing-today/code`, an additional step runs
`.github/scripts/attach-scheduled-issues-to-epic.sh` to attach created
issues to the scheduled-tasks epic. A final `always()` step writes
each task step's outputs (`task_id`, `session_id`, `issue_number`,
`issue_url` — blank when the step was skipped) to the step summary
under the repo name.

`jobs.run` declares `permissions: id-token: write`, `contents: read`,
and `issues: write` (needed for direct `workflow_dispatch` runs and
to bound reusable calls); callers must grant those same permissions:

```yaml
jobs:
  scheduled:
    uses: developing-today/code/.github/workflows/pm-scheduled.yml@main
    permissions:
      id-token: write
      contents: read
      issues: write
    with:
      schedule: ${{ github.event.schedule }}
```

Inputs (all optional strings, default `""`): `schedule` (the cron
expression that fired), `tasks` (an explicit comma-separated task
list), and `repo` (target repo; default: the caller's repository).
Resolution delegates to the shared contract-tested resolver
`.github/scripts/resolve-pm-scheduled-tasks.sh` (covered by
`.github/scripts/resolve-pm-scheduled-tasks.test.sh` and
`.github/workflows/pm-scheduled-task-resolver.yml`):

- Non-empty `tasks` input is validated and trimmed per token
  (`bolt`, `palette`, `suggestions`; empty, duplicate, unknown, or
  non-ASCII/control-character tokens fail atomically, #24053) and
  bypasses the slot table.
- Otherwise `schedule` is validated (rejecting newlines, non-ASCII /
  control characters, and option-like values, #23837/#24023) and
  whitespace-normalized before matching the slot table in
  `resolve-pm-scheduled-tasks.sh` (cron is UTC; America/Chicago / CDT
  equivalents in the script's comments):
  - Task slots → `bolt,palette`: `0 1 * * *` (code), `0 2 * * *`
    (openchamber), `0 0 * * *` (opencode), `0 5 * * *` (darwin-nix +
    dezren39), `30 13 * * *` (zettel).
  - Suggestions slots → `suggestions`: `0 13 * * *` (code 08:00),
    `0 14 * * *` (openchamber 09:00), `0 15 * * *` (opencode 10:00),
    `0 16 * * *` (darwin-nix 11:00), `0 17 * * *` (zettel 12:00),
    `0 18 * * *` (dezren39 13:00).
  - An empty or unknown printable-ASCII schedule runs all three:
    `bolt,palette,suggestions`.

To add a common task (per the workflow's header comment): add its
prompt to the pm-dispatch-task prompt library
(`.github/actions/pm-dispatch-task/prompts/<task>.md`) and add one
step for it to THE LIST in `pm-scheduled.yml` — no caller changes.
Add a cron line to a repo's `agents.yml` only if the task needs a
time that repo doesn't already trigger.

#### Design note

Every call carries `repo` and `task` explicitly, and the prompt
library is central (it lives with the action in this repo, not in
the callers). Because of that, repo- or time-based filtering — for
example "only run `suggestions` on repos X and Y", or "skip `bolt`
overnight" — can later be added inside the task action without
touching any caller.

## Configuration (env)

| Name                                              | Default                                     | Notes                                                                                                                 |
| ------------------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `DISPATCH_HOSTS`                                  | `127.0.0.1`                                 | install.sh renders loopback + the laptop tailnet IP                                                                   |
| `DISPATCH_PORT`                                   | `4879`                                      |                                                                                                                       |
| `DISPATCH_BUILD_VERSION`                          | `dev`                                       | fallback: set by install.sh to the deployed commit; managed: pinned by the Nix package wrapper to `nix-<source-hash>` |
| `DISPATCH_API_TOKEN`                              | —                                           | from `~/secrets/dispatch.env`                                                                                         |
| `DISPATCH_OIDC_AUDIENCE`                          | `pm-dispatch`                               |                                                                                                                       |
| `DISPATCH_REPO_ALLOWLIST`                         | the six fleet repos                         |                                                                                                                       |
| `QUEUE_BROKER_URL`                                | `http://100.99.113.103:4801`                | rendered by install.sh (the laptop queue broker, #9028)                                                               |
| `QUEUE_BROKER_TOKEN_FILE`                         | `~/.config/queue-broker/token`              | the broker token stays in its own file; dispatch holds no database credential (#9028)                                 |
| `QUEUE_BROKER_TOKEN`                              | —                                           | inline token override; wins over the token file                                                                       |
| `OPENCODE_URL`                                    | `http://127.0.0.1:13420`                    | laptop standing server                                                                                                |
| `OPENCODE_AUTH_FILE`                              | `~/.local/state/opencode/service-prod.json` | password read at runtime, never logged                                                                                |
| `GITHUB_APP_ID` / `GITHUB_APP_PRIVATE_KEY_BASE64` | —                                           | rendered by install.sh from `~/secrets/pm-stack.sops.yaml`                                                            |

GitHub issue creation uses the pm-stack GitHub App (installed on
developing-today/code and dezren39/darwin-nix — **not** on
developing-today-forks/opencode, developing-today-forks/openchamber,
developing-today/zettel or dezren39/dezren39, where issue creation is
skipped with a warning; APP_INSTALLED_REPOS in src/config.ts is the
list of record).
If the app route is unusable, the laptop's
authenticated `gh` CLI is the fallback; if both fail, the request
proceeds without an issue and says so in `warnings` (for `/v1/tasks`
with `issue: true`, same behavior).

## Deploy

On the laptop, the unit lifecycle belongs to the NixOS pm-stack
module: `nixos-rebuild switch` deploys the module's
`pm-dispatch.service`, which runs from the primary checkout — so a
`git pull` in `~/git/code` (kept current by pm-git-sync) plus a
switch is the whole deploy, and home-manager renames the old
hand-installed unit to `*.backup`. The module does NOT render env
files: `~/pm-stack/dispatch/.env` and `~/secrets/dispatch.env`
are still produced by install.sh, below.

Fallback (no switch): on the laptop, from the primary checkout at
latest `main`:

```sh
cd ~/git/code && git pull
bash pm-stack/dispatch/install.sh
```

install.sh copies the tree to `~/pm-stack/dispatch`, renders `.env`
from the sops file (GitHub App material) plus the queue broker
URL, ensures `~/secrets/dispatch.env` exists (generating
`DISPATCH_API_TOKEN` if absent — value never printed), installs
`pm-stack/systemd/pm-dispatch.service` as a user unit, restarts only on
change, and fails loudly unless `/health` reports the deployed build
version. On `amd` that unit-install step is superseded by the
NixOS module; the env rendering is not. Concretely (#23342): when
`~/.config/systemd/user/pm-dispatch.service` is a symlink (the
Home Manager link into the Nix store), install.sh treats the unit
as Nix-managed — it never copies the hand-written unit through the
symlink and never runs `systemctl --user enable`. The managed unit
runs the Nix package (`pkgs/pm-dispatch`), whose wrapper pins
`DISPATCH_BUILD_VERSION` to `nix-<source-hash>`, so install.sh does
not copy the source tree or claim a checkout change as deployed:
it renders `.env` (without a build-version line) and restarts only
when runtime env inputs (tailnet address, SOPS file, operator
secrets) change, and a source-only change prints that a
NixOS/Home Manager activation is required to update the running
app. The health gate accepts the package version `/health`
reports as authoritative and never compares it to the checkout
commit. On a fallback host (regular or absent unit
file) it installs and enables the hand-written unit as before.
Both modes are covered by `test/install-managed-unit.sh`.

## Public reachability

Done (2026-10-30): the existing remotely-managed Cloudflare tunnel
**amd-6-pm-stack** maps `dispatch.security.cab` →
`http://localhost:4879`, so GitHub Actions (runners are outside the
tailnet) can reach the service and use either auth form — OIDC is
verified end to end against that hostname. Tailnet callers (the
laptop itself, other fleet machines) can also call the loopback /
tailnet binds directly. The tunnel connector itself is the
`pm-tunnel` unit, declared by the same NixOS pm-stack module.

### Dispatch edge recovery

A public HTTP 530 with Cloudflare error 1033 means the edge cannot route
to the tunnel. On the laptop the NixOS watchdog checks the dispatch
hostname when its socket is enabled and the tunnel edge URL is configured.
The anonymous GET carries no broker credentials. Three consecutive failed
cycles restart the tunnel once. The external dispatch probe still reports
any failure to reach both the read and write paths.

After activating the updated NixOS configuration, run the following as the
service owner on the laptop. Keep the service logs on the host.

```sh
systemctl --user is-active pm-dispatch.socket pm-tunnel.service pm-tunnel-watchdog.timer
journalctl --user -u pm-tunnel-watchdog -u pm-tunnel --since '15 minutes ago' --no-pager
curl -q -fsS -o /dev/null -w 'origin %{http_code}\n' http://127.0.0.1:4879/health
curl -q -fsS -o /dev/null -w 'connector %{http_code}\n' http://127.0.0.1:20242/ready
systemctl --user start pm-tunnel-watchdog.service
```

Check the socket and dispatch service first if the origin fails. If the
connector stays down, restore laptop connectivity and check the tunnel
unit's journal for DNS, registration, or network errors. If only the public
path fails after a restart, verify the dispatch hostname's ingress on
`amd-6-pm-stack`. Run `dispatch-health-probe.yml` on `main` from GitHub
Actions after recovery and retain the run URL showing both HTTP 200 and 401.
Then rerun the affected dispatch consumer. A healthy loopback check alone
does not prove public recovery.

## Tests

```sh
bun test        # auth (bearer + stubbed-JWKS OIDC + repo binding),
                # priority mapping, model parsing, validation, packets
bunx tsc --noEmit
```

## Process intervals

While the dispatch server is running (`pm-stack/dispatch/src/server.ts`),
`startWorktreeSweep()` runs an in-process worktree cleanup sweep (`sweepWorktrees()`,
unref'd so it does not keep the process alive) immediately at startup and on a
recurring interval configured by `PM_DISPATCH_WORKTREE_SWEEP_SECONDS` in
`pm-stack/dispatch/src/config.ts` (default `900` seconds; accepts an integer from `1` to
`2147483`, or `off` to disable the timer, when `PM_DISPATCH_WORKTREE_ROOT` is set).
Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(Surface 6) in the same pass whenever this interval or default changes.

## Scheduled CI coverage

In addition to the in-process worktree sweep above (Surface 6), two scheduled GitHub Actions workflows monitor and test `pm-stack/dispatch` and are tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4):

- [`.github/workflows/dispatch-health-probe.yml`](../../.github/workflows/dispatch-health-probe.yml) runs every 30 minutes (`*/30 * * * *` UTC) and on `workflow_dispatch` (`concurrency.cancel-in-progress: false`, `timeout-minutes: 10`). From GitHub-hosted runners outside the host, it probes `GET https://dispatch.security.cab/health` (expecting HTTP `200`) and unauthenticated `POST https://dispatch.security.cab/v1/sessions` (expecting HTTP `401` rather than an edge `502`) across up to 3 attempts, opening or recovering an alert issue labeled `meta/dispatch-probe`.
- [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch` (no `push` or `pull_request` trigger). Its `test` job (`timeout-minutes: 20`) installs dispatch dependencies (`Install dispatch dependencies`), runs `bun test` in `pm-stack/dispatch` (`Test dispatch`), and runs `bun test ./test/session_idempotency_http.integration.ts` in a fresh Bun process (`Test dispatch session idempotency HTTP`).

Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass whenever these scheduled workflow cadences or targets change.
