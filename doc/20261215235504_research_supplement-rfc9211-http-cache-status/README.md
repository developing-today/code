# RFC 9211: The `Cache-Status` HTTP Response Header Field

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track E (`E301`-`E303`)
- **Batch**: `21513-b228` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Structured Fields Syntax

RFC 9211 (Nottingham; June 2022; Proposed Standard) standardizes how HTTP caches report their handling of a request/response pair, replacing ad-hoc headers such as `X-Cache` and `X-Cache-Hits`.

- **Syntax**: Conforms to RFC 8941 Structured Field Values as a **List**. Each list member identifies a cache (Token or String) in the delivery chain (ordered from origin-facing to client-facing as each cache appends its own member), parameterized with standardized keys:
  ```http
  Cache-Status: origin-shield; fwd=uri-miss; fwd-status=200; stored, edge-cdn; hit; ttl=42
  ```

## 2. Standard Parameters (Section 2)

| Parameter    | Type           | Semantics and Constraints                                                                                                                                                                    |
| ------------ | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `hit`        | Boolean        | `true` when the response was served from cache without forwarding upstream (includes cache-generated `304`/`206` or stale-if-error responses served locally). Mutually exclusive with `fwd`. |
| `fwd`        | Token          | Present when the request was forwarded upstream; value gives the **most specific** reason: `bypass`, `method`, `uri-miss`, `vary-miss`, `miss`, `request`, `stale`, `partial`.               |
| `fwd-status` | Integer        | HTTP status code returned by the next-hop server (meaningful only with `fwd`; defaults to the response status code if omitted; distinguishes upstream `304`/`206` revalidations).            |
| `ttl`        | Integer        | Remaining freshness lifetime in seconds as calculated by the cache (including heuristics/config) when sending headers; may be negative to indicate staleness.                                |
| `stored`     | Boolean        | `true` if the cache stored the forwarded response (meaningful only with `fwd`).                                                                                                              |
| `collapsed`  | Boolean        | Indicates request collapsing with concurrent in-flight upstream requests (`true` if reused, `false` if a new upstream request was needed; meaningful only with `fwd`).                       |
| `key`        | String         | Implementation-specific representation of the cache key used for lookup.                                                                                                                     |
| `detail`     | Token / String | Implementation-specific free-form diagnostic context.                                                                                                                                        |

## 3. Multi-Tier Observability Semantics

- **Hit vs. Revalidation**: A cached entry that required conditional validation upstream (`If-None-Match` -> upstream `304 Not Modified`) is **not** a `hit`; it reports `fwd=stale; fwd-status=304` (and `stored` if refreshed).
- **Origin-Shield Chains**: Because each intermediary appends a List member, operators can inspect a single `Cache-Status` header to separate edge misses from mid-tier shield hits (`edge; fwd=uri-miss; stored`, `shield; hit; ttl=300`).

## 4. Security and Information Disclosure (Section 6)

- Exposing `key`, `detail`, `ttl`, or `fwd=vary-miss` to unauthenticated clients can aid cache-poisoning reconnaissance and timing/probing attacks; RFC 9211 explicitly notes that merely obfuscating `key` does not mitigate this risk.
- **Mitigation**: Gate `Cache-Status` (or sensitive parameters such as `key` and `detail`) behind explicit debug authorization, stripping or omitting them on public production responses.

## 5. Primary Sources

- RFC 9211, The Cache-Status HTTP Response Header Field: https://www.rfc-editor.org/info/rfc9211/
  | Parameter | Type | Semantics and Constraints |
  | --- | --- | --- |
  | `hit` | Boolean | `true` when the response was served from cache without forwarding upstream (includes cache-generated `304`/`206` or stale-if-error responses served locally). Mutually exclusive with `fwd`. |
  | `fwd` | Token | Present when the request was forwarded upstream; value gives the **most specific** reason: `bypass`, `method`, `uri-miss`, `vary-miss`, `miss`, `request`, `stale`, `partial`. |
  | `fwd-status` | Integer | HTTP status code returned by the next-hop server (meaningful only with `fwd`; defaults to the response status code if omitted; distinguishes upstream `304`/`206` revalidations). |
  | `ttl` | Integer | Remaining freshness lifetime in seconds as calculated by the cache (including heuristics/config) when sending headers; may be negative to indicate staleness. |
  | `stored` | Boolean | `true` if the cache stored the forwarded response (meaningful only with `fwd`). |
  | `collapsed` | Boolean | Indicates request collapsing with concurrent in-flight upstream requests (`true` if reused, `false` if a new upstream request was needed; meaningful only with `fwd`). |
  | `key` | String | Implementation-specific representation of the cache key used for lookup. |
  | `detail` | Token / String | Implementation-specific free-form diagnostic context. |
