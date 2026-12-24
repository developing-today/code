# Cap'n Web Workers RPC Stub Ownership & Session Recovery for id (Starter Draft)

- **Slug**: `capnweb-workers-rpc-stub-ownership-and-session-recovery-for-id-starter`
- **Category**: Edge RPC & Cloudflare Workers Engineering
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Cloudflare Cap'n Web & Workers RPC Interop (Dec 2026): RpcTarget Alias, Stub Ownership & Session Recovery](./capnweb-workers-rpc-interop-session-recovery-and-stub-ownership-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Establish the production Cap'n Web + Cloudflare Workers contract for `id` and `launchpad`:

1. **Runtime Alignment**: Pin `compatibility_date >= "2026-01-20"` (or `rpc_params_dup_stubs`) and add runtime parameter validation at every public `RpcTarget` boundary.
2. **Disconnect-Safe Sessions**: Implement a `session-recovery`-style reconnect bootstrap for WebSocket Durable Object stubs alongside `newHttpBatchRpcSession` for single-RTT cold mutations.
