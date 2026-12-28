# Track C Supplement (C58-C60): Server-Sent Events (SSE), EventSource & Last-Event-ID Resumption

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, P2P, Sync & Transport) -- `C58`, `C59`, `C60`
- **Created**: 2026-12-12T05:22:30Z

## 1. Scope & Motivation

Many real-time ID features -- live document presence notifications, background job
progress feeds, and change-stream invalidations -- only need server-to-client push
while client mutations travel over ordinary HTTP `POST`/`PATCH` requests. **Server-Sent
Events (SSE)** provides a lightweight, text-framed HTTP streaming protocol with
automatic browser reconnection and cursor resumption via `EventSource`.

## 2. SSE Wire Format & `EventSource` Semantics (`C58`)

| Protocol Element                  | Behavior                                                                              | Operational Detail                                                                    |
| --------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **Directionality**                | Strictly one-way (server -> client over HTTP)                                         | Pair with standard HTTP `POST`/`PATCH` for client-to-server commands                  |
| **`id:` Field & `Last-Event-ID`** | Sets the `EventSource` object's last event ID value                                   | Automatically sent by the browser on reconnect so the server can replay missed events |
| **`retry:` Field**                | Reconnection wait time in milliseconds (must be an integer; non-integers are ignored) | Allows the server to dynamically tune client reconnect backoff under load             |
| **Unknown Fields / Comments**     | Unknown field names are ignored; `:` comment lines act as keep-alives                 | Periodic comment heartbeats prevent idle NAT/proxy connection drops                   |

Primary references:

- MDN Using server-sent events (`EventSource`, `id`, `retry` fields): https://developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events
- MDN `ExtendableMessageEvent.lastEventId` (Service Worker SSE reference): https://developer.mozilla.org/en-US/docs/Web/API/ExtendableMessageEvent/lastEventId

## 3. HTTP/2 Multiplexing & Reverse-Proxy Pitfalls (`C59`)

- **Avoid HTTP/1.1 Connection Starvation**: Browsers cap concurrent HTTP/1.1
  connections per origin (typically 6), so multiple open tabs with SSE can exhaust the
  pool unless served over **HTTP/2 or HTTP/3** (where streams multiplex over one
  connection) or coordinated through a leader tab.
- **Disable Proxy Buffering**: Reverse proxies (Nginx, CDNs) buffer HTTP responses by
  default, delaying SSE frames until the buffer fills; send explicit flush/no-buffer
  headers (e.g., `Cache-Control: no-cache`, `X-Accel-Buffering: no`) and flush after
  every event frame.

## 4. Transport Recommendations for ID (`C60`)

1. **Prefer SSE for One-Way Change Feeds**: Use SSE over WebSockets for notification
   streams, AI/job progress updates, and cache-invalidation feeds to inherit standard
   HTTP auth, proxies, and automatic reconnect.
2. **Always Emit Monotonic `id:` Cursors**: Populate `id:` with a monotonic log offset
   or Lamport/HLC cursor so reconnecting clients send `Last-Event-ID` and catch up
   without a full state resync (falling back to snapshot reload if the cursor expired).
3. **Tune `retry:` Dynamically on Overload**: Emit a larger `retry:` interval (e.g.,
   5000-15000 ms) before graceful shutdown or under shedding so reconnecting clients do
   not stampede the server.
   | Protocol Element | Behavior | Operational Detail |
   | --- | --- | --- |
   | **Directionality** | Strictly one-way (server -> client over HTTP) | Pair with standard HTTP `POST`/`PATCH` for client-to-server commands |
   | **`id:` Field & `Last-Event-ID`** | Sets the `EventSource` object's last event ID value | Automatically sent by the browser on reconnect so the server can replay missed events |
   | **`retry:` Field** | Reconnection wait time in milliseconds (must be an integer; non-integers are ignored) | Allows the server to dynamically tune client reconnect backoff under load |
   | **Unknown Fields / Comments** | Unknown field names are ignored; `:` comment lines act as keep-alives | Periodic comment heartbeats prevent idle NAT/proxy connection drops |
