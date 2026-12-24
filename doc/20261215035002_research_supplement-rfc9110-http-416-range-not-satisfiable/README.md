# Research Supplement: RFC 9110 Section 15.5.17 (`416 Range Not Satisfiable`) & Section 14.4 (`Content-Range`)

- **Batch**: `21513-b188` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E247`-`E249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/rfc9110/) (Section 14 Range Requests, Section 14.4 `Content-Range`, and Section 15.5.17 `416 Range Not Satisfiable`), the historical range-request specification [draft-ietf-httpbis-range-00](https://datatracker.ietf.org/doc/draft-ietf-httpbis-range/00/), and the reciprocal upload extension [draft-martinez-partial-content-uploads-00](https://www.ietf.org/archive/id/draft-martinez-partial-content-uploads-00.html).

## 2. `416 Range Not Satisfiable` Trigger Conditions (`E247`)

- **Unsatisfiable range selectors**: A server responds with `416 Range Not Satisfiable` when none of the ranges in the request's `Range` header field overlap the current extent of the selected representation, or when the requested set of ranges has been rejected due to invalid ranges or excessive overlapping/small-range requests.
- **Byte-range mismatch vs representation change**: Common triggers include requesting a byte offset beyond the current representation length (including requesting any byte range on a zero-length representation) or resuming a download against a resource that shrank without a matching `If-Range` validator.

## 3. Mandatory `Content-Range` Unsatisfied-Range Form (`E248`)

- **Advertising current representation length**: Under RFC 9110 Section 14.4 and Section 15.5.17, a server generating a `416` response for a byte-range request SHOULD send a `Content-Range` header field using the `unsatisfied-range` form (`Content-Range: bytes */<complete-length>`, e.g., `bytes */0` or `bytes */1024`).
- **Client recovery contract**: Inspecting `complete-length` in the `416` response lets clients distinguish an empty resource, a truncated/shrunk file, or a stale resume offset without issuing an extra `HEAD` round-trip.

## 4. Partial-Content Upload Semantics (`E249`)

- **Reciprocal upload validation**: As documented in [draft-martinez-partial-content-uploads-00](https://www.ietf.org/archive/id/draft-martinez-partial-content-uploads-00.html), resumable upload endpoints applying RFC 9110 Section 14.4 `Content-Range` semantics likewise return `416 Range Not Satisfiable` when an uploaded byte-range is invalid or its `complete-length` disagrees with the server's tracked resource size.
- **Re-synchronizing offsets**: Clients receiving `416` during resumable downloads or uploads should parse the returned `Content-Range` header's `complete-length` (and verify entity validators such as `ETag` via `If-Range` or `If-Match`) before retrying from a corrected offset.

## 5. Actionable Engineering Takeaways

1. **Always emit `Content-Range: bytes */<length>` on `416` responses**: Gives resuming clients immediate visibility into the actual representation size, including `bytes */0` for empty payloads.
2. **Pair resumable `Range` requests with `If-Range`**: Ensures that if the resource changed between chunks, the server returns a fresh `200 OK` instead of splicing mismatched bytes or failing unexpectedly with `416`.
3. **Guard against range-amplification DoS**: Reject abusive requests with many overlapping or tiny ranges using `416` (or ignore `Range` and serve `200 OK`) rather than allocating unbounded multipart buffers.

## 6. References

- [IETF Datatracker: RFC 9110 -- HTTP Semantics](https://datatracker.ietf.org/doc/rfc9110/)
- [IETF Internet-Draft: Partial Content Uploads in HTTP (`draft-martinez-partial-content-uploads-00`)](https://www.ietf.org/archive/id/draft-martinez-partial-content-uploads-00.html)
- [IETF Datatracker: HTTP Range Requests (`draft-ietf-httpbis-range-00`)](https://datatracker.ietf.org/doc/draft-ietf-httpbis-range/00/)
