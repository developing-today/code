# fleet opencode, openchamber, mcpx — tool adapters

The pass-1 tool adapters (design #10390, slice S1) give the four
pass-1 tools one fleet surface: `fleet opencode`, `fleet openchamber`,
`fleet mcpx`, and the `endpoint` and `raw` verbs of `fleet id`. They
are in the full build only, behind the `tools` capability.

## Endpoint resolution

Every adapter resolves its endpoint in this order:

1. `--endpoint <target>` on the command line;
2. `endpoint` in the tool's section of the fleet config (`[opencode]`,
   `[openchamber]`, `[id]`, `[mcpx]`);
3. `FLEET_OPENCODE_ENDPOINT`, `FLEET_OPENCHAMBER_ENDPOINT`,
   `FLEET_ID_ENDPOINT` or `FLEET_MCPX_ENDPOINT`;
4. the tool's standard-local target.

Empty and whitespace-only levels count as unset. The winning value is
used exactly as given. Only OpenCode has a standard-local target,
`http://127.0.0.1:13420`; OpenChamber, ID and mcpx have none, so with
nothing set they report `delegate`: their own CLI or socket resolution
decides.

## fleet &lt;tool&gt; endpoint

```
fleet opencode endpoint [--endpoint <target>] [--subprogram <name> [--subprogram-field <field>]]
                        [--no-auth] [--json]
```

Prints `endpoint:` and `source:` (`flag`, `setting`, `env`,
`standard` or `delegate`), `remote:` for an http(s) target, and
`credential:` with the credential source and whether it is present.
`--json` prints one object with `tool`, `endpoint`, `source`, `remote`,
`subprogram` and `credential`. With `--subprogram` it also shows the
path that subprogram names.

## fleet &lt;tool&gt; raw

```
fleet opencode raw (--raw-path <path> | --subprogram <name> [--subprogram-field <field>])
                   [--raw-body <text> | --raw-body-file <file|->]
                   [--endpoint <target>] [--method <METHOD>] [--allow-remote]
                   [--no-auth] [--admin (id only)] [--dry-run]
```

Sends the path and body exactly as supplied. The URL is the resolved
base followed by the path, with no joining, trimming or
normalisation; the path must start with `/`. The method defaults to
GET without a body and POST with one. The response body goes to
stdout byte for byte and `HTTP <status>` to stderr; exit 0 for 2xx,
1 otherwise.

Safety rules:

- A host other than `localhost` or a loopback address is refused
  unless `--allow-remote` is given.
- The body is never printed or logged. `--dry-run` prints the method,
  URL, source and body length only.
- Raw mode is not a shell command and does no path discovery; the
  target's own authorisation still applies.

Usage errors and refusals exit 2 before anything is sent.

## Subprograms

A tool section can name paths under its base endpoint:

```toml
[opencode]
endpoint = "http://127.0.0.1:4096"

[opencode.subprograms.sessions]
path = "/session"
homepage = "/"
unique_id_path = "/session/{id}"
```

`fleet opencode raw --subprogram sessions` sends to the base followed
by that subprogram's `path`. `--subprogram-field homepage` or
`unique-id-path` picks the other field (`unique_id_path` in the file) instead. The value is used
exactly as written; a placeholder such as `{id}` is not filled in.

A subprogram never changes the base endpoint, which is resolved as
above. `--raw-path` wins when both are given, but the subprogram name
is still checked. An unknown name, an unset field or an unknown field
name is refused with the configured names listed. Each tool has its
own `[<tool>.subprograms]` table.

## Typed OpenCode commands

`fleet opencode session` and `fleet opencode model` send one request
each to a route of OpenCode's HTTP API, with the same endpoint
resolution, remote opt-in, credentials and `--dry-run` as raw mode:

| Command                                       | Request                                              |
| --------------------------------------------- | ---------------------------------------------------- |
| `session list [--limit N] [--search T] …`     | `GET /api/session`                                   |
| `session get ID`                              | `GET /api/session/ID`                                |
| `session active`                              | `GET /api/session/active`                            |
| `session messages ID [--limit N] [--order …]` | `GET /api/session/ID/message`                        |
| `session message ID MSG`                      | `GET /api/session/ID/message/MSG`                    |
| `session create [--title T] [--directory D]`  | `POST /api/session` with a JSON body                 |
| `session prompt ID --text T [--no-resume]`    | `POST /api/session/ID/prompt` with `{"text": …}`     |
| `session interrupt ID [--force] [--resume]`   | `POST /api/session/ID/interrupt`                     |
| `session forms ID`                            | `GET /api/session/ID/form`                           |
| `session form ID FORM`                        | `GET /api/session/ID/form/FORM`                      |
| `session form-reply ID FORM --reply-file F`   | `POST /api/session/ID/form/FORM/reply` with F's JSON |
| `session form-cancel ID FORM [--message M]`   | `DELETE /api/session/ID/form/FORM`                   |
| `session log ID [--after SEQ]`                | `GET /api/experimental/session/ID/log`               |
| `model list [--directory D] [--type T]…`      | `GET /api/model`                                     |
| `model default [--directory D]`               | `GET /api/model/default`                             |

`fleet opencode generate` and `fleet opencode media` reach OpenCode's
experimental one-shot routes:

| Command                                                  | Request                                                   |
| -------------------------------------------------------- | --------------------------------------------------------- |
| `generate text --prompt T [--model P/M]`                 | `POST /api/experimental/generate/text`                    |
| `generate image --model P/M --prompt T [--n N] …`        | `POST /api/experimental/generate/image`                   |
| `generate video --model P/M --prompt T [--duration S] …` | `POST /api/experimental/generate/video`                   |
| `generate video-get ID`                                  | `GET /api/experimental/generate/video/ID`                 |
| `generate decisions --request-file F`                    | `POST /api/experimental/generate/decisions` with F's JSON |
| `media get SHA256`                                       | `GET /api/experimental/media/SHA256`, bytes to stdout     |

`--model` takes `provider/model` or `provider/model#variant`, read as
OpenCode reads a model reference. A decisions request has nested
inputs and questions, so it comes from a file (`-` for stdin) that must
hold a JSON object.

The response body is printed exactly as received. Ids may contain only
letters, digits, `_` and `-`, so an id can never add a path segment or
a query; query values are percent-encoded. `session prompt` returns
once the message is queued, not when the agent replies; read the reply
with `session messages`.

`--via rest` is the default. `--via acp` carries `session create` and
`session prompt` over the Agent Client Protocol instead: fleet starts
`opencode acp` locally (or `--acp-command PROGRAM`, or
`FLEET_OPENCODE_ACP_COMMAND`, started as `PROGRAM acp`) and speaks
JSON-RPC to it on stdin and stdout.

- `session create --via acp [--directory DIR]` sends `initialize` and
  `session/new` and prints the result, which holds the new session id.
- `session prompt ID --text T --via acp` sends `initialize`,
  `session/load` and `session/prompt`. Each `session/update` of the
  turn is printed as one JSON line, then the result with its
  `stopReason`. History replayed by the load is not printed.
- Fleet offers the agent no file-system or terminal capability. It
  answers a permission request with `cancelled` and any other agent
  request with "method not found", noting each on stderr.
- Every other command, `--endpoint`, `--allow-remote` and
  `--no-resume` stay on `--via rest`, and are refused with `--via acp`.
  `--dry-run` shows the child and the method sequence, never the
  prompt text.

Routes without a typed command stay reachable through
`fleet opencode raw`.

## Credentials

Each tool has its own credential source (design #10390 slice S2).
Fleet never moves a credential from one tool to another, and never
prints a value: `endpoint` shows the source and whether it is present,
`raw --dry-run` shows the header name and source.

| Tool        | What raw attaches                                                                                                                                                                                 |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| OpenCode    | `Authorization: Basic` for user `opencode`, password from the `password` field of the JSON file `OPENCODE_AUTH_FILE` (default `~/.local/state/opencode/service-prod.json`). Refused when missing. |
| OpenChamber | Nothing.                                                                                                                                                                                          |
| ID          | Nothing by default; a guest capability travels in the request body. `--admin` attaches `x-world-admin-token` from `ID_WORLD_ADMIN_TOKEN`, refused when unset.                                     |
| mcpx        | `Authorization: Bearer` from `MCPX_TRANSPORT_BEARER_TOKEN` when set, nothing otherwise (the mcpx client's own rule).                                                                              |

`--no-auth` sends without any credential. `--admin` is accepted by
`fleet id` only and cannot be combined with `--no-auth`.

## Scheduled tool automation

OpenChamber per-project schedules and OpenCode systemd timers (such as the
`opencode-quota-freshness-summary.timer` pilot from `#2232`) are tracked
under Surface 2 of the
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md),
alongside Muse cron jobs, GitHub Actions workflows, and Cloudflare Worker
cron triggers.
