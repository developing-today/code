# Design mill pass 3 — the ID binary's REST session + presentation model

- **Issue:** #10392 (design mill pass 3; parent design mill #10389)
- **Kind:** design record — no implementation is authorized or landed by this document.
- **Created:** 2026-11-30 · **Lane:** 0322-AP
- **Acceptance source:** the issue's own text — a design section naming the REST
  invocation envelope, the session lifecycle, the transport matrix, and the
  presentation outputs with which component produces each. This document is
  that section.

## 1. Shape of the model

The ID binary gains a **REST mode**: the same subcommand surface the local
CLI exposes, served over HTTP by the ID binary itself. Fleet does not
re-implement ID semantics; fleet passes through the ID binary, and the ID
binary does every conversion (pass 1/2 boundary, per the parent mill).

Three separations govern everything below:

1. **Invocation vs. session.** An invocation is one command execution. A
   session is the resumable envelope around an invocation (or a chain of
   them) that lets a client start now and attach later.
2. **Data vs. presentation.** Only data objects, commands, and state changes
   cross the wire. Presentation — HTML, bundles, terminal rendering — is
   produced as close to the viewer as possible, by the ID binary on the
   client side wherever one is present.
3. **Transport vs. semantics.** SSE, WebSocket, and WebTransport carry the
   same event vocabulary; the transport is negotiated per attach, never
   baked into the session.

## 2. The REST invocation envelope

One invocation is one JSON object; the server never parses a shell string.

| Field    | Meaning                                                                                                                                                                                             |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `argv`   | Full argument vector, element 0 = subcommand name. Exact parity with the local CLI: every flag and positional the CLI accepts is expressible, and nothing is expressible that the CLI would reject. |
| `env`    | Map of environment variables for this invocation only. Server-side defaults apply first; the map overrides per key; a `null` value unsets. Secrets travel here, never in `argv`.                    |
| `cwd`    | Optional working-directory token (a capability-scoped path ID, not a raw host path; see §6).                                                                                                        |
| `input`  | Input-stream declaration (§2.1).                                                                                                                                                                    |
| `output` | Requested output mode: `stream` (events as produced), `collect` (plain REST response at exit), or `session` (return a session ID immediately; §3).                                                  |
| `client` | Client announcement (§6): kind, presentation capabilities, transports supported.                                                                                                                    |

The response to a `collect` invocation is the command's exit code, its
complete stdout/stderr, and the IDs of any data objects it produced. A
`stream` or `session` invocation answers with the event stream (§4) whose
first event is always the assigned invocation ID.

### 2.1 Input stream semantics: pipe vs. typing

The envelope distinguishes the two ways input arrives, because commands
behave differently for each (prompts, echo, line editing, EOF handling):

- **Piped input** (`input.kind = "pipe"`): a byte stream with a definite
  end. The client sends zero or more `input.chunk` events and exactly one
  `input.eof`. The server presents it to the command as a non-TTY stdin;
  EOF is final and immediate once delivered.
- **Interactive input** (`input.kind = "interactive"`): a long-lived,
  indefinite stream of user input. Keystrokes/line submissions arrive as
  `input.key` / `input.line` events; there is no EOF until the client
  sends `input.close` or the session times out. The server presents a
  pseudo-TTY: echo, prompts, and interrupt keys (`input.signal`, e.g.
  Ctrl-C as SIGINT, never as a literal byte the app must parse) behave as
  they do locally.

A session's input kind is fixed at start; a piped invocation cannot be
promoted to interactive mid-flight (start a new invocation instead). This
keeps the command's own TTY detection truthful for its whole life.

## 3. Session lifecycle

States: `starting → running → (detached ⇄ attached) → exited | expired`.

| Operation                        | Semantics                                                                                                                                                                                       |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start session`                  | Creates the session, starts the invocation, returns the session ID immediately — before any output exists.                                                                                      |
| `attach`                         | Subscribes a transport (§4) to the session's event stream. Any number of attaches over the session's life; each attach names its transport independently.                                       |
| `receive since last time`        | Replay every retained event after the client's last acknowledged sequence number, then live events. Events are sequence-numbered per session; the ack is the resume token.                      |
| `receive after <seq>`            | Replay retained events strictly after `<seq>`, then live.                                                                                                                                       |
| `receive before and after <seq>` | A window: the retained events immediately before `<seq>` (bounded by the retention cap) plus everything after — for clients that need local context around a point, e.g. re-rendering a screen. |
| `receive all`                    | The full retained log from sequence 0, then live.                                                                                                                                               |
| `detach`                         | Client goes away; the command keeps running; the event log keeps accruing up to the retention cap.                                                                                              |
| `close`                          | Client ends the session: a running command receives SIGTERM, then SIGKILL after a grace period.                                                                                                 |

**Retention and timeouts.** Nothing is kept indefinitely. Each session has
an idle timeout (no attach and no input) after which it is closed and its
log discarded; the default is minutes for remote callers and may be hours
while local, per server configuration. The event log is capped by count
and bytes; a `receive` that asks for events already evicted answers with a
`gap` event naming the oldest retained sequence, never with silent loss.

**REST-close apps.** An app written for plain REST (the Roc app inside ID
is the named example) may start with `output = "collect"`, or start a
session and never attach: it runs to exit and the first `receive all`
after exit returns the complete retained output as what is effectively a
plain REST response.

## 4. Transport matrix

All transports carry the same events: `output.stdout`, `output.stderr`,
`input.*` (§2.1), `exit` (code + signal), `gap`, `ping`. They differ only
in directionality and reachability:

| Transport               | Direction                 | Attach style                                                      | Use when                                                                                                       |
| ----------------------- | ------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| REST (request/response) | one-shot                  | `collect` output, or one `receive` call                           | The app closes immediately; scripts; one-call bundle/page fetches (§5).                                        |
| SSE                     | server → client stream    | `attach` for output; input via separate REST POSTs to the session | Browsers and simple clients; output-heavy sessions; the default attach.                                        |
| WebSocket               | full duplex               | one connection carries output down and `input.*` up               | Interactive typing with low latency; terminal presentation (§5).                                               |
| WebTransport            | full duplex, multi-stream | output, input, and per-asset streams on separate stream IDs       | Many concurrent sessions or asset-heavy apps; unreliable-datagram side channel for presence/typing indicators. |

A session is transport-agnostic: attach over SSE now, re-attach over
WebSocket later; the sequence numbers, not the connection, define
continuity.

## 5. Presentation outputs

Produced by the ID binary; when fleet connects to a remote ID server,
fleet passes through and the **client-side ID binary** does the
conversion, so presentation bytes are generated where they are viewed.

| Output                                                  | Produced by                                         | Notes                                                                                                                                                                                                                                           |
| ------------------------------------------------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Per-asset hosting (HTML, JS, CSS, images, JS libraries) | ID server's asset host, from assets the app returns | Apps return native DOM/JS/CSS/HTML or reference assets; the server hosts each asset at a stable per-session URL so multi-page apps work asset-by-asset.                                                                                         |
| Bundle (zip / .tar.gz / .tar.zst)                       | ID binary's bundler, from the app's asset set       | The whole web version in one call — for clients that get only one or two calls.                                                                                                                                                                 |
| Single-file HTML                                        | ID binary's inliner                                 | Everything inlined into one HTML file; for multi-page apps the inlined JS switches between pages client-side. Same one-call constraint as bundles, for direct browser opening.                                                                  |
| Terminal (ASCII/text)                                   | ID binary's server-side renderer                    | The same app rendered to text and carried over SSH (ID in REST mode, rendered on their side), WebSocket, WebTransport, or REST+SSE — the web analogue of fleet's SSH mode. Fleet serving a port passes it through to the ID endpoint unchanged. |

Apps declare which outputs they can feed (assets, bundle, terminal); the
binary derives the rest where it mechanically can (inlining from assets,
bundling from assets) and reports — never fakes — the ones it cannot.

## 6. App loader and client announcement

A standard **app-loader shape** lets a website or shop-style frontend set
an app up through the API and start a session through the loader:

1. `load` — present the app package (or its ID) plus a **capability
   declaration**: permissions, filesystem scopes (the `cwd` tokens of
   §2), and device access the app requests. Non-web (Wasm/WASI-style)
   clients declare the same way. Nothing is granted silently: the loader
   answers with the granted subset, and the app runs with exactly that.
2. `start` — begin a session (§3) through the loader, gathering the data
   for client-side-required portions (assets the client must supply or
   render) as part of the handshake.
3. The **client announcement** (§2, `client`) states what kind of client
   it is — browser, terminal, native shell, embedded — and which
   presentation outputs (§5) and transports (§4) it can consume, so the
   binary picks compatible forms instead of probing.

## 7. What this pass does not decide

- Wire encoding of events (JSON vs. a binary framing) — an implementation
  choice, constrained only by the event vocabulary above.
- Authentication/authorization of REST callers — owned by the ID
  identity work, consumed here as "the caller is already authenticated".
- Whether sessions may outlive the server process (durable session
  store) — the lifecycle above works either way; durability is a
  follow-on slice if the mill wants it.

## 8. Acceptance mapping

- REST invocation envelope (args, env, input stream semantics incl.
  pipe-vs-typing): §2, §2.1.
- Session lifecycle (start, attach, receive-since/after/all, timeouts):
  §3 (receive-before-and-after included).
- Transport matrix (SSE / WebSocket / WebTransport): §4.
- Presentation outputs (per-asset, bundle, single-file, terminal) with
  which component produces each: §5.
