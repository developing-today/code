# Research Supplement: RFC 9113 HTTP/2 Flow Control, Rapid Reset (`CVE-2023-44487`) & MadeYouReset (`CVE-2025-55163`)

- **Batch**: `21513-b93` (`code-producer-seat`)
- **Track / Cells**: Track C (`C121`-`C123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP/2 flow control and stream-reset DoS mechanics from [RFC 9113: HTTP/2](https://www.rfc-editor.org/info/rfc9113/) (obsoleting RFC 7540 and RFC 8740), [MadeYouReset HTTP/2 Advisory (GHSA-mmxm-8w33-wc4h)](https://github.com/jetty/jetty.project/security/advisories/GHSA-mmxm-8w33-wc4h), [NCSC CVE-2025-55163 Summary](https://vulnerabilities.ncsc.nl/vulnerability.html?id=2025/cve-2025-55163), and [Varnish Enterprise HTTP/2 Changelog](https://docs.varnish-software.com/varnish-enterprise/changelog/). It documents `WINDOW_UPDATE` invariants and how both client-driven and server-induced stream resets bypass `SETTINGS_MAX_CONCURRENT_STREAMS`.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `WINDOW_UPDATE` & Connection-Level Flow Control

HTTP/2 multiplexes concurrent streams over a single TCP connection with two independent flow-control windows (per-stream and connection-wide):

- **Window Bounds (RFC 9113 Section 6.9 / 6.9.1)**: A `WINDOW_UPDATE` frame with an increment of `0`, or an increment that pushes a flow-control window above `2^31 - 1`, is a protocol/flow-control error.
- **Connection Window Accounting**: Every received `DATA` frame must be charged against the connection-level window (even if the stream is errored or closing); otherwise the server's view of the connection window drifts ahead of the client's and long-lived uploads stall waiting for a `WINDOW_UPDATE` that never arrives.
- **Deprecated `PRIORITY` Frames**: RFC 9113 deprecates HTTP/2 `PRIORITY` frames in favor of RFC 9218 Extensible Prioritization, though legacy parsers still encounter malformed `PRIORITY` frames (length != 5).

### 2.2 Rapid Reset (`CVE-2023-44487`) vs MadeYouReset (`CVE-2025-55163`)

`SETTINGS_MAX_CONCURRENT_STREAMS` (commonly ~100) only caps _simultaneously active_ streams at the protocol layer -- it does not stop a peer from opening and resetting thousands of streams per second while backend work continues in flight:

- **Rapid Reset (`CVE-2023-44487`)**: The client sends `HEADERS` immediately followed by client-originated `RST_STREAM`, freeing the stream slot immediately so the client stays under `SETTINGS_MAX_CONCURRENT_STREAMS` while saturating server CPU/backends. Mitigations rate-limit rapid client `RST_STREAM` frames arriving within a short threshold duration after `HEADERS`.
- **MadeYouReset (`CVE-2025-55163`)**: Bypasses client-`RST_STREAM` rate limiters by sending malformed RFC 9113 control frames that force the **server** to emit `RST_STREAM` on the client's behalf, freeing the stream slot without the client ever sending `RST_STREAM`. Primary RFC 9113 trigger primitives include:
  1. `WINDOW_UPDATE` with increment `0` or causing window overflow beyond `2^31 - 1` (Sections 6.9 / 6.9.1).
  2. `HEADERS` or `DATA` frames sent on a half-closed (remote) stream after `END_STREAM` (Section 5.1).
  3. `PRIORITY` frame with payload length other than `5` bytes (Section 6.3).

## 3. Server & Proxy Hardening Guardrails

| Hazard                                                      | Root Cause                                                                       | Guardrail                                                                                                                    |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Upload stalls on long-lived HTTP/2 connections              | Server drops `DATA` frames on errored streams without charging connection window | Charge **all** received `DATA` frames against the connection-level window before issuing `WINDOW_UPDATE`                     |
| Backend saturation via Rapid Reset (`CVE-2023-44487`)       | Unbounded client `HEADERS` + immediate `RST_STREAM` cycling                      | Rate-limit rapid `RST_STREAM` frames per connection and close abusive sessions with `GOAWAY(ENHANCE_YOUR_CALM)`              |
| Server-induced reset bypass (`CVE-2025-55163` MadeYouReset) | Counting only client-sent `RST_STREAM`, ignoring server-emitted `RST_STREAM`     | Count **both** client-initiated and server-initiated stream resets/control-frame errors against per-connection abuse budgets |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9113: HTTP/2](https://www.rfc-editor.org/info/rfc9113/)
- [MadeYouReset HTTP/2 Vulnerability Advisory (GHSA-mmxm-8w33-wc4h)](https://github.com/jetty/jetty.project/security/advisories/GHSA-mmxm-8w33-wc4h)
- [MadeYouReset Vulnerability Summary (CVE-2025-55163) -- NCSC](https://vulnerabilities.ncsc.nl/vulnerability.html?id=2025/cve-2025-55163)
- [Varnish Enterprise Changelog (HTTP/2 Rapid Reset & Window Accounting)](https://docs.varnish-software.com/varnish-enterprise/changelog/)
  `SETTINGS_MAX_CONCURRENT_STREAMS` (commonly ~100) only caps _simultaneously active_ streams at the protocol layer -- it does not stop a peer from opening and resetting thousands of streams per second while backend work continues in flight:
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Upload stalls on long-lived HTTP/2 connections | Server drops `DATA` frames on errored streams without charging connection window | Charge **all** received `DATA` frames against the connection-level window before issuing `WINDOW_UPDATE` |
  | Backend saturation via Rapid Reset (`CVE-2023-44487`) | Unbounded client `HEADERS` + immediate `RST_STREAM` cycling | Rate-limit rapid `RST_STREAM` frames per connection and close abusive sessions with `GOAWAY(ENHANCE_YOUR_CALM)` |
  | Server-induced reset bypass (`CVE-2025-55163` MadeYouReset) | Counting only client-sent `RST_STREAM`, ignoring server-emitted `RST_STREAM` | Count **both** client-initiated and server-initiated stream resets/control-frame errors against per-connection abuse budgets |
