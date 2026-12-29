# Track C Supplement (C73-C75): HTTP Range Requests (RFC 9110) -- 206 Partial Content, 416 & If-Range Guards

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, APIs, Networking & Transport Protocols) -- `C73`, `C74`, `C75`
- **Created**: 2026-12-12T10:13:00Z

## 1. Scope & Motivation

Resumable artifact downloads, media streaming, and large binary distribution
rely on HTTP byte-range requests (RFC 9110 Section 14) to fetch slices without
re-downloading entire payloads. Subtle off-by-one boundary bugs, 0-byte files,
in-place file overwrites behind CDNs, and abusive multi-range headers routinely
cause `416 Range Not Satisfiable` errors or silent file corruption when clients
splice chunks from different versions.

## 2. Core Headers & Status Codes (`C73`)

| Header / Status                     | Semantics (RFC 9110)                                                           | Operational Rule                                                                                                                             |
| ----------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Accept-Ranges: bytes` / `none`** | Advertises whether the server supports byte ranges on the resource             | Send `Accept-Ranges: none` when partial responses are unsupported; prefer sending in headers rather than trailers                            |
| **`Range: bytes=0-511`**            | 0-indexed, **inclusive** on both ends (`0-511` is 512 bytes)                   | An empty (0-byte) file has no byte `0`, so `Range: bytes=0-` is unsatisfiable                                                                |
| **`206 Partial Content`**           | Returns the requested slice with `Content-Range: bytes <first>-<last>/<total>` | Recipients MUST NOT recombine a `206` response with a stored representation if they do not understand the range unit                         |
| **`416 Range Not Satisfiable`**     | Requested range does not overlap available bytes                               | Include `Content-Range: bytes */<complete-length>` so clients learn the current total size                                                   |
| **`If-Range: "<etag>"`**            | Conditional guard paired with `Range` (requires a **strong** ETag, never `W/`) | If unchanged, return `206`; if changed, ignore `Range` and return `200 OK` with the full new resource instead of `416` or corrupted splicing |

Primary references:

- IETF RFC 9110 -- HTTP Semantics (Section 14, Range Requests): https://datatracker.ietf.org/doc/html/rfc9110
- `http.dev` -- `If-Range` Header Guide: https://http.dev/if-range
- `http.dev` -- `416 Range Not Satisfiable` Reference: https://http.dev/416

## 3. Common Edge Cases & Failure Modes (`C74`)

- **Silent Splice Corruption Without `If-Range`**: If an artifact is
  overwritten in place while a client resumes a download without `If-Range`,
  the client concatenates bytes from version 1 and version 2 into a corrupt
  file. Always pair resumable downloads with `If-Range` using a strong ETag
  (and immutable content-addressed URLs where possible).
- **0-Byte File `416` Loops**: Automated downloaders that unconditionally send
  `Range: bytes=0-` against an empty file trigger `416 Range Not Satisfiable`.
  Check `HEAD` `Content-Length` or fall back to a non-range `GET` on `416`.
- **Multi-Range Denial of Service**: Malicious requests containing hundreds of
  tiny or overlapping byte ranges can amplify server CPU and multipart framing
  overhead. Servers should cap allowed range counts or ignore excessive
  multi-range headers and return `200 OK` or `416`.

## 4. Range-Request Guidelines for ID (`C75`)

1. **Require Strong ETags and `If-Range` for Resumable Clients**: Reject weak
   validators (`W/`) in `If-Range` and fall back cleanly to `200 OK` full
   responses when the validator mismatches.
2. **Always Emit `Content-Range: bytes */<size>` on `416` Responses**: Give
   clients authoritative file-length feedback so they can distinguish already
   completed downloads from truncated files.
3. **Cap Multi-Range Requests at the Edge / Origin**: Enforce a strict maximum
   number of ranges per `Range` header (and coalesce or reject overlapping
   ranges) to prevent range-amplification DoS.
   | Header / Status | Semantics (RFC 9110) | Operational Rule |
   | --- | --- | --- |
   | **`Accept-Ranges: bytes` / `none`** | Advertises whether the server supports byte ranges on the resource | Send `Accept-Ranges: none` when partial responses are unsupported; prefer sending in headers rather than trailers |
   | **`Range: bytes=0-511`** | 0-indexed, **inclusive** on both ends (`0-511` is 512 bytes) | An empty (0-byte) file has no byte `0`, so `Range: bytes=0-` is unsatisfiable |
   | **`206 Partial Content`** | Returns the requested slice with `Content-Range: bytes <first>-<last>/<total>` | Recipients MUST NOT recombine a `206` response with a stored representation if they do not understand the range unit |
   | **`416 Range Not Satisfiable`** | Requested range does not overlap available bytes | Include `Content-Range: bytes */<complete-length>` so clients learn the current total size |
   | **`If-Range: "<etag>"`** | Conditional guard paired with `Range` (requires a **strong** ETag, never `W/`) | If unchanged, return `206`; if changed, ignore `Range` and return `200 OK` with the full new resource instead of `416` or corrupted splicing |
