# RFC 8673: HTTP Random Access and Live Content

- **Batch**: `21513-b251` (`Track E`, cells `E331`-`E333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - C. Pratt, D. Thaler, "HTTP Random Access and Live Content", RFC 8673 (Experimental, November 2019): https://www.rfc-editor.org/info/rfc8673/
  - IETF Datatracker history for RFC 8673: https://datatracker.ietf.org/doc/rfc8673/history/

## 1. Problem: Byte-Range Streaming Over Growing Representations

Standard HTTP range requests (`Range: bytes=start-end` or open-ended `Range: bytes=start-`) assume a fixed-length representation whose current end terminates the `206 Partial Content` response. For continuously aggregating or live-appended resources (such as live media streams, append-only event logs, or rolling capture files), clients either had to poll repeatedly or forego random byte-offset seeking.

RFC 8673 defines backward-compatible semantics allowing HTTP clients and servers to perform random-access `GET` and `HEAD` byte-range requests starting at an arbitrary offset and streaming indefinitely as new bytes are appended.

## 2. Signaling Indeterminate-Length Live Responses

1. **Client request**: The client indicates willingness to receive an indeterminate-length aggregating response by specifying a very large `last-byte-pos` (for example, `999999999999`) in the `Range` header:
   ```http
   GET /resource HTTP/1.1
   Host: example.com
   Range: bytes=1230000-999999999999
   ```
2. **Supporting server response**: A server streaming live appended data echoes the client's very large `last-byte-pos` with an unknown complete-length (`*`) in `Content-Range`, omits `Content-Length`, and frames the body with HTTP/1.1 **chunked transfer coding** (a zero-length chunk signals stream termination):
   ```http
   HTTP/1.1 206 Partial Content
   Content-Range: bytes 1230000-999999999999/*
   Transfer-Encoding: chunked
   ```
3. **Graceful fallback**: A server that does not support RFC 8673 live streaming simply returns the currently satisfiable byte range (just as for a normal open-ended range request), preserving interoperability with standard HTTP caches and origin servers.

## 3. Live-Edge Discovery & Sliding-Window Resources via `HEAD`

Clients that want to join at the live point (receiving only newly appended bytes) or inspect a rolling time-shift buffer probe the resource with `HEAD` and `Range: bytes=0-`:

- **Appending resource**:
  - `HEAD /resource` with `Range: bytes=0-` returns `206 Partial Content` and `Content-Range: bytes 0-1234567/*`.
  - The client then issues `GET /resource` with `Range: bytes=1234567-999999999999` to stream newly appended bytes from the live edge.
- **Sliding-window (rolling) resource**:
  - When older bytes are pruned from the head of the buffer, `HEAD` returns the currently retained window, e.g. `Content-Range: bytes 1000000-1234567/*`, advancing to `1010000-1244567/*` and `1020000-1254567/*` over time (the window width need not remain constant).
  - A subsequent `GET` with `Range: bytes=1020000-999999999999` immediately delivers the buffered bytes (`1020000-1254567`) and continues streaming newly aggregated data as it arrives.

## 4. Implementation & Intermediary Considerations

- **No `Content-Length`**: Sending `Content-Length` with an indeterminate live range breaks streaming semantics; use chunked transfer coding (HTTP/1.1) or native stream framing (HTTP/2 and HTTP/3).
- **`Content-Encoding` interaction**: Byte ranges always apply to the transferred representation bytes (post-compression when `Content-Encoding` is active), so live random-access streams typically use `identity` encoding or independently seekable container frames.
