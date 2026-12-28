# fleet laptop-agent

`fleet laptop-agent` is the client for the laptop-agent daemon — the Python service on the laptop at `100.99.113.103:4799`. The client speaks HTTP JSON to it; the token is the laptop-agent token file (`~/tools/laptop-agent-token`), read per request and sent as `X-Agent-Token` on the direct legs; on the broker leg the token rides in the framed request's named token file instead. The domain's argv0 alias is `laptop-agent` itself.

See also [fleet proxy](proxy.md) and [fleet shell](shell.md).

Help: a help token anywhere before the `--` separator — and not swallowed as an option's value — prints the domain's shared USAGE and exits 0, before any transport is touched: `poll --help` asks for help; it does not poll a job named `--help` (#13175).

## Shared behaviour (all verbs)

Strict parsing: anything unaccounted for is a usage error (exit 2) before any transport is touched. Job ids are restricted to the characters the daemon mints (`[A-Za-z0-9_-]`), because a job id goes into a URL path.

Each call gets a fresh **trip id** (sent as the `X-Trip-Id` header on HTTP legs / the `trip` field on the broker leg, and used for exec cancellation and log correlation). The default call deadline is **660 s**, overridable via `LAPTOP_AGENT_DEADLINE_S`. Failures print `laptop-agent: <error>` and exit 1, except the timeout and usage cases noted per verb.

### The transport ladder

Every verb's call goes down a **ladder**, in order (four legs off-laptop, or five when the direct `tailscale-local` leg is enabled); the first leg that answers wins, and when an earlier leg failed the client prints one line: `laptop-agent: note: answered by <leg> after <legs> failed`.

1. **Broker** — the warm session-broker socket (default `~/.cache/laptop-agent/broker.sock`): the framed protocol (8-byte big-endian length + JSON `{method, path, body, trip}`; reply framed the same way, `{status, body}`). Absent when no socket file exists.
2. **Local Tailscale (`tailscale-local`, conditional)** — enabled automatically when `FLEET_LOCATION=laptop` (or `[host] location = "laptop"` in `fleet.toml`) or when the local host physically owns `100.99.113.103:4799`. Dials `100.99.113.103:4799` directly without the egress CONNECT proxy, using the same `LAPTOP_AGENT_TLS_*` posture as the proxied Tailscale leg. Also included in `fleet http`'s HTTP-only ladder.
3. **Cloudflare** — TLS through the egress proxy to the tunnel hostname, with the Access service token resolved by name (secret name `cloudflare.access-laptop-agent`) _only when this leg is tried_, so a healthy broker never pays for the resolution; a resolution failure is cached 60 s.
4. **Tailscale** — HTTP CONNECT through the egress proxy at port **3130** to `100.99.113.103:4799`. With `LAPTOP_AGENT_TLS_TRUST_STORE` set, the tunnel carries TLS validated against that trust store (fail closed; `LAPTOP_AGENT_TLS_BREAK_GLASS=laptop-agent` is the named override). Setting `LAPTOP_AGENT_TLS_CLIENT_CERT_FILE` and `LAPTOP_AGENT_TLS_CLIENT_KEY_FILE` together also presents this host's `broker-client` leaf on that handshake (BT-6), so the daemon can log who is calling; setting only one, or either without TLS, makes the leg absent. The `X-Agent-Token` is still required either way. On the daemon side, setting `LAPTOP_AGENT_TLS_CLIENT_TRUST_STORE` to a BT-2 trust store directory (alongside `LAPTOP_AGENT_TLS_CERT_FILE` and `LAPTOP_AGENT_TLS_KEY_FILE`) turns on Phase 2: the daemon verifies an optional client certificate against the store's active classical anchors, drops a verified leaf that fails the `broker-client` SAN profile, and logs one `BT-6 client identity pairing cert_sha256=… token_sha256=… precheck=…` line per request, hashes only. An unusable store (missing, no active bundle, drifted from its manifest) stops the daemon at startup with exit 3.
5. **SSH** — the daemon's surfaces (`/health`, `/exec`, `/jobs`) re-run as shell commands over `~/tools/laptop-ssh-real.sh`, for when the daemon itself is down. It owns `sshfb-` jobs, spooled on the laptop under `~/.local/state/laptop-agent/sshfb-jobs/`. `LAPTOP_AGENT_NO_SSH_FALLBACK` turns it off.

**SSH-owned jobs:** requests for `/jobs/sshfb-*` (including poll query parameters and `/kill`) go only to SSH, even after the daemon or broker recovers. If SSH is missing, disabled, or fails, the call errors without consulting unrelated HTTP job stores. Collection requests (`/jobs`) and other job IDs keep the normal ladder. The HTTP-only `fleet http` surface cannot access SSH-owned jobs and fails clearly rather than looking them up in the daemon.

When the SSH leg answers a call, the client prints `fleet: form T3 ssh/fleet` on stderr, once per process (#15419). Under the route-form matrix (#13717) a call served this way is tier T3, not T2, and the line says so in the words the other forms announce themselves with. Calls answered by an HTTP leg print nothing.

**New callers:** use [`fleet http`](laptop-route-forms.md) for the same verbs over HTTP legs only (it can never become SSH), or `fleet laptop exec` (tier 0) to let Fleet choose the form. `fleet laptop-agent` stays for existing callers. No `fleet connect --method` wrapper is planned (#10356 section 2).

**Primary-checkout guard (`guard.rs`, #10095):** `exec`, `run`, and `exec-batch` check each command's `--cwd` and words locally before sending anything. A job whose working directory resolves inside a primary checkout (a repository root with a `.git` directory rather than a linked worktree's `.git` file), or a mutating `git` subcommand (`add`, `am`, `apply`, `branch`, `checkout`, `cherry-pick`, `clean`, `commit`, `gc`, `merge`, `mv`, `pull`, `push`, `rebase`, `reset`, `restore`, `revert`, `rm`, `stash`, `switch`, `tag`, `update-ref`, `worktree`) targeting one, is refused with exit 1 unless `LAPTOP_AGENT_PRIMARY_OK=1` is set.

**Context propagation (`FLEET_CTX_*`, #14188):** command specs sent by `exec`, `run`, and `exec-batch` carry the caller's `FLEET_CTX_*` environment record (such as `FLEET_CTX_ID` and `FLEET_CTX_TASK_ID`) in the spec's `env` map. The daemon merges it into the job's environment and records it in the spool, and the SSH fallback leg exports the same variables on the remote command line.

**Replay rules:** each leg classifies its failures as **absent** (not configured here), **unsent** (failed before the request was written), or **sent** (failed after). A request may fall through to the next leg freely when absent/unsent, but a _sent_ failure replays only for idempotent calls — non-idempotent calls (`exec`, `run` submits) are never replayed on a leg that may already have sent them, so a submitted job or an exec is never duplicated by the ladder.

The USAGE block (printed only inside error messages) is:

```
usage: fleet laptop-agent <command>
  health
  jobs
  kill JOB
  exec-batch FILE.json
  exec [--cwd DIR] [--timeout SECS] [--shell] -- CMD...
  run  [--cwd DIR] [--timeout SECS] [--shell] -- CMD...
  poll JOB [--wait SECS]
  fetch [--chunk BYTES] REMOTE_PATH LOCAL_PATH
```

## fleet laptop-agent health

```
fleet laptop-agent health
```

| Flag | Argument | Default | Meaning                                                             |
| ---- | -------- | ------- | ------------------------------------------------------------------- |
| —    | —        | —       | Takes no arguments. Any trailing argument is a usage error, exit 2. |

### Behaviour

Issues `GET /health` to the daemon (via the ladder) and prints the daemon's health JSON verbatim.

### Exit codes

- `0` — the daemon answered.
- `1` — no leg answered.
- `2` — usage.

### Example

```console
$ fleet laptop-agent health
```

Prints the daemon's health JSON.

## fleet laptop-agent exec

```
fleet laptop-agent exec [--cwd DIR] [--timeout SECS] [--shell] -- CMD...
```

| Flag        | Argument | Default        | Meaning                                                                                                                  |
| ----------- | -------- | -------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `--cwd`     | `DIR`    | daemon default | Working directory for the command (sent as the spec's `cwd`).                                                            |
| `--timeout` | `SECS`   | `120`          | Daemon-side timeout in seconds. Must be positive. The client deadline is timeout + 15 s transport grace.                 |
| `--shell`   | —        | off            | Run the joined command string as a shell command (`{cwd, shell: "cmd string"}`) instead of an argv spec (`{cwd, argv}`). |
| `--`        | —        | required       | Separator; everything after it is the command. No command is a usage error ("no command given (use -- cmd...)").         |

### Behaviour

**Synchronous** run: `POST /exec` with body `{cmds: [spec], timeout_s}`. Prints the first result's stdout to stdout and stderr to stderr, and returns the command's own exit code. Output capture is capped at **1 MiB per stream** (tail kept) with a truncation warning on stderr. On client-deadline expiry it best-effort cancels by trip (`POST /exec/<trip>/cancel`, 3 s budget) and exits **124**; a daemon-reported timeout also exits 124. `exec` is non-idempotent for the ladder: it is never replayed after a sent failure.

### Exit codes

- The command's own exit code.
- `1` — transport failure.
- `2` — usage.
- `124` — timeout (client deadline or daemon-reported).

### Example

```console
$ fleet laptop-agent exec --timeout 300 -- cargo build
```

Runs `cargo build` synchronously on the laptop with a 300 s timeout and returns its exit code.

## fleet laptop-agent exec-batch

```
fleet laptop-agent exec-batch FILE.json
```

| Flag | Argument    | Default | Meaning                                                                                                       |
| ---- | ----------- | ------- | ------------------------------------------------------------------------------------------------------------- |
| —    | `FILE.json` | —       | Exactly one positional: the batch file. Zero or two positionals, or a leading dash, is a usage error, exit 2. |

### Behaviour

**Synchronous** batch run: the file is a JSON object — the same body `exec` posts — `{cmds: [spec, …], timeout_s}`, with `timeout_s` defaulting to 120 when absent. Each spec is an `exec` command spec (`{cwd, argv}` or `{cwd, shell}`). Before anything is sent, every command's `cwd`/words pass the job guard; a guard rejection, an unreadable file, or invalid JSON (the file must contain a JSON object, `cmds` must be an array, `timeout_s` a whole number) exits 1 with nothing sent. The file body is then posted unchanged as one `POST /exec`, and the daemon's reply renders as pretty JSON. A result truncated at the **1 MiB per stream** capture cap (tail kept) warns once per truncated result on stderr. On client-deadline expiry (timeout + 15 s transport grace) it best-effort cancels by trip and exits **124**.

### Exit codes

- The worst per-command outcome: an error counts `1`, a timeout `124`, otherwise the largest per-command exit code.
- `1` — transport failure, guard rejection, or an unreadable/invalid batch file.
- `2` — usage.
- `124` — client-deadline timeout.

### Example

```console
$ fleet laptop-agent exec-batch batch.json
```

Runs every command in `batch.json` synchronously on the laptop as one request and prints the daemon's reply as pretty JSON.

## fleet laptop-agent run

```
fleet laptop-agent run [--cwd DIR] [--timeout SECS] [--shell] -- CMD...
```

| Flag        | Argument | Default        | Meaning                                                                                                                                             |
| ----------- | -------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--cwd`     | `DIR`    | daemon default | Working directory for the job.                                                                                                                      |
| `--shell`   | —        | off            | Run the joined command string as a shell command instead of an argv spec.                                                                           |
| `--`        | —        | required       | Separator; everything after it is the command.                                                                                                      |
| `--timeout` | `SECS`   | 120 (ignored)  | Accepted for Python-CLI compatibility and ignored: detached jobs have no client-side timeout; use `poll --wait` to bound waiting. Must be positive. |

### Behaviour

**Detached** submit: `POST /jobs`. Prints the returned `job_id` and exits 0. Follow up with `poll`. `run` is non-idempotent for the ladder: it is never replayed after a sent failure. A passed `--timeout` is not sent to the daemon and does not change the fixed submit deadline, matching the legacy Python client.

### Exit codes

- `0` — job submitted, `job_id` printed.
- `1` — transport failure.
- `2` — usage.

### Example

```console
$ fleet laptop-agent run -- ./long-build.sh
job_…
```

Submits a detached job and prints its job id.

## fleet laptop-agent poll

```
fleet laptop-agent poll JOB [--wait SECS]
```

| Flag               | Argument | Default  | Meaning                                                  |
| ------------------ | -------- | -------- | -------------------------------------------------------- |
| `JOB` (positional) | job id   | required | Job id (`[A-Za-z0-9_-]` only).                           |
| `--wait`           | `SECS`   | —        | How long to keep polling before reporting still-running. |

### Behaviour

Incremental output streaming: `GET /jobs/<job>?out_off=N&err_off=M&wait_s=50`. The server holds the request for at most `wait_s` seconds (capped at 50), returning sooner when output changes or the job completes. The client persists per-job output offsets in a local offsets file (`<job>.json` in the laptop-agent state dir), sends them on each poll, appends only the new stdout/stderr, and saves the returned `out_next`/`err_next`. It waits for output or completion, with completion reported within about a second for quiet jobs (bounded by 10 s), until the wait deadline passes, printing `still running` and returning **0** (still-running is not a failure). A reply without offsets is an error, exit 1.

### Exit codes

- The job's exit code, once the job is done.
- `0` — still running at the wait deadline.
- `1` — transport failure, or a reply without offsets.
- `2` — usage.

### Example

```console
$ fleet laptop-agent poll job_… --wait 600
```

Streams new output as soon as the server observes it (up to a 10 s quiet-job wait) for up to 600 s, then returns the job's exit code (or 0 with "still running").

## fleet laptop-agent jobs

```
fleet laptop-agent jobs
```

| Flag | Argument | Default | Meaning                                                                        |
| ---- | -------- | ------- | ------------------------------------------------------------------------------ |
| —    | —        | —       | Takes no arguments. Any trailing argument is an unknown-command error, exit 2. |

### Behaviour

Issues `GET /jobs` and prints the job list pretty-printed.

### Exit codes

- `0` — ok.
- `1` — transport failure.
- `2` — usage.

### Example

```console
$ fleet laptop-agent jobs
```

Prints the daemon's job list as pretty JSON.

## fleet laptop-agent kill

```
fleet laptop-agent kill JOB
```

| Flag               | Argument | Default  | Meaning                                    |
| ------------------ | -------- | -------- | ------------------------------------------ |
| `JOB` (positional) | job id   | required | Exactly one job id (`[A-Za-z0-9_-]` only). |

### Behaviour

Issues `POST /jobs/<job>/kill` with `{}` and prints the reply.

### Exit codes

- `0` — ok.
- `1` — transport failure.
- `2` — usage.

### Example

```console
$ fleet laptop-agent kill job_…
```

Kills the named job and prints the daemon's reply.

## fleet laptop-agent fetch

```
fleet laptop-agent fetch [--chunk BYTES] REMOTE_PATH LOCAL_PATH
```

| Flag                       | Argument | Default           | Meaning                                                                                                                                                    |
| -------------------------- | -------- | ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--chunk`                  | `BYTES`  | `1048576` (1 MiB) | Range size for the pull, `1..=1048576` (the daemon caps one request at 1 MiB). May appear anywhere among the words, as `--chunk BYTES` or `--chunk=BYTES`. |
| `REMOTE_PATH` (positional) | path     | required          | File path on the laptop.                                                                                                                                   |
| `LOCAL_PATH` (positional)  | path     | required          | Destination path on this host.                                                                                                                             |

### Behaviour

Hash-checked copy with resume. First it sizes and hashes the remote file _on the laptop_ (`wc -c` and `shasum -a 256` through `/exec`). An existing destination is resumed from its current size — only the missing tail is pulled, in raw ranges of `--chunk` bytes (1 MiB by default) via `GET /file?path=…&off=…&len=<chunk>` — and a destination longer than the remote file is refused, never appended to. The SHA-256 of the complete file (existing prefix + downloaded tail) is verified against the remote hash before anything is appended — a mismatch writes nothing and exits 1. On success it prints the legacy receipt: `fetched N bytes from REMOTE -> LOCAL in T round trip(s)`, with `(resumed from offset K)` when a partial destination was continued.

### Exit codes

- `0` — ok, hash verified and destination written.
- `1` — transport failure, or a SHA-256 mismatch (nothing written).
- `2` — usage.

### Example

```console
$ fleet laptop-agent fetch /home/user/build/result.tar ./result.tar
```

Copies the file in 1 MiB ranges and writes it locally only after its SHA-256 matches the remote hash.
