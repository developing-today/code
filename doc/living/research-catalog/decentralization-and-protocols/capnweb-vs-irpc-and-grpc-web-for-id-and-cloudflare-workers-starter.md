# Cap'n Web vs `irpc` and gRPC-Web for `id` and Cloudflare Workers (Starter Draft)

- **Slug**: `capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft — queued for `r2` RTT & payload benchmark)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Cap'n Web Promise-Pipelining Object-Capability RPC](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [Iroh 1.0 & `iroh-blobs` `irpc` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [UCAN 1.0 Delegation vs Meadowcap & NATS JWT](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)

## Research Questions for `r2`

1. **1-RTT Pipeline Gain**: Benchmark multi-step `Launchpad`/`Super` browser-to-Cloudflare-Worker workflows using Cap'n Web HTTP batching vs. standard REST/JSON and gRPC-Web.
2. **Stream & Hibernation Readiness**: Re-check `cloudflare/capnweb` issues `#36` (WebSocket Hibernation), `#153` (WS leak), `#303`/`#311` (`ReadableStream`), and `#320` (`capnweb-validate`) before production adoption.
3. **Rust Host Interop**: Evaluate whether `id` should bridge Cap'n Web at the Cloudflare Worker edge while keeping peer-to-peer Rust RPC on Iroh's `irpc`.
