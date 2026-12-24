# Research Supplement: RFC 9110 -- `Accept-Ranges` & `Content-Range` Partial Transfers

- **Batch**: `21513-b168` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E220`-`E222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (STD 97, June 2022), focusing on Section 14.2 (`Range`), Section 14.3 (`Accept-Ranges`), and Section 14.4 (`Content-Range`), clarifying advisory range advertisement, `HEAD` vs `GET` range probing pitfalls, and `206 Partial Content` vs `416 Range Not Satisfiable` framing.

## 2. Advisory `Accept-Ranges` Signaling (`E220`)

- **Range-support advertisement (Section 14.3)**: An origin server that supports range requests MAY send `Accept-Ranges: bytes` (or another registered range unit), or emit `Accept-Ranges: none` to advise clients not to attempt range requests on the resource.
- **Advisory, not a prerequisite**: Clients MAY issue range requests without first observing `Accept-Ranges`, and servers MAY ignore `Range` and return `200 OK`. Because Section 14.2 defines range handling only for `GET` and Section 9.3.2 makes `HEAD`/`GET` header parity a `SHOULD` rather than a `MUST`, gating ranged downloads strictly on `HEAD` returning `Accept-Ranges: bytes` can produce false negatives against origins or registries that only advertise or honor ranges on `GET`.

## 3. `Content-Range` Grammar: `range-resp` vs `unsatisfied-range` (`E221`)

- **Satisfied partial responses (`206 Partial Content`, Section 14.4)**: Single-part `206` responses carry `Content-Range: bytes <first-byte-pos>-<last-byte-pos>/<complete-length | *>`, where `last-byte-pos >= first-byte-pos` and `*` is allowed when the server does not know the complete representation length.
- **Unsatisfied range responses (`416 Range Not Satisfiable`)**: Unsatisfied requests carry the `unsatisfied-range` form `Content-Range: bytes */<complete-length>` (for example, `bytes */0` for a zero-length representation). An `unsatisfied-range` payload belongs exclusively on `416`, never on `206`.
- **Multi-range responses**: Requests for multiple disjoint byte ranges may return `Content-Type: multipart/byteranges` (Section 14.6), where each part carries its own `Content-Range`.

## 4. Safe Resumption & Strong Validator Guardrails (`E222`)

- **Guard partial splices with `If-Range` (Section 13.1.5)**: When resuming an interrupted download with `Range: bytes=<pos>-`, clients should pair the request with `If-Range` carrying a strong validator (an `ETag` without the `W/` weakness prefix) so that if the representation mutated on the origin or CDN between requests, the server returns a fresh `200 OK` instead of splicing mismatched bytes.
- **Verify returned byte offsets**: Clients performing random-access seeking must verify that the `Content-Range` `first-byte-pos` matches the requested offset and never read past the declared span.

## 5. Actionable Engineering Takeaways

1. **Probe range support with `GET` + `Range: bytes=0-0` when `HEAD` omits `Accept-Ranges`**: Avoid hard-failing on missing `HEAD` headers; treat `206` as proof of support and `200` as graceful non-support.
2. **Reject `bytes */N` on `206` and verify `first-byte-pos` strictly**: Protects seekable readers against misconfigured proxies or sliding-window caches.
3. **Always attach `If-Range` with a strong `ETag` on resume**: Prevents silent file corruption when an upstream artifact is overwritten mid-transfer.

## 6. References

- [RFC 9110: HTTP Semantics (IETF Datatracker HTML)](https://datatracker.ietf.org/doc/html/rfc9110)
- [`astral-sh/uv#18998`: RFC 9110 `HEAD` vs `GET` Range Probing Analysis](https://github.com/astral-sh/uv/issues/18998)
