# Research Supplement: RFC 9209 HTTP `Proxy-Status` Response Header & Error Diagnostics

- **Batch**: `21513-b91` (`code-producer-seat`)
- **Track / Cells**: Track C (`C118`-`C120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9209: The Proxy-Status HTTP Response Header Field](https://www.rfc-editor.org/info/rfc9209/) (June 2022) and [HTTP Proxy-Status Reference](https://http.dev/proxy-status). It covers Structured Fields List ordering across multi-hop intermediaries, standard error and next-hop parameters, trailer field eligibility, and boundary redaction rules for internal network topology.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Structured Fields List & Hop Ordering

`Proxy-Status` is defined as an HTTP Structured Fields **List**. Each member is a String or Token identifying an intermediary that handled the response:

- **Origin-to-Client Ordering**: Members are ordered from the intermediary closest to the origin server (first) to the intermediary closest to the user agent (last). Each downstream proxy appends its own member as the response traverses back toward the client.
- **Origin Prohibition**: Origin servers **MUST NOT** generate `Proxy-Status`. Its sole purpose is attributing intermediary handling and proxy-originated errors when status codes like `502 Bad Gateway` or `504 Gateway Timeout` are otherwise ambiguous across multi-tier CDN/gateway chains.

### 2.2 Standard Parameters (Section 2.1)

Each list member may carry structured parameters describing what occurred at that hop:

- **`error`**: Token identifying a registered proxy error type, such as `dns_timeout`, `dns_error`, `connection_refused`, `connection_timeout`, `tls_protocol_error`, `tls_cert_error`, or `http_response_incomplete`.
- **`next-hop`**: String or Token identifying the upstream server or next intermediary to which the proxy attempted to forward the request.
- **`next-protocol`**: Byte Sequence or Token carrying the ALPN protocol identifier negotiated with the next hop.
- **`received-status`**: Integer recording the HTTP status code received from the next hop (useful when a proxy translates or overrides an upstream error).
- **`details`**: Quoted String containing human-readable diagnostic notes intended for operators rather than automated parsers.

### 2.3 Trailer Field Rules

An intermediary may emit `Proxy-Status` as an HTTP **trailer field** (for example, to report `http_response_incomplete` after response headers were already flushed) **ONLY IF** the same intermediary also generated a `Proxy-Status` header field containing the same member identifier.

### 2.4 Security & Information Disclosure (Section 4)

Verbose `next-hop` and `details` values can expose internal DNS names, private IP addresses, cluster topology, or TLS implementation details to external callers. Edge intermediaries facing untrusted clients should strip or redact internal `Proxy-Status` members and sensitive parameters before forwarding responses outside the trust boundary.

## 3. Operational Guardrails for Gateways & Proxies

| Hazard                                                | Root Cause                                                           | Guardrail                                                                                                                  |
| ----------------------------------------------------- | -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Ambiguous `502`/`504` triage across multi-hop proxies | Intermediaries omit structured error attribution                     | Emit `Proxy-Status` with standardized `error` tokens and `received-status` on proxy-generated failures                     |
| Invalid or silently dropped `Proxy-Status` trailers   | Streaming proxy sends trailer without a prior header member          | Pre-declare the intermediary's member in the initial `Proxy-Status` header before sending trailer diagnostics              |
| Internal topology leakage to public clients           | Edge reverse proxy forwards upstream `next-hop` / `details` verbatim | Strip or sanitize internal `Proxy-Status` entries at the external edge boundary while retaining them in internal telemetry |
| Origin servers spoofing proxy diagnostics             | Application layer emits `Proxy-Status` directly                      | Enforce RFC 9209 origin prohibition and strip untrusted upstream `Proxy-Status` headers at ingress                         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9209: The Proxy-Status HTTP Response Header Field](https://www.rfc-editor.org/info/rfc9209/)
- [Proxy-Status HTTP Header Reference -- http.dev](https://http.dev/proxy-status)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Ambiguous `502`/`504` triage across multi-hop proxies | Intermediaries omit structured error attribution | Emit `Proxy-Status` with standardized `error` tokens and `received-status` on proxy-generated failures |
  | Invalid or silently dropped `Proxy-Status` trailers | Streaming proxy sends trailer without a prior header member | Pre-declare the intermediary's member in the initial `Proxy-Status` header before sending trailer diagnostics |
  | Internal topology leakage to public clients | Edge reverse proxy forwards upstream `next-hop` / `details` verbatim | Strip or sanitize internal `Proxy-Status` entries at the external edge boundary while retaining them in internal telemetry |
  | Origin servers spoofing proxy diagnostics | Application layer emits `Proxy-Status` directly | Enforce RFC 9209 origin prohibition and strip untrusted upstream `Proxy-Status` headers at ingress |
