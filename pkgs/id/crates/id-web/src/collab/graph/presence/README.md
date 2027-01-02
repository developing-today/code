# Private editor presence

A session may be discoverable even by a caller who cannot read it. Directory
lookup keeps absence, membership denial, revocation, and host unavailability
distinct. Only the trusted native host can admit an editor. It checks both
the authenticated transport and the document's current read policy. A
directory observation alone grants no access to a cursor or participant list.

## Hosted sessions

Use the same two origin-checked upgrades that carry signed edits. Both must
belong to one authenticated principal and one admission. Enable presence in
the private grant only when this path supports it. Never send an access
credential, native key, gossip topic, or roster through a cursor.

After the null page ends catch-up, the binary data channel accepts MessagePack
tags 4 and 6. These frames take no reservation and consume no edit receipt.
The host derives a session-specific numeric ID from the admitted editor and
discards any supplied name and idle age. Self-echo is suppressed. A volatile
32-event queue may lose old positions. A fresh subscriber sees only new
events. The editor handles fading, removal, and cleanup on disconnect.

## Peer sessions

Configure a private iroh-gossip router at each native editor. Provide an
authenticated endpoint, an independently authorized document and the same
fresh 32-byte cryptographically random epoch secret to the cleared roster
using the host's confidential admission channel. No public discovery or
fallback is enabled here. Keep credentials out of browser grants, logs and
directory metadata.

1. Call `GossipGrant::rotate` on each document before joining. Rotation
   invalidates its old grant. Distribute a new secret on every membership
   change or process restart, including re-admission of the same editor.
   Do not reuse an epoch secret.
2. Join one `GossipPeer` per native identity and keep it alive across local
   browser reconnects. Topic and AES-GCM keys are independently derived for
   the session and roster. The receiver authenticates the sealed sender and
   monotone sequence independently of the forwarding hop.
3. Subscribe directly for native UIs, or pass the matching node to
   `SessionCarrier::bridge_with_presence`. A peer browser can use the local
   WebSocket pair after the verified handoff. Cursor traffic between native
   editors travels over gossip alone.
4. Revoke by withdrawing the read grant and rotating the remaining members
   before allowing further sends. A withdrawal stops the entire old epoch.
   Do not deliver queued notices across that change. Drop retired peers
   and stop private routers when the host ends.

Each epoch has at most 32 participants. Each input frame has a 512-byte
limit, both subscription queues hold 32 events, and the receiver keeps one
sequence per authorized sender. No cursor frame calls the editor fold or
writes the operation log. The host retains at most 256 distinct admitted
identities for the signed close record. Use `closed_participants` only after
termination and reauthorize that historical list before recording it.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, per-job timeouts `5`–`180` min)
  - [`id-check.yml`](../../../../../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, per-job timeouts `5`–`60` min)
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../../../../../../doc/living/patch-series-exchange.md)

## Host ABI & Platform Contract

Graph presence sessions hosted by `id-web` run alongside Roc guest worlds and browser apps executing against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../../../../../examples/roc-world/ABI.md), [`host.zig`](../../../../../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../../../../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../../../../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../../../../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../../../../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../../../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../../../../examples/roc-world/ABI.md#capability-protocol).
