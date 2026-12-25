# Research Supplement: RFC 9218 Extensible Prioritization Scheme for HTTP

- **Batch**: `21513-b231` | **Track**: `E` (`E304`-`E306`)
- **Primary Source**: [RFC 9218: Extensible Prioritization Scheme for HTTP](https://www.rfc-editor.org/info/rfc9218)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. E304 -- Protocol Model and Structured Fields Syntax

RFC 9218 defines a version-independent, end-to-end HTTP prioritization scheme that replaces the complex HTTP/2 dependency tree (RFC 7540) with a flat, extensible key-value model encoded using HTTP Structured Fields (Dictionary syntax).

- **`Priority` Header Field**: Carried in HTTP/1.1, HTTP/2, and HTTP/3 requests and responses as a Structured Fields Dictionary. Unknown parameters MUST be ignored, allowing forward-compatible extensions.
- **Core Parameters**:
  - `u` (**urgency**): Structured Fields Integer in the closed range `0..7` (descending precedence: `0` is highest, `7` is lowest). Default is `3` when omitted or out of range. Level `7` is reserved for background tasks such as software updates or prefetching.
  - `i` (**incremental**): Structured Fields Boolean (`?1` / bare `i` for true, `?0` for false; default `false`). Signals whether a recipient can process response bytes incrementally as they arrive (e.g., progressive images, HTML streaming, or fair `CONNECT` tunnel scheduling) rather than waiting for full completion.
- **Advisory Semantics**: Priority parameters are non-binding scheduling hints, not strict delivery-order guarantees. Servers and intermediaries MAY reprioritize responses to prevent starvation or enforce local policy.

## 2. E305 -- Wire Framing and Legacy HTTP/2 Transition

- **`PRIORITY_UPDATE` Frames**: HTTP/2 and HTTP/3 define `PRIORITY_UPDATE` frames (`0x10` for request streams in HTTP/2; `0x0f0700` for request streams and `0x0f0701` for push streams in HTTP/3) carrying a 31-bit Prioritized Element ID and an ASCII Structured Fields Priority Field Value. These allow dynamic reprioritization after the initial request headers are sent (for example, when a browser scrolls an image into or out of the viewport).
- **Disabling RFC 7540 Priority Trees**: Endpoints advertise `SETTINGS_NO_RFC7540_PRIORITIES = 1` (`0x9` in HTTP/2) to signal that legacy dependency-tree `PRIORITY` frames and header-block priority fields are unused and SHOULD be ignored, avoiding conflicting scheduler state.
- **Client/Server Parameter Merging**: Origin servers can emit a `Priority` response header to guide downstream caches and CDNs. Intermediaries merge client request signals with server response signals -- for instance, honoring a server's `u` override while preserving the client's `i` flag when the server omitted `i`.

## 3. E306 -- Scheduling Trade-Offs and Spec-Gen Invariants

- **Sequential vs. Interleaved Multiplexing**: For non-incremental responses (`i=?0`) at the same urgency `u`, servers SHOULD serve streams sequentially (typically in stream-ID order) so each response finishes faster instead of stalling all peers at 90% completion. For incremental responses (`i=?1`) at the same `u`, servers SHOULD share bandwidth concurrently (e.g., round-robin) so every stream makes steady progress.
- **Starvation and Fairness**: Strictly serving lower `u` before higher `u` can starve `u=6`/`u=7` background streams under sustained `u=0` load; production schedulers bound starvation using weighted fair queuing or periodic credit grants while keeping `u=0` control-plane frames responsive.
- **Deterministic Parser Contracts**: Any spec-gen model of RFC 9218 MUST enforce: (1) default `u=3, i=false` on parse errors or out-of-range integers (`<0` or `>7`), (2) idempotent last-write-wins updates when multiple `PRIORITY_UPDATE` frames target the same stream ID, and (3) strict separation between advisory scheduling priority and protocol flow-control windows.
