# Track C Supplement (C94-C96): RFC 9218 Extensible Prioritization Scheme for HTTP

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Standards) -- `C94`, `C95`, `C96`
- **Created**: 2026-12-12T18:04:00Z

## 1. Scope & Motivation

HTTP/2's original dependency-tree priority scheme proved complex to implement
consistently across proxies and browsers and was deprecated in RFC 9113. RFC
9218 (June 2022) replaces it with a simple, version-independent Extensible
Prioritization Scheme built on Structured Fields Dictionaries, usable across
HTTP/1.1, HTTP/2, and HTTP/3 via the `Priority` header field and hop-by-hop
`PRIORITY_UPDATE` frames.

## 2. Core Parameters: Urgency (`u`) & Incremental (`i`) (`C94`)

| Parameter             | Type & Range                                 | Default (Request) | Scheduling Semantics                                                                                                                                                                                     |
| --------------------- | -------------------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`u` (Urgency)**     | Integer `0..7` (`0` = highest, `7` = lowest) | `3`               | Servers schedule lower-`u` responses strictly ahead of higher-`u` responses (e.g., `u=0` for HTML/CSS, `u=6` for background prefetch)                                                                    |
| **`i` (Incremental)** | Boolean (`i` = true, `i=?0` = false)         | `false` (`?0`)    | When `false`, deliver responses of equal urgency sequentially (FIFO) so each finishes fast; when `true`, interleave chunks round-robin for progressive rendering (e.g., progressive images or streaming) |

- Both parameters are encoded as an RFC 8941 Structured Fields Dictionary,
  e.g., `Priority: u=1, i`.
- Omitted parameters on a request imply defaults (`u=3, i=?0`), whereas omitted
  parameters on an HTTP response do **not** overwrite client defaults -- they
  leave the existing priority unchanged.

## 3. `Priority` Header vs `PRIORITY_UPDATE` Frame & Intermediaries (`C95`)

- **End-to-End vs Hop-by-Hop Signaling**:
  - The `Priority` HTTP header field is end-to-end: an intermediary forwarding
    only `Priority` preserves the original client's signal to the origin.
  - The `PRIORITY_UPDATE` frame (in HTTP/2 and HTTP/3) is hop-by-hop and allows
    a client or proxy to reprioritize an in-flight stream without modifying the
    end-to-end `Priority` header.
- **Origin Override Hints**: Origins can emit a `Priority` response header to
  advise CDNs/proxies how to schedule downstream delivery (for example,
  marking a critical API JSON response `u=0` or a large video segment `u=5, i`).

## 4. Operational Best Practices & Extensibility (`C96`)

- **Avoid Priority Inversion on Multiplexed Connections**: Keep render-blocking
  documents and stylesheets at `u=0..2` with `i=?0` so they complete before
  bulk media transfers (`u=4..6`).
- **Ignore Unknown Parameters Safely**: Because `Priority` is a Structured
  Fields Dictionary, servers and intermediaries MUST ignore unrecognized
  extension parameters (such as experimental rate hints) while continuing to
  honor `u` and `i`.

## 5. Primary References

- RFC 9218 -- Extensible Prioritization Scheme for HTTP (IETF Standards Track, June 2022):
  https://www.rfc-editor.org/info/rfc9218/
  | Parameter | Type & Range | Default (Request) | Scheduling Semantics |
  | --- | --- | --- | --- |
  | **`u` (Urgency)** | Integer `0..7` (`0` = highest, `7` = lowest) | `3` | Servers schedule lower-`u` responses strictly ahead of higher-`u` responses (e.g., `u=0` for HTML/CSS, `u=6` for background prefetch) |
  | **`i` (Incremental)** | Boolean (`i` = true, `i=?0` = false) | `false` (`?0`) | When `false`, deliver responses of equal urgency sequentially (FIFO) so each finishes fast; when `true`, interleave chunks round-robin for progressive rendering (e.g., progressive images or streaming) |
