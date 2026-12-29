# fleet id

`fleet id` is the Iroh-native ID transport of design #10391 (pass 2).
It gives every fleet session an ed25519 node key — its NodeId is the
session's public identity on the ID plane — and moves bytes to ID
peers under the design's mode rule. The registry summary's older
wording ("proxy, postcard, stream and serve-ws verbs land as later
slices") is historical: `session-key`, `proxy-mode` and `proxy` have
landed (slices 1–2, #15430/#15434), `id_postcard` and `id_stream` have
landed as library layers (slices 3–4, #15435/#15436), and `serve-ws`
has landed (slice 5, #15399); the initiator CLI verbs
`fleet id postcard` / `fleet id stream` are not yet wired in `main.rs`.

## The session key contract (§4.1)

- **Default: one ephemeral ed25519 node key per session**, generated
  from the OS RNG at session start. Never hardcoded, checked in, or
  logged.
- **Caller override:** `--id-secret` / `FLEET_ID_SECRET` supplies the
  32-byte secret as 64 hex characters; fleet uses it verbatim and
  never persists it. Any other form is rejected
  ("secret must be 64 hex characters (32 bytes)").
- **Stamping:** the public key (NodeId) travels with the #10357
  context stamp: as `fleet_node_id` on the queue stamp and as
  `FLEET_ID_NODE_ID` in the dot-sourced session env. The secret is
  exported only as `FLEET_ID_SECRET` in that same in-session env
  rendering — it is never in the stamp, and the domain has no
  log/trip-record rendering that could carry it.
- **Storage:** process memory only, in a zeroizing buffer; the key is
  zeroized when the command exits. No disk write, no secret-store
  write.
- **Rotation/disposal:** keys are single-session; rotation is a new
  session. Nothing is published beyond ticket holders, so there is
  no revocation protocol.

The NodeId derivation oracle is ed25519-dalek's `SigningKey` — the
same key type iroh's `SecretKey` wraps, so a NodeId minted here is
the NodeId iroh presents for the same secret.

## fleet id session-key

```
fleet id session-key [--id-secret <hex>] [--stamp | --node-id]
```

Mints (or adopts, via `--id-secret` / `FLEET_ID_SECRET`) this
session's iroh key and renders its stamp:

- (default) the dot-sourced env lines: `FLEET_ID_NODE_ID` plus
  `FLEET_ID_SECRET` (in-session only);
- `--stamp` — the queue stamp JSON: `{"fleet_node_id": …}` — public
  key only, never the secret;
- `--node-id` — just the NodeId hex.

Exit codes: 0 ok · 2 usage.

## fleet id proxy-mode

```
fleet id proxy-mode [--raw] [--raw-endpoint] [--opaque] [--alpn <alpn>] [--mode <1|2|3|name>]
```

Reports the §4.2 mode a proxy invocation would take, under the mode
rule below (`--raw-endpoint` simulates an explicit raw endpoint target).
This is the selection half of `fleet id proxy`, usable on its own to see
which mode a target/flag combination resolves to.

## fleet id proxy

```
fleet id proxy [--raw | --opaque | --mode <1|2|3|name>] [--alpn <alpn>]
               [--relay <url>] [--expect-node-id <hex>] <target>
```

Byte-move to an ID peer under the §4.2 mode rule (first match wins):
`--mode` overrides all (accepts `1`, `2`, `3`, `raw`, `relay-aware`, or
`initiator`); `--raw` or a raw endpoint path → mode 1 (raw proxy);
`--opaque` or an ALPN fleet does not know → mode 2 (relay-aware proxy);
otherwise mode 3 (initiator, served by `fleet id postcard` /
`fleet id stream`, not this verb).

- `<target>` — mode 1: TCP/Unix endpoint (`tcp://host:port`,
  `unix:///path`, `host:port`, or `/path`); mode 2: peer NodeId
  (64 hex).
- `--alpn <alpn>` — target protocol (required for mode 2; fleet
  knows `/iroh-meta/3`).
- `--relay <url>` — HTTPS relay URL (`https://…`), required for mode 2
  (exit 2 if missing or invalid; refused with exit 2 in mode 1);
  `HTTP(S)_PROXY` env vars configure the CONNECT proxy.
- `--expect-node-id <hex>` — pin the peer NodeId (64 hex), required for
  mode 2 (exit 2 if missing or malformed; refused with exit 2 in
  mode 1); a mismatch fails closed (exit 72), never downgrades.

Mode 1 splices this process's stdin/stdout to the target, byte for
byte; fleet parses nothing. Mode 2 dials the pinned peer through the
relay and the standard HTTP CONNECT proxy when configured, then
splices opaque QUIC stream bytes.

Exit codes: 0 ok · 2 usage · 69 mode unavailable · 71 relay
unreachable · 72 identity mismatch · 73 target unreachable.

## fleet id serve-ws

```text
fleet id serve-ws [--bind <addr>] [--token <bearer> | --id-secret <hex>]
```

Slice 5 (#15399, design §4.5): the conversion + WebSocket serving
socket. It serves the `{ v, seq, kind, alpn, payload, digest? }`
envelope over WebSocket in CBOR (`fleet-id-cbor-v1`) or MessagePack
(`fleet-id-msgpack-v1`), negotiated per connection — the client
offers a `Sec-WebSocket-Protocol` and the server answers with the
first offered protocol it speaks, refusing the handshake when
neither is offered. Conversion (§4.4) is threshold-triggered: a
browser or other non-Rust client, a payload over the 1 MiB
conversion threshold, or a streaming exchange converts through
`serde_json::Value` (variants by name, never by position); larger
converted payloads split into 256 KiB chunk envelopes with per-chunk
BLAKE3 digests. The iroh wire itself stays postcard.

- `--bind <addr>` — listen address; default `127.0.0.1:9473`
  (localhost only).
- `--token <bearer>` / `--id-secret <hex>` — the session
  credential: a non-local bind without one is refused before the
  listener is created (exit 3); `--id-secret` derives the
  NodeId session token from a slice-1 session key. When a token is
  configured it is required as `Authorization: Bearer <token>` on
  the handshake, on any bind.

The built-in bridge is the fixture echo bridge; the live iroh dial
plugs into the same bridge seam.

Exit codes: 0 ok · 2 usage · 3 non-local serve without
credentials · 4 bind/serve failure.

## fleet id endpoint and fleet id raw

```text
fleet id endpoint [--endpoint <target>] [--subprogram <name> [--subprogram-field <field>]]
                  [--no-auth] [--json]
fleet id raw (--raw-path <path> | --subprogram <name> [--subprogram-field <field>])
             [--raw-body <text> | --raw-body-file <file|->]
             [--endpoint <target>] [--method <METHOD>] [--allow-remote]
             [--no-auth] [--admin] [--dry-run]
```

In addition to the four transport verbs above, `fleet-registry` registers `endpoint` and `raw` under `fleet id` (`crates/fleet/src/tools.rs`, design #10390 pass 1, gated on the `tools` capability). `endpoint` reports the resolved target (`--endpoint`, `[id] endpoint`, `FLEET_ID_ENDPOINT`, or `delegate`), and `raw` sends an exact HTTP path and optional body to it. By default `fleet id raw` sends no ambient credential (guest capabilities travel in the request body); `--admin` attaches `x-world-admin-token` from `ID_WORLD_ADMIN_TOKEN` (failing closed when unset). Full flag, safety, and credential rules are documented in [fleet opencode, openchamber, mcpx — tool adapters](tools.md).

## See also

- [Fleet schedule registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of recurring fleet schedules, laptop timers, and CI workflows across surfaces that exercise `fleet id` endpoints and transports.
