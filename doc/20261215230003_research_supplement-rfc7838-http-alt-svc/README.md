# RFC 7838: HTTP Alternative Services (`Alt-Svc`)

- **Batch**: `21513-b226` (`offset-producer-seat`, Track E `E298`-`E300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: M. Nottingham, P. McManus, and J. Reschke, IETF RFC 7838 (April 2016), _HTTP Alternative Services_ (`https://httpwg.org/specs/rfc7838.html`)

## 1. Origin-Granularity Protocol & Location Discovery

RFC 7838 defines **Alternative Services**, enabling an HTTP origin (e.g., `("https", "www.example.com", "443")`) to advertise that its resources are authoritatively available at another `(protocol-id, host, port)` tuple -- most commonly used to upgrade HTTP/1.1 or HTTP/2 clients to HTTP/3 (`h3=":443"`) or offload traffic to a separate edge host.

Alternative services apply strictly at **origin granularity**; they cannot be scoped to individual URL paths.

## 2. The `Alt-Svc` Header Field and Caching Parameters

`Alt-Svc` may appear in any HTTP response regardless of status code:

```http
Alt-Svc: h3=":443"; ma=2592000; persist=1
Alt-Svc: h2="alt.example.com:8000", h2=":443"
Alt-Svc: clear
```

- **`ma` (max-age)**: Freshness lifetime in delta-seconds. When omitted, the default freshness lifetime is **24 hours** (86,400 seconds) from response generation.
- **`persist=1`**: Hints that the cached alternative service should survive client network configuration changes (e.g., Wi-Fi to cellular transitions). Only `"1"` is defined; clients MUST ignore any other `persist` value and SHOULD evict entries lacking `persist=1` when network state changes.
- **`clear`**: Invalidates all previously cached alternative services for that origin, returning the client to the original endpoint.

## 3. HTTP/2 `ALTSVC` Frame, `Alt-Used`, and `421 Misdirected Request`

- **HTTP/2 `ALTSVC` frame (Section 4)**: Processed hop-by-hop and sent only from server to client (servers MUST ignore it). On stream `0`, the `Origin` field MUST be non-empty; on streams `> 0`, `Origin` MUST be empty (otherwise the frame is invalid and MUST be ignored).
- **`Alt-Used` request header (Section 5)**: Clients SHOULD include `Alt-Used: <host>[:<port>]` on requests sent over an alternative service so the alternative server can identify the chosen endpoint (analogous to `Host`).
- **`421 Misdirected Request` (Section 6)**: If an alternative server is not authoritative for the request's origin, it returns `421`. Clients MAY retry the request at another alternative or the origin regardless of method idempotency, and MUST ignore any `Alt-Svc` header carried on a `421` response.

## 4. Security Requirement: Host Authentication

Before using an alternative service for an `https` origin, the client MUST verify that the alternative endpoint presents a valid TLS certificate authoritative for the **origin's** hostname (using SNI for the origin) -- never trusting an unauthenticated `Alt-Svc` redirect across origins.

- **Primary Source**: M. Nottingham, P. McManus, and J. Reschke, IETF RFC 7838 (April 2016), _HTTP Alternative Services_ (`https://httpwg.org/specs/rfc7838.html`)
