# fleet actions

Live short-lived exec sessions inside GitHub Actions runners
(#13774), coordinator-handed-off. A seat opens a session at the
queue broker (the coordinator), dispatches the `fleet-exec.yml`
workflow in `dezren39/fleet`, and binds the resulting run — the
**handoff** is the session handle plus the portable
`OWNER/REPO#RUN_ID` form and the run attempt. Commands then run
on the runner with their IO streamed back through the broker;
files leave through the workflow artifact and, when configured,
R2. Nothing connection-shaped is ever printed: the workflow
inputs carry only the handle and non-secret parameters, and the
runner proves its run membership to the broker with the job's
GitHub OIDC token, verified against GitHub's JWKS with its
`repository`, `job_workflow_ref`, `run_id` and `run_attempt`
claims bound to the session row.

## The lease

Every session carries two clocks, both enforced by the broker
and by the runner-side agent (which exits at expiry even if
partitioned from the broker):

- the **lease** — set by `start --timeout`, required, no default;
  renewable through the coordinator, clamped at the max;
- the **max lifespan** — `--max-lifespan`, default 30 min,
  ceiling 2 h (the fleet leg cap). Past it, only an **extension**
  helps, and extensions are tiered (#13774 design amendment):
  `exec extend` asks past the max and the broker evaluates the
  tier from the session's extension count and cumulative granted
  seconds. **Tier 1** — the first extension within the auto caps
  (single ask ≤ 30 min, cumulative ≤ 60 min) is granted by the
  broker itself; Drew is only notified (source
  `fleet-actions-exec`). **Tier 2** — the second extension pends
  under a 10-minute deny window: the push states it approves
  itself at window end unless Drew denies it. **Tier 3** — a
  third extension, an oversized ask, or one past the cumulative
  cap needs Drew's manual approval: the broker raises a
  needs-drew alert and the answer returns through `exec decide`;
  approval adds up to +30 min to the max and the lease. While a
  request pends the session holds a 300 s grace past its lease
  (a tier-2 request runs to its window end plus the grace).

## Commands

For `start` and `once`, an explicit `--repo` pins the workflow host.
The default workflow for `--target-repo developing-today/code` runs on
`developing-today/fleet`. Other targets, a custom workflow name or an
explicit workflow ref default to `dezren39/fleet`. A rejected dispatch
ends the attempt on that host. There is no retry under another identity.

Automatic reuse requires the same host, workflow, target checkout,
workflow and target refs, broker, task context and log visibility.
Use an explicit handle for a session recorded before scope tracking.

- `fleet actions exec start [--repo OWNER/REPO] --timeout S
[--max-lifespan S] [--workflow FILE] [--ref R]
[--target-repo OWNER/REPO] [--context TEXT] [--hide-logs]
[--detach] [--broker-url URL]` — open, claim
  (the #13765 coordinator claim is attempted first; while those
  verbs are not live the session proceeds on the singular path
  and the output names it via `placement_path`), dispatch, bind,
  print the handoff, then attach unless `--detach`. `--repo` is
  the workflow host repo; sessions are
  recorded in the local store under the state dir so the
  portable form resolves later.
- `fleet actions exec run <ref> [--timeout S] -- <command...>` —
  enqueue one command, stream its output, exit with its code.
- `fleet actions exec once [--repo OWNER/REPO] [--target-repo
OWNER/REPO] [--lease S] [--max-lifespan S] [--timeout S]
[--broker-url URL] [--context TEXT] [--hide-logs] [--close] --
<command...>` — the one-shot sugar: find a live session for
  `--repo` in the local store or start one (same coordinator
  claim, same handoff), run one command, exit with its code.
  Defaults: `--lease 1800`,
  `--max-lifespan 1800`, `--timeout 600`. The session stays open
  for the next `once` unless `--close`.
- `fleet actions exec attach <ref>` / `watch <ref>` — stream the
  session's IO after handoff; `watch` also reports the run and
  session status.
- `fleet actions exec renew <ref> --timeout S` — extend the
  lease within the max.
- `fleet actions exec extend <ref> [--minutes M] [--reason T]` —
  request the emergency extension (raises the alert).
- `fleet actions exec decide <ref> --approve|--deny` — record
  Drew's answer.
- `fleet actions exec close <ref>` — close the session.
- `fleet actions agent …` — the runner half, invoked by the
  `fleet-exec-session` composite action in `dezren39/fleet`: it
  registers with the OIDC token, long-polls the broker, executes
  commands in the workdir, streams IO back, installs
  `fleet-exec-put` on the session PATH, and enforces the lease
  locally.
- `fleet actions put <file>` — the egress helper: copy the file
  into the session outbox (`FLEET_EXEC_OUTBOX`, uploaded as the run's
  `fleet-exec-out` artifact) and, when the workflow populated the R2
  egress variables from masked repo secrets, PUT it to R2 under
  `fleet-exec/<handle>/` with a SigV4 signature.

## Passing commands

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

## Environment variables

- `FLEET_ACTIONS_EXEC_BROKER_URL` — fallback broker URL when
  `--broker-url` is omitted (default `https://exec.security.cab`).
- `FLEET_SEAT` — overrides the seat identity recorded on session open
  (defaults to `<USER>@<HOSTNAME>`).
- `FLEET_EXEC_OUTBOX` — session outbox directory injected by
  `fleet actions agent` and required by `fleet actions put`
  (`fleet-exec-put`).
- `FLEET_EXEC_HANDLE` — session handle injected by `fleet actions agent`
  for R2 key prefixing (defaults to `session` if unset).
- `FLEET_EXEC_R2_ACCESS_KEY_ID`, `FLEET_EXEC_R2_SECRET_ACCESS_KEY`,
  `FLEET_EXEC_R2_ENDPOINT`, `FLEET_EXEC_R2_BUCKET` — optional R2
  egress credentials read by `fleet actions put`.

## Log visibility

The agent echoes command IO to its own stdout by default, so it
lands in the public Actions run log; `start --hide-logs` turns
the echo off. Either way the broker is the transport — its IO
chunk store is the cache of record — and the seat's `run`,
`attach` and `watch` read from it. The OIDC token and the R2
credentials are never written to any log; the log audit is part
of the mode's acceptance bar.

## The broker surface

The verbs live in `crates/fleet-queue/src/turso_queue/
actions_exec.rs` beside placement's: `/actions-exec-open`,
`-bind`, `-command`, `-stream`, `-renew`, `-extend-request`,
`-extend-decide`, `-close` (seat side, broker token) and
`/actions-exec-register`, `-poll`, `-io`, `-result` (agent side,
OIDC through the public door at `exec.security.cab`, which is
path-scoped to these verbs). Session state lives in the
`actions_exec_sessions` / `actions_exec_commands` /
`actions_exec_io` tables; every transition is a conditional
UPDATE, so two actors racing a session resolve to exactly one
winner.

The hosted Worker serves the same surface as a peer door
(#18230, `pkgs/fleet/hosted-worker/src/actions-exec.ts`): the
seat verbs ride the queue door as `POST
/v1/queue/actions-exec-<verb>` behind the tenancy pipeline, and
the agent verbs sit at the Worker root — a seat dispatching
through the hosted door names the Worker as `--broker-url`, and
the runner's OIDC JWT (the `X-Agent-Token` header, never the
body) is verified and bound to the session row exactly as at the
native broker. Session state lives in the same three tables in
the queue door's D1 database, created lazily by the door's own
store. Two named divergences: the extension alert raise fires
only when the deployment configures the PM alerts intake (the
intake itself is still laptop-hosted), and the signed decide
form (#14043 S1) refuses as unavailable until the apply key is
installed as a Worker secret — seat decides are unaffected.
