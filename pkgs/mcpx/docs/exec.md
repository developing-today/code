# exec and artifacts

> A script produced a screenshot. Who gets it, and what does it cost them?

---

## The thing that was wrong

`mcpx exec` ran the script in the CLI process. The CLI generated the client,
spawned deno, and the script called back into the daemon over its socket. That
is the right arrangement for a person at a terminal — the script owns stdout,
reads real standard input, and a relative path in it means what it means on
the command line.

It is the only arrangement, and that was the problem. Two callers could not
use it at all:

- The **opencode plugin** holds a unix socket and nothing else. It has no mcpx
  binary to spawn. It could list tools, call one, read the log — and could not
  run a script, which is the thing mcpx exists for.
- A **daemon on another machine** could not be asked to run one. The servers
  are over there; the script ran over here and reached across the network for
  every single call.

So `POST /v1/exec`: the daemon runs the script. The generated client it writes
points at the daemon's own socket, so the calls that used to cross a network
now cross a socket, and a caller with no binary has one request to make.

The refactor that made that safe is `internal/execsvc`. Two implementations of
"run a script" would be two sets of bugs and a script that behaves differently
depending on who asked — which is exactly what this whole feature is trying to
stop. There is one.

### Why the CLI still builds its own runner options

`execsvc.Run` is the wire entry point: everything arrives as `ExecOptions` and
nothing is inherited from a terminal that is not there.

`execsvc.RunWith` takes runner options the caller assembled. The CLI uses it,
because `mcpx run` genuinely has more knobs than `/v1/exec` does — launcher
templates, five injection phases, `--keep`, a typecheck mode, placeholder
files — and flattening all of that into the wire type would make the wire type
a mirror of one command's flag list.

What must not be duplicated is everything _after_ the process starts: which
frames are produced, how artifacts are reconciled, when media is intercepted,
how delivery is applied. That is all in `RunWith`, and it is the same code for
both. Hooks the caller already set are chained rather than replaced, so the
CLI keeps rendering logs to a terminal while the service collects the same
records for the result.

## Where a script runs

`exec.where` is `auto`, `local` or `remote`, spelled `--local` and `--remote`
at the command line.

Auto runs locally when the daemon is on this machine and on the daemon when it
is not. That is the rule that makes the common case right without anyone
choosing: a person gets a terminal-shaped run, and a configured remote
endpoint gets a remote one, because running locally against a remote daemon
means every call crosses the network and every file the script writes lands on
the wrong side.

`--local` against a remote endpoint is **refused** rather than attempted. It
does work, in the sense that the script runs and the calls succeed; it just
quietly produces a different artifact story, and saying so beats a subtly
different result.

A remote run sends the script's _text_, not its path. A path would mean the
daemon's filesystem, and somebody typing `mcpx run ./report.ts --remote` means
the file in front of them. The consequence is that relative imports do not
survive the trip: the daemon writes the text to its own disk, and a sibling
module is not beside it. `--export` does survive, because the launcher imports
the written file and calls the named export there.

That is the default, not the only form. `--remote-file` sends the script's
_name_ instead — the `file:` form of the request — and the daemon resolves it
on its own script search path. Resolution is one rule for every surface
(#2168): the shared `internal/scriptresolve` package searches the same
directories the CLI searches (`.config/mcpx/scripts` then `.mcpx/scripts`,
from the working directory up, then the user directory, with the
`paths.scripts` setting spliced at its `null`), tries the same extensions
(`.ts`, `.mts`, `.js`, `.mjs`), and a miss is an error naming every directory
searched. So `POST /v1/exec {"file": "report"}` finds `report.ts` on the
daemon's search path, and a caller with no mcpx binary can name a script the
same way a person at a terminal does. `paths.scripts` is one setting shared
by both sides — the daemon resolves it from its own configuration file and
environment; there is no daemon-specific variant. On a daemon-resolved run
`--export` works as it does locally, because the daemon's launcher imports
the real file it resolved.

Every flag that shapes the program travels with it: `--env`, `--typecheck`,
`--launcher`/`--no-launcher`, `--allow-repeat`, `--no-capture-console`,
`--export`, and the five phases (`--before`, `--prefix`, `--suffix`,
`--on-success`, `--on-error`). The CLI resolves them -- reading any file a
phase or launcher names on _its_ side -- and sends source, so the daemon runs
the program that would have run locally. Until #192 the remote path sent five
of these and silently dropped the rest; `TestEveryExecFlagChangesSomething`
now runs every row both ways.

## ExecOptions

One flat object that grows, rather than a new endpoint per capability. This is
step 7 of the issue and it is the right shape: the caller declares what it can
receive, the script declares what it produced, mcpx handles delivery.

```ts
type ExecOptions = {
  runtime?: "auto" | "deno" | "bun" | "node";
  timeout?: string;
  permissions?: string;
  placeholders?: Record<string, unknown>;
  session?: string;
  cwd?: string;
  env?: Record<string, string>;
  stdin?: string;
  output?: "text" | "structured" | "stream";
  capabilities?: string[];
  artifacts?: {
    delivery?: "reference" | "inline" | "stream";
    maxBytes?: number;
    sharedFs?: string;
    dir?: string;
  };
  task?: { ttl: number };
  ns?: string[];
  args?: string[];
  export?: string;
  typecheck?: "off" | "syntax" | "types" | "strict" | "on"; // syntax parses only; on is a legacy alias for types
  checkOnError?: "fail" | "warn" | "run";
  checkOnUnsupported?: "skip" | "warn" | "switch"; // switch uses Deno only as the checker
  launcher?: string;
  launcherName?: string; // template text, or "none"
  allowRepeat?: string[];
  captureConsole?: boolean;
  phases?: { before?: string[]; prefix?: string[]; onSuccess?: string[]; onError?: string[]; suffix?: string[] };
};
```

`cwd`, `env` and `stdin` are the **caller's** context, not the daemon's. A
remote daemon has a different working directory and a different environment,
and a script that reads either should see the one belonging to whoever asked.
A local caller passes its own, which is how the two cases stay identical.

Three fields are not in the issue's list. `ns` and `args` are there because
`mcpx exec --ns` and `mcpx run script a b` already exist, and an option the
CLI has and `/v1` does not is a parity hole — the one thing this repository
checks for automatically. `dir` sits beside `sharedFs` because they are
different statements: `sharedFs` is "I can see your disk", `dir` is "put them
here for me". They happen to be implemented the same way when the caller is
local, and they are not the same claim.

`task` reuses `internal/tasks` unchanged. A long exec with artifacts is a task
whose result holds references, which already fits `tasks/result`.
Its 128-bit ID is an unguessable bearer handle, not an ownership check: anyone
who can reach the daemon API and learns the ID can retrieve the result from
`/v1/tasks/{id}`. The `/v1` list addresses the daemon-wide task store; it is
separate from MCP's connection-scoped legacy `tasks/list`.

## Output shapes

Three renderings of one run.

- **text** — the CLI default. stdout is the script's answer and a person
  reading it wants it unadorned. It goes to the terminal _as it is produced_,
  not collected and printed at the end; a long run that printed as it went
  must keep doing so.
- **structured** — the `/v1` and MCP default. One document:
  `{result, emits[], logs[], stdout, artifacts[], exitCode, durationMs,
error?, errorKind?}`. A caller over HTTP wants fields, not text it has to scrape.

  `errorKind` is the failure's typed kind (CODE-30), present exactly when
  `error` is: `timeout` (the run exceeded its bound), `not_started` (a
  missing runtime, an unreadable launcher, a type error found before
  execution), or `execution` (the script started and failed — it threw,
  exited non-zero, or the runner reported the failure). The message and
  exit details are unchanged; the kind is what a caller branches on.

- **stream** — frames as they happen. SSE by default because it is plain
  HTTP and a browser consumes it with no code; NDJSON on
  `Accept: application/x-ndjson`, because a program with a JSON decoder should
  not have to strip `data: ` off every line first.

`result` is the value of the snippet's final top-level expression when
it has one (CODE-19): a snippet that ends in an expression statement
reports that expression's value, REPL-style, with stdout and `emit()`
values still carried separately under their own names. When the final
expression is `undefined` -- a print-style snippet ending in
`console.log(...)` -- or the source declares a default export instead,
the older rule decides: the script's stdout parsed when stdout is JSON.
That rule is inherited from `mcpx --json run` rather than invented, so
the two agree.

### The frame order, and why it is the order

```
start{runId}
hook{phase:"before",...}       (one per before hook, in declaration order)
log | emit | stdout | call{server,tool,argsHash,durationMs,ok,error?,destructiveHint?}   (interleaved, as they happen)
artifact{id,name,mime,size,sha256,uri}
hook{phase:"onSuccess"|"onError",...}
result | error
hook{phase:"suffix",...}       (one per suffix hook, either path)
end{exitCode,durationMs}
---- only for delivery:"stream" ----
artifact.chunk{id,seq,data}
artifact.end{id}
```

A `call` frame records one tool call the script made while it ran: the
server and tool, a hash of the arguments (never the arguments -- a stream
is a thing other people read), how long the call took, whether it
succeeded, and the tool's `destructiveHint` when its annotations declare
one. Call frames appear on runs the daemon itself executes, whose call
path can reach the run's stream; a run whose calls arrive at a daemon
that is not executing it has no stream there to join.

Hook frames sit where the hook ran, so the answer a consumer reads is the
final one: an `onSuccess`/`onError` hook frame precedes the `result`/`error`
frame it may have replaced (its frame carries the original when it changed
the value), and a `suffix` hook frame follows the outcome, before `end`. A
replaced error produces no `error` frame at all.

A hook entry declares exactly one action. `script` is the deterministic
action above. `prompt` is the model-backed one (#1929 Approach C): the
entry's `prompt` text is sent to the configured model provider
(`model.provider` and friends, resolved per request on the daemon, from
the same settings for a local CLI run). `@placeholders` in the prompt
text — the built-ins `@result`, `@error`, `@diagnostic`, `@calls`,
`@artifacts`, `@source`, plus the call's own placeholder values — are
substituted JSON-encoded, as data, never as raw text. A per-hook `model`
names the model to ask, in the provider/model namespace. Prompt hooks are
declared in the same lists as script hooks — the config `hooks` entries
and a call's `options.hooks` — and run in declaration order among them,
so a later hook sees what an earlier one applied.

A prompt hook's `effect` says what its answer may do. Four effects are
implemented, each only at the phases where it makes sense; any other
effect, or an effect at a phase it is not allowed at, is refused at
validation rather than silently downgraded:

- **`advise`** (the default, any phase): the answer rides the hook frame
  as `advice`, with `model` and `provider` naming what answered. Advice
  never transforms the result or the error.
- **`propose`** (`onSuccess` and `onError` only): the answer is a
  proposed replacement for the outcome, carried in the frame as
  `propose` beside the original and never applied. A JSON object reply
  gives the proposal under its `propose` key; any other reply is the
  proposal itself, a plain-text plan when it is not JSON.
- **`ask`** (`before` only): a gate on a run that has not started. The
  reply must be a JSON object with exactly one of `ask` (a question for
  an operator, raised through the elicitation broker; an empty question
  lets the run start) or `refuse` (a reason the run must not start). An
  unanswered or declined question refuses the run, and the frame carries
  the question as `ask` or the reason as `refuse`. Ask can stop a run but
  never change its value.
- **`apply`** (`onSuccess` and `onError` only): the reply must be a JSON
  object `{"apply": <value>}`, and the value replaces what the caller
  receives through the same path a script hook's apply takes — on
  `onError` it replaces the error with a result — so the frame carries
  `original` beside the change. A reply that is not that object applies
  nothing and the frame records why.

A key in a reply that its effect may not use (`apply` or `run` in a
proposal, say) is dropped and named in the frame's `dropped`, never
honoured. The `run` level of the autonomy dial is not built.

No provider, a provider error, or an empty answer is a normal state for
`advise`, `propose` and `apply`: the frame carries
`error: "… unavailable: …"` and the run continues deterministically, so
those hooks can slow a run down by their timeout but cannot fail it.
`ask` is the deliberate exception: it is fail-closed, so a gate that
cannot check (no provider, a provider error, an unparseable reply, no
broker to put the question to) refuses the run, with the reason in the
frame.

Artifact **metadata** comes before `end`; artifact **bodies** come strictly
after it. That is the whole point of the design, and it is step 5 of the
issue: a streaming consumer reads the emits and the return value, decides it
does not need the 4 MB video, and disconnects at a frame boundary having paid
for none of it.

A disconnect is not merely tolerated. The sink returning an error cancels the
run context, which kills the process group; and every file the CLI writes from
a stream goes to a temporary name and is renamed on `artifact.end`. A
cancelled stream must not leave something that looks like a complete file,
because the next thing to read that directory cannot tell the difference.

## Artifacts

### The script API is the same everywhere

```ts
const shot = await chrome_devtools.take_screenshot({ format: "png" });
await artifact("checkout.png", shot);
return { total };
```

`data` may be a string, a `Uint8Array`, an `ArrayBuffer`, `{ path }`, an MCP
`image`/`audio`/`resource` content item, or a tool result carrying one on
`.raw`. Accepting the content item directly is what makes the common case one
line: a screenshot _arrives_ as `{type:"image",data,mimeType}` and that is
exactly what gets passed in.

The script never asks where it is running. The issue's step 1 — `if
(mcpx.session.isRemote)` — was rejected for that reason: an author who has to
know about remoteness writes two code paths and one of them is never tested.

What actually happens underneath differs, and only in a way nobody has to
think about. `artifact()` POSTs to `/v1/artifacts` over the transport the
generated client already has. When the runner set `MCPX_ARTIFACTS_LOCAL=1` —
which it does when a unix socket proves the daemon shares this filesystem —
a `{path}` is sent as a header and the daemon reads, hashes, and copies the
file into the store. Otherwise the bytes travel once to the daemon and are
then fetched by whoever wants them.

Remoteness is declared, never inferred. A unix socket can be ssh-forwarded and
loopback TCP can be a container with its own filesystem; neither transport
tells you whether the caller can see the daemon's disk. So the _caller_ says
so, with `capabilities: ["artifacts"]` and optionally `sharedFs`.

An `ssh://` endpoint is the clearest case of `sharedFs: false`: the bytes
cross a process boundary on another machine, so the caller uploads a `{path}`
artifact's bytes rather than giving the daemon a path it can read.

### The store

Content-addressed by sha256 under `<state>/artifacts/blobs/ab/cdef...`, with a
SQLite index beside it. SQLite because it is already a dependency and because
"list the artifacts of this run" is a query rather than a directory walk.

The **handle is not the hash**. A content hash is guessable by anyone who can
guess the content — and for a screenshot of a public page, that is everyone.
So an artifact is served by a separate random 128-bit id mapped to the hash.
That id is the entire access control until OAuth privilege levels land, which
is why it is sized as a secret rather than as an identifier. When scopes
arrive, the natural shape is that the session that produced an artifact owns
it and a privileged scope can read any of them; the index already carries the
session for exactly that.

Two registrations of the same bytes share one blob and get two handles. The
quota counts distinct content, so a script that produces the same screenshot
twice pays once. Deleting a registration only removes the body when no other
registration refers to it.

Everything is written to a temporary name and renamed on completion — in the
store, in `--artifacts-dir`, and in the stream consumer. A cancelled upload
leaves nothing a later reader could mistake for a whole file.

### Names are untrusted

The name comes from the script, and a script is not trusted with a path.
`SanitizeName` takes the last component (so `../../etc/passwd` is `passwd`),
keeps `[A-Za-z0-9.-_+]`, turns spaces into hyphens and everything else into
underscores, strips leading and trailing dots, and truncates to
`artifacts.nameMaxLength` while keeping the extension. An empty result becomes
`artifact`, because a file has to be called something.

Removal rather than rejection: a caller whose artifact is refused over its
name has lost the file, and the name is decoration — the artifact is reached
by id.

Collisions get a numeric suffix **before** the extension — `shot-1.png`, not
`shot.png-1` — so the file still opens in whatever the extension implies.
Nothing is ever overwritten: two files called `shot.png` are two files, and
silently keeping one of them is data loss. The reservation uses
`O_CREAT|O_EXCL`, because testing with `Stat` and then creating is a race two
concurrent runs of the same script would lose.

### Delivery

| mode                  | what crosses                                                                                           | when                                                                                             |
| --------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ |
| `reference` (default) | an id and a URI                                                                                        | always correct; the only mode whose cost does not scale with what the script happened to produce |
| `inline`              | base64 in the structured result, bounded by `artifacts.inlineMaxBytes` **and** the caller's `maxBytes` | a caller that cannot make a second request                                                       |
| `stream`              | frames after `end`                                                                                     | one response, cancellable                                                                        |

A `sharedFs` or `dir` lets the caller read the destination directly, but the
store still copies the bytes into that directory; this saves a later transfer,
not filesystem I/O.

Reference is the default because of the round-trip arithmetic. Over a unix
socket a second request costs about 0.2 ms, so separate GETs are free locally
and bring Range and parallel downloads with them. Remotely a single stream is
better, which is why `stream` exists — and artifacts remain fetchable by id
afterwards either way, so choosing the stream costs nothing.

`inline`'s ceiling is deliberately well under the per-artifact ceiling. Inline
delivery puts bytes in the caller's context, which is the cost this whole
feature exists to avoid.

### Intercepting upstream media

When a structured or streamed result — or an emit — contains an MCP `image`,
`audio` or blob `resource` block, **and** the caller declared `artifacts`, the
block is stored and replaced by a `resource_link` carrying the URI, the name,
the type and the size.

This is the local win, and it is worth having with no remote daemon anywhere.
chrome-devtools returns a screenshot as base64 image content; left alone that
lands in an agent's context, where one screenshot costs more than the rest of
the task and where nobody will ever look at it.

It happens at the **output boundary**, not inside the script. A script that
received a handle instead of the bytes could not inspect the image it just
took — measure it, crop it, compare two — which is a real thing scripts do. So
the script sees whatever the upstream server sent, and only what crosses back
to the caller is rewritten. `artifacts.interceptImages` turns it off.

## Reaching an artifact

| surface | how                                                                                                                                        |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| MCP     | `resource_link` in the `mcpx_exec` result, then `resources/read` on `mcpx://artifacts/{id}`; also `resources/list` and a resource template |
| `/v1`   | `GET /v1/artifacts/{id}` with Range, `GET /v1/artifacts?run=…`, `DELETE /v1/artifacts/{id}`                                                |
| CLI     | `mcpx exec --artifacts-dir ./out`                                                                                                          |

`GET /v1/artifacts/{id}` goes through `http.ServeContent`, which brings Range,
conditional requests and 206 for free — and Range is what makes reading the
tail of a large artifact cheap, one of the three things printing the file
could not do. `Content-Disposition` is `attachment` with the sanitised name,
because a browser deciding to render somebody else's bytes inline is how a
store of arbitrary files becomes an XSS surface.

`resources/read` carries text, so a binary body comes back base64 with its
real type stated. That is lossy in exactly one way — the client decodes — and
it is what the protocol offers. A client that wants raw bytes has the `/v1`
route.

### One edit outside this area

`mcpserver.dispatch` returns a `string`, which cannot carry a `resource_link`.
Threading a content array through a dozen cases to serve one of them would
make eleven signatures worse to serve the twelfth. So `mcpx_exec` encodes its
blocks into the string it already returns (`mcpserver.EncodeResult`), and
`tools/call` decodes it in exactly one place. `EncodeResult` returns the text
unchanged when there are no blocks, so every other tool is byte-for-byte what
it was.

## Settings

Everything is declared in `internal/settings/exec.go`. It is **not** declared
_once_: unlike `internal/settings/consumer.go` and `internal/settings/wire.go`,
which read `defaults.*`, every `Default:` in `exec.go` is an inline string
literal (`"120s"`, `"64MiB"`, `"10m"`, …), so each value that also lives in
`defaults.json` is written in two places with nothing holding them equal. Three
of them — `exec.where`, `artifacts.enabled` and `artifacts.dir` — have no
`defaults.json` key at all. The values below are what both say today.

| setting                     | default     | what it decides                                    |
| --------------------------- | ----------- | -------------------------------------------------- |
| `exec.timeout`              | `120s`      | how long a script may run, wherever it runs        |
| `exec.output`               | `text`      | text, structured or stream                         |
| `exec.where`                | `auto`      | local, remote, or decided by whether the daemon is |
| `artifacts.enabled`         | `true`      | whether the store exists at all                    |
| `artifacts.dir`             | —           | `--artifacts-dir`                                  |
| `artifacts.delivery`        | `reference` | reference, inline or stream                        |
| `artifacts.ttl`             | `24h`       | retention before collection                        |
| `artifacts.maxBytes`        | `64MiB`     | the largest single artifact                        |
| `artifacts.quota`           | `1GiB`      | the total, over distinct content                   |
| `artifacts.inlineMaxBytes`  | `1MiB`      | the largest that may be base64'd into a result     |
| `artifacts.chunkBytes`      | `256KiB`    | one streamed body frame                            |
| `artifacts.gcInterval`      | `10m`       | how often expired artifacts are swept              |
| `artifacts.interceptImages` | `true`      | rewrite inline media at the boundary               |

Exceeding `maxBytes` is an error, not a truncation. A truncated screenshot is
worse than a refused one, because it looks like it worked.

`nameMaxLength`, `nameCollisionLimit`, `idBytes` and `listLimit` live in
`defaults.json` without a registry entry: they are read at package
initialisation and a configuration file arriving later could not change them,
and a setting that does nothing is worse than no setting. (This paragraph used
to offer `plumbing.eventHistory` as the comparison. That one _is_ a setting —
`events.history`, `internal/settings/wire.go:239`, flag `--events-history` —
so it was the wrong example.)

## Not done

- **The other direction.** An inbox — uploading a file a script needs as
  input, with a script-side `input("name")` — is out of scope for this cut.
  Nothing here prevents it: `POST /v1/artifacts` already stores by content and
  the index already carries a session.
- **OAuth scoping.** Artifacts are served by an unguessable id on an
  unauthenticated API, which is the same access control every other `/v1`
  route has. The index carries the session so a scope check has something to
  check.
- **`multipart/mixed`.** The issue offers it as an alternative to base64 in
  the stream. NDJSON and SSE carry chunks base64'd, which costs 33% on the
  wire. Worth revisiting; not worth a second framing before the first one has
  a user.
- **Relative imports on a remote run.** They need sibling modules on the
  runtime's disk, and a remote run sends one file's text.
