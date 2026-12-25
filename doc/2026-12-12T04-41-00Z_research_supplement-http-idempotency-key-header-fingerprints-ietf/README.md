# Track A Supplement (A61-A63): IETF Idempotency-Key HTTP Header, Fingerprints & Retry-Safe Mutations

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Core Architecture, Data Model, CRDTs & Local-First) -- `A61`, `A62`, `A63`
- **Created**: 2026-12-12T04:41:00Z

## 1. Scope & Motivation

When an offline-capable ID client flushes queued `POST` or `PATCH` mutations over an
unreliable mobile or Wi-Fi connection, a dropped response leaves the client unsure
whether the server committed the write. Without server-side idempotency tracking,
retrying creates duplicate records or double-applies side effects. The IETF HTTPAPI
Working Group draft (`draft-ietf-httpapi-idempotency-key-header-09`, work in progress)
standardizes the `Idempotency-Key` HTTP request header for fault-tolerant retries.

## 2. `Idempotency-Key` Contract & Safeguards (`A61`)

| Mechanism                      | Specification Guidance (`draft-ietf-httpapi-idempotency-key-header-09`)                                                   | Operational Purpose                                                                                  |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **`Idempotency-Key` Header**   | Opaque client-generated unique token (UUID per RFC 9562 or high-entropy random string recommended) sent on `POST`/`PATCH` | Lets the server recognize retries of the exact same logical mutation                                 |
| **Idempotency Fingerprint**    | Server-computed checksum/digest of request payload (or selected fields) stored alongside the key                          | Detects accidental key reuse with a _different_ payload and rejects with `422 Unprocessable Content` |
| **Composite Cache Lookup Key** | Combine client-supplied `Idempotency-Key` with server-known client/tenant attributes                                      | Prevents cross-tenant key collisions and stops predictable keys from being guessed across accounts   |
| **Expiration Policy**          | Time-based TTL published in API documentation                                                                             | Bounds idempotency store growth so expired keys can be purged cleanly                                |

Primary references:

- IETF Datatracker `draft-ietf-httpapi-idempotency-key-header` (work in progress, rev 09): https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/
- IETF HTML draft text (`draft-ietf-httpapi-idempotency-key-header-09`): https://datatracker.ietf.org/doc/html/draft-ietf-httpapi-idempotency-key-header

## 3. Distinguishing Retries from Key-Reuse Bugs (`A62`)

- **Different Keys, Identical Payloads**: Per the IETF draft, requests carrying
  different `Idempotency-Key` values are distinct operations and MUST each be processed
  even if their payload fingerprints match.
- **Same Key, Different Payload**: If a client reuses an unexpired `Idempotency-Key`
  with a mismatched payload fingerprint, the server rejects the request (e.g.,
  `422 Unprocessable Content` with a `Link: <...>; rel="describedby"` header) rather
  than silently returning a stale cached response.
- **Client Entropy**: Avoid predictable sequential keys (like `"tenant-4821:1007"`);
  generate a fresh RFC 9562 UUID per logical mutation before the first send attempt and
  persist it in the local client outbox until acknowledged.

## 4. API & Sync Design Recommendations for ID (`A63`)

1. **Require `Idempotency-Key` on All Non-Idempotent Sync Mutations**: Attach a
   client-generated UUID to every queued `POST`/`PATCH` in the local-first sync queue
   and reuse that exact key across network retries.
2. **Scope Server Cache Keys by `(tenant_id, user_id, route, idempotency_key)`**:
   Store the SHA-256 payload fingerprint and final HTTP response atomically in the same
   database transaction as the mutation so retries replay the exact status and body.
3. **Document & Enforce Bounded TTLs**: Publish a clear key retention window (e.g.,
   24-72 hours) and purge expired idempotency records via scheduled cleanup.
   | Mechanism | Specification Guidance (`draft-ietf-httpapi-idempotency-key-header-09`) | Operational Purpose |
   | --- | --- | --- |
   | **`Idempotency-Key` Header** | Opaque client-generated unique token (UUID per RFC 9562 or high-entropy random string recommended) sent on `POST`/`PATCH` | Lets the server recognize retries of the exact same logical mutation |
   | **Idempotency Fingerprint** | Server-computed checksum/digest of request payload (or selected fields) stored alongside the key | Detects accidental key reuse with a _different_ payload and rejects with `422 Unprocessable Content` |
   | **Composite Cache Lookup Key** | Combine client-supplied `Idempotency-Key` with server-known client/tenant attributes | Prevents cross-tenant key collisions and stops predictable keys from being guessed across accounts |
   | **Expiration Policy** | Time-based TTL published in API documentation | Bounds idempotency store growth so expired keys can be purged cleanly |
