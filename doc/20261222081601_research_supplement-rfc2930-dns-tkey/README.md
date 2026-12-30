# Research Supplement: RFC 2930 -- Secret Key Establishment for DNS (`TKEY` RR)

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track E (`E703-E705`)
- **Primary Standard**: IETF RFC 2930 (September 2000), _Secret Key Establishment for DNS (TKEY RR)_
- **Related Standards**: RFC 8945 (TSIG), RFC 3645 (`GSS-TSIG` -- uses `TKEY` Mode 3), RFC 2931 (`SIG(0)`)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

`TSIG` (RFC 8945) authenticates DNS messages using shared symmetric keys, which traditionally had to be provisioned out of band on both client and server. RFC 2930 defines the **`TKEY` meta-RR (`TYPE = 249`)** to negotiate, establish, or delete shared secret keys **in-band** over standard DNS queries (`QTYPE = TKEY`). In modern deployments, `TKEY` Mode 3 (`GSS-API`) is the foundation of Active Directory / Kerberos dynamic DNS updates (`GSS-TSIG`, RFC 3645).

## 2. `TKEY` Resource Record Wire Format (`TYPE = 249`)

`TKEY` is a meta-RR (never stored in zone files or cached as authoritative data); `CLASS` MUST be `ANY` (`255`) and `TTL` MUST be `0`:

| Field                       | Wire Type           | Semantics                                                                                  |
| :-------------------------- | :------------------ | :----------------------------------------------------------------------------------------- |
| `Algorithm`                 | Domain Name         | Algorithm name for the negotiated key (e.g., `gss-tsig.`, `hmac-sha256.`).                 |
| `Inception`                 | 32-bit unsigned     | UTC epoch seconds when the key becomes valid.                                              |
| `Expiration`                | 32-bit unsigned     | UTC epoch seconds when the key expires.                                                    |
| `Mode`                      | 16-bit unsigned     | Key agreement / lifecycle mode (1..5).                                                     |
| `Error`                     | 16-bit unsigned     | Extended RCODE (`0` = NOERROR, `19` = `BADMODE`, `20` = `BADNAME`, `21` = `BADALG`, etc.). |
| `Key Size` / `Key Data`     | 16-bit len + octets | Keying material or opaque GSS-API context token.                                           |
| `Other Size` / `Other Data` | 16-bit len + octets | Mode-specific auxiliary data (often empty).                                                |

## 3. `TKEY` Modes (RFC 2930 Section 2.5)

| Mode | Name                    | Usage and Security Requirements                                                                                                                              |
| :--- | :---------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `1`  | Server assignment       | Server generates and returns a secret key; response MUST be encrypted/protected externally (rarely used).                                                    |
| `2`  | Diffie-Hellman exchange | Client and server exchange DH public keys (`KEY` RRs) to derive a shared secret.                                                                             |
| `3`  | **GSS-API negotiation** | Exchanges opaque Kerberos/SPNEGO GSS-API tokens inside `Key Data` to establish a `GSS-TSIG` security context (RFC 3645). Dominant production mode.           |
| `4`  | Resolver assignment     | Client supplies key material in the query; query MUST be protected externally.                                                                               |
| `5`  | **Key deletion**        | Deletes an existing named `TKEY`-established key before its `Expiration`; MUST be authenticated (e.g., signed with `TSIG` using the key itself or `SIG(0)`). |

## 4. Operational and Security Requirements

1. **Key Name Uniqueness**: The `TKEY` RR owner name becomes the `TSIG` key name. If a client proposes a name that collides with an active key on the server, the server returns `BADNAME (20)` (or appends a unique suffix per mode rules).
2. **Mandatory Authentication for Deletion (Mode 5)**: Unauthenticated Mode 5 deletion requests MUST be rejected so off-path attackers cannot revoke active `TSIG` keys and cause DoS.
3. **Strict Lifetime Enforcement**: Servers MUST evict negotiated keys once `current_time > Expiration` and bound maximum key lifetime to prevent unbounded memory growth from stale sessions.
4. **No Caching / Zone Persistence**: Resolvers and authoritative servers MUST treat `TKEY` strictly as a hop-by-hop meta-RR (`CLASS = ANY`, `TTL = 0`) and never cache it in DNS caches.

## 5. Implementation & Audit Checklist for Spec-Gen

- Validate `TYPE == 249`, `CLASS == ANY (255)`, and `TTL == 0` on all `TKEY` records; return `FORMERR` on malformed meta-RRs.
- Return `BADMODE (19)` for unsupported `Mode` values and `BADALG (21)` for unsupported algorithm names.
- Require cryptographic authentication (`TSIG` or `SIG(0)`) on Mode 5 key-deletion requests.
- Enforce bounded key-store capacity and automatic eviction upon `Expiration`.
