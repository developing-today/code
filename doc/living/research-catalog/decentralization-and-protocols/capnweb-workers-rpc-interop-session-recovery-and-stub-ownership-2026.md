# Cloudflare Cap'n Web & Workers RPC Interop (Dec 2026): RpcTarget Alias, Stub Ownership & Session Recovery

- **Slug**: `capnweb-workers-rpc-interop-session-recovery-and-stub-ownership-2026`
- **Category**: Object-Capability RPC, Promise Pipelining & Edge Web Transports
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Cap'n Web Workers RPC Stub Ownership & Session Recovery for id Starter](./capnweb-workers-rpc-stub-ownership-and-session-recovery-for-id-starter.md)
  - [Cap'n Web (Cloudflare 2025–2026): Promise Pipelining, Object-Capability RPC & Workers](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [Cap'n Web vs. irpc & gRPC-Web for id and Cloudflare Workers Starter](./capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By **December 2026**, **Cloudflare Cap'n Web** (`capnweb`) matured into a seamless bridge between browser/WebSocket clients and the built-in **Cloudflare Workers RPC** runtime ([Workers RPC Interop — Dec 10, 2026](https://capnweb.com/guides/workers-rpc/), [cloudflare/capnweb](https://github.com/cloudflare/capnweb)). Unlike Cap'n Proto, Cap'n Web is schema-less, JSON-serialized (with lightweight pre/post-processing), and works natively over **HTTP batch** (`newHttpBatchRpcSession`), **WebSocket**, and **`postMessage()`** across browsers, Workers, Node.js, Bun, and Deno ([Cap'n Web Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library)). Crucially, on Workers, `capnweb`'s `RpcTarget` is an alias of the built-in runtime `RpcTarget`, enabling **Durable Object stubs**, **Service Bindings**, and RPC promises to cross between Cap'n Web and Workers RPC with automatic proxying—provided the Worker sets compatibility date **`>= 2026-01-20`** (or enables **`rpc_params_dup_stubs`**).

## 2. Interop, Ownership & Transport Patterns

| Pattern / Feature                 | Concrete Mechanism                                                                                                                                                                                                                                                                    | Operational Takeaway                                                                                                      |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| **Workers RPC Alias & Proxying**  | `RpcTarget` exported by `capnweb` aliases Workers' built-in `RpcTarget`; passing stubs, promises, **Service Bindings**, or **Durable Object stubs** across systems auto-sets up proxying ([Workers RPC Interop](https://capnweb.com/guides/workers-rpc/))                             | Lets a browser hold scoped, attenuated capabilities backed directly by a Durable Object without manual token-minting glue |
| **Stub Ownership Alignment**      | Set Workers `compatibility_date >= 2026-01-20` or enable flag **`rpc_params_dup_stubs`** ([Workers RPC Interop](https://capnweb.com/guides/workers-rpc/))                                                                                                                             | Prevents subtle use-after-dispose / ownership mismatches when forwarding capability stubs as call arguments               |
| **HTTP Batch Promise Pipelining** | `newHttpBatchRpcSession` chains dependent calls (e.g., `examples/batch-pipelining`: 3 dependent calls) into a **single HTTP round trip** ([cloudflare/capnweb](https://github.com/cloudflare/capnweb), [Cloudflare Blog](https://blog.cloudflare.com/capnweb-javascript-rpc-library)) | Collapses auth → lookup → mutation waterfalls on cold mobile/high-latency links without maintaining a persistent socket   |
| **WebSocket Session Recovery**    | `examples/session-recovery` explicitly models what a WebSocket drop destroys (in-flight & ephemeral capability stubs) and how to re-establish state without sequence gaps ([cloudflare/capnweb](https://github.com/cloudflare/capnweb))                                               | Forces applications to treat remote object stubs as session-scoped and build idempotent re-bootstrap flows                |
| **Boundary Validation**           | Schema-less JSON means runtime input validation must be enforced at the RPC boundary (demonstrated in `examples/worker-react`) ([cloudflare/capnweb](https://github.com/cloudflare/capnweb))                                                                                          | TypeScript types erase at runtime—always validate untrusted browser parameters inside `RpcTarget` methods                 |

## 3. Trade-Offs & Failure Modes

- **Disconnection Destroys Live Capabilities**: Because object-capability references are tied to an active session, a mobile network switch or Cloudflare Durable Object hibernation/eviction invalidates live WebSocket stubs; applications must pair `capnweb` with an explicit reconnect/re-auth bootstrap (`session-recovery` pattern).
- **Schema-Less Runtime Trust Boundary**: Omitting `.capnp` schemas eliminates codegen friction in TypeScript, but shifts wire validation onto explicit runtime validators (Zod/Valibot/manual guards) at every public `RpcTarget` entrypoint.
- **Compatibility Date Drift**: Deploying `capnweb` on an older Worker with `compatibility_date < 2026-01-20` and without `rpc_params_dup_stubs` creates divergent stub-disposal semantics between Workers RPC and Cap'n Web.

## 4. Concrete Relevance to `developing-today/code` (`id`, `launchpad` & Cloudflare Workers)

- **Pin `compatibility_date >= 2026-01-20` Across Workers**: Any `id` or `launchpad` Worker exposing Durable Object or Service Binding capabilities over `capnweb` should enforce `compatibility_date >= "2026-01-20"` (or `rpc_params_dup_stubs`) in `wrangler.toml`.
- **Use HTTP Batch Pipelining for Cold Starts, WebSocket + Recovery for Sync**: Use `newHttpBatchRpcSession` for stateless single-RTT edge mutations and reserve persistent WebSocket `capnweb` sessions for live `id` collaboration backed by explicit reconnect recovery.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Workers RPC `RpcTarget` aliasing, automatic proxying for stubs/promises/Service Bindings/Durable Object stubs, `compatibility_date >= 2026-01-20` and `rpc_params_dup_stubs` flag (updated Dec 10, 2026), JSON pre/post-processing serialization, HTTP/WebSocket/`postMessage()` transports, `newHttpBatchRpcSession`, and `examples/` (`batch-pipelining`, `worker-react`, `session-recovery`) are verified directly from `capnweb.com`, `github.com/cloudflare/capnweb`, and `blog.cloudflare.com`.
