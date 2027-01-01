# Hosted graph replica

The trusted Node replica can create a connector with
`hostedGraphReplica({ origin, editorOrigin, issue })` from
`scripts/graph-replica.mjs`. The host pins an HTTPS service origin and
an exact HTTPS or HTTP loopback editor origin. Only a private host
with its own trust store should supply a custom TLS CA.

On each connection, `issue(signal)` returns the authenticated caller's
`bearer`, one-use `pair`, approved `target` (doc, host, session, head),
optional `presence`, membership abort `signal` and synchronous
`current()` predicate. The authority must check the account, document
and membership before issuing a pair. Abort the membership signal on
revocation. The issuer must honor cancellation.

Call the connector with a native AbortSignal tied to the editor session.
Pass only its returned value through the local bridge to
`replicaTransport`. This contains the two loopback socket addresses and
target selection. Keep the issuer, upstream addresses, credentials and
trust settings outside the browser. The editor verifies the returned
session identity before applying content.

Each channel has a fixed path. Redirects are refused. Both local
connections must arrive within 30 seconds. Losing a channel, exceeding
the frame or buffer budget, or ending the session closes the pair.
Reconnecting needs a new grant. No generic HTTP proxy is installed.

Run `node --test smoke/graph-binding.test.mjs` after installing package
dependencies on Fleet. The test gateway uses a temporary local TLS
certificate and a private workerd registry. It does not provision live
callers, configure a service binding or enable hosted graph sessions.

## Plaza, Web Wasm, and Stdio ABI Cross-References

The hosted graph replica syncs graph state alongside world hosts executing guest modules under the pinned Roc platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).

## Capability, Schedule, and Exchange Cross-References

- **Capabilities & wants protocol (`id-caps`):** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) specifies the capability and want negotiation contract paired with hosted graph sessions.
- **CI schedule coverage:** [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5–60 min` per-job timeouts) executes the `pkgs/id` verification matrix, tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md) governs producer/consumer delivery for living specification updates.
