# Cap'n Web (`cloudflare/capnweb`, 2025–2026): Promise-Pipelining Object-Capability RPC for Browsers, Workers & P2P

- **Slug**: `capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [Cap'n Web vs `irpc` & gRPC-Web for `id` and Cloudflare Workers (Starter)](./capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter.md)
  - [Iroh 1.0 & `iroh-blobs` `irpc` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [UCAN 1.0 Delegation vs Meadowcap & NATS JWT](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)

## 1. Architecture & Protocol Design

Introduced by Kenton Varda at Cloudflare on September 22, 2025 (MIT license, pure TypeScript, **under 10 kB** minified+gzipped with zero dependencies), **Cap'n Web** adapts Cap'n Proto's object-capability RPC model to the web stack without external `.capnp` schemas ([Cloudflare Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)).

- **Promise Pipelining**: Dependent method calls chain into a **single network round trip** (`let user = api.createUser(...); let req = await user.sendFriendRequest("Bob");`), eliminating REST/GraphQL waterfall round trips while lazily sending `pull` messages only for promises the caller actually awaits.
- **Bidirectional Object-Capability Security**: Either peer can pass object stubs/references across the wire (symmetric client-server or P2P calls), eliminating confused-deputy ACL lookups because possession of an unforgeable session stub _is_ the authority to invoke it ([Cloudflare Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [py-capnweb Interop](https://www.reddit.com/r/Python/comments/1nv5lcw/pycapnweb_a_python_implementation_of_capn_webs/)).
- **JSON-Escaped Wire Encoding & Pluggable Transports**: Uses human-readable JSON with array-based escape sequences for non-JSON values (such as `Date` and remote capability stubs), running out of the box over **HTTP batch**, **WebSocket**, and **`postMessage()`** in browsers, Cloudflare Workers (`workerd`), and Node.js. It already underpins **Wrangler's remote bindings** feature, connecting local `workerd` instances to production Workers services ([Cloudflare Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [workerd compatibility-date.capnp](https://github.com/cloudflare/workerd/blob/main/src/workerd/io/compatibility-date.capnp)).
- **Cross-Language Interoperability**: Third-party implementations such as **`py-capnweb`** (`asyncio`, `v0.3.0+`) demonstrate full wire interop between Python backends and official TypeScript clients ([py-capnweb](https://www.reddit.com/r/Python/comments/1nv5lcw/pycapnweb_a_python_implementation_of_capn_webs/)).

## 2. Design Trade-offs & Active 2026 Failure Modes

Cloudflare explicitly labels Cap'n Web as experimental, and its live GitHub issue tracker (through November–December 2026) exposes concrete production edges ([cloudflare/capnweb Issues](https://github.com/cloudflare/capnweb/issues)):

| Area                          | Verified 2026 Status / Issue                                                                                                                                                                                             | Operational Impact                                                                                                                      |
| :---------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- |
| **Streaming & `RpcPromise`**  | Open issues `#311`, `#303`, `#297`, `#295` track `ReadableStream` failures on settled results/`map()`, `WritableStream` forwarding failures, locked-stream hangs, and native `Promise` breaking same-session pipelining. | Avoid relying on Cap'n Web for bulk binary streaming until stream forwarding stabilizes; keep bulk payloads on HTTP/R2 or `iroh-blobs`. |
| **Validation Overhead**       | `#320` reports `capnweb-validate` taking seconds on large stub-free payloads due to union error construction and unnecessary stub walks.                                                                                 | Benchmark schema validation cost before enabling `capnweb-validate` on large JSON responses.                                            |
| **WebSocket Lifecycle**       | `#153` tracks a client-side WebSocket session memory leak; `#141` notes `exportStub()` allocates duplicate export IDs; `#36` (WebSocket Hibernation) remains an open large feature.                                      | Long-lived Durable Object WebSocket sessions need careful stub disposal and hibernation planning.                                       |
| **Cap'n Proto / Wasm Bridge** | `#179` (Cap'n Proto bridge), `#181` (Cap'n Proto in Wasm), and `#309` (4-party capability reference equality) are tracked as roadmap features.                                                                           | True three/four-party Cap'n Proto Level 3 introduction and binary Wasm framing are not yet turnkey.                                     |

## 3. Cross-Platform, Wasm & Android Implications

- **Browsers & Cloudflare Workers**: Native fit (`< 10 kB`, zero deps, native `postMessage()` for Web Worker/iframe isolation).
- **Rust / Android**: No official Rust crate yet; Rust/Android clients either speak the JSON wire format directly or wait for the Cap'n Proto bridge (`#179`)—whereas `irpc` (Iroh's Rust RPC framing) already runs natively on Rust/QUIC/Android.

## 4. Concrete Relevance to Our Projects (`id`, `Launchpad`, `Super`, Cloudflare)

- **`Launchpad` & `Super` Edge APIs**: Cap'n Web over HTTP batch or WebSocket is an ultra-lightweight way for browser UIs to pipeline multi-step Cloudflare Worker / Durable Object calls in 1 RTT without GraphQL server complexity.
- **`id` Capability Composition**: Cap'n Web's session-scoped object capabilities complement persistent UCAN/Meadowcap tokens—use UCAN/Meadowcap for offline/cross-session delegation and Cap'n Web for live interactive Worker sessions.

## 5. Primary Citations & Links

1. [Cap'n Web: A new RPC system for browsers and web servers (Cloudflare Blog, Sep 2025)](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)
2. [cloudflare/capnweb GitHub Issues (Nov–Dec 2026)](https://github.com/cloudflare/capnweb/issues)
3. [cloudflare/workerd compatibility-date.capnp (Cap'n Web RPC alignment)](https://github.com/cloudflare/workerd/blob/main/src/workerd/io/compatibility-date.capnp)
4. [py-capnweb Python asyncio Interop Implementation (Oct 2025)](https://www.reddit.com/r/Python/comments/1nv5lcw/pycapnweb_a_python_implementation_of_capn_webs/)
