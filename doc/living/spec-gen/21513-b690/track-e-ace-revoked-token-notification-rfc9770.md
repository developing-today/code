# RFC 9770: Notification of Revoked Access Tokens in the ACE Framework

- **Track / Cells**: Track E (`E913-E915`)
- **Batch**: `21513-b690` (`offset-producer-seat`)
- **Primary Source**: [RFC 9770](https://www.rfc-editor.org/info/rfc9770/) -- M. Tiloca, F. Palombini, S. Echeverria, G. Lewis, IETF ACE WG, June 2025, Proposed Standard (DOI `10.17487/RFC9770`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Protocol Model

RFC 9770 extends ACE-OAuth (RFC 9200) so an Authorization Server (AS) can notify registered devices (clients and Resource Servers) and authorized administrators about revoked, non-expired access tokens via a **Token Revocation List (TRL)** exposed at a CoAP TRL endpoint (default url-path `/revoke/trl`). Devices can poll via `GET` or subscribe via CoAP Observe (`Observe: 0`, RFC 7641), avoiding extra endpoints on constrained devices and complementing token introspection.

All TRL endpoint traffic MUST be encrypted, integrity-protected, replay-protected, and request-response bound (e.g., DTLS/TLS with mutual auth or OSCORE/EDHOC). Registered devices receive only their pertaining subset of the TRL; administrators receive the full TRL.

## 2. Token Issuance Constraints and Token Hash Computation

To prevent active adversaries from mutating unprotected headers or CBOR tags to desynchronize token hashes between the AS, client, and RS:

- **Integrity-Protected Headers Only**: All header parameters MUST reside in integrity-protected fields.
- **CWT Rules**: Every `unprotected` map MUST be empty (`0xa0`). The CWT MUST be wrapped in exactly two nested definite-length minimum-encoded CBOR tags: inner COSE tag (e.g., `16` encoded as `0xd0` for `COSE_Encrypt0`) and outer CWT tag `61` (`0xd83d`), with no further tagging.
- **JWT / JSON Token Rules**: Standard JWT compact serialization (JWS/JWE) is protected by construction; JSON serialization MUST NOT include unprotected headers or per-recipient `header` members.
- **Hash Input & Algorithm**:
  - For CBOR AS-to-Client responses (`application/ace+cbor`), `HASH_INPUT` is the UTF-8 bytes of the unpadded `base64url` encoding of the `access_token` byte string.
  - For JSON AS-to-Client responses (`application/ace+json`), `HASH_INPUT` is the UTF-8 bytes of the `access_token` text string.
  - Because an RS using JWTs may not know whether the AS sent CBOR or JSON to the client, a JWT-consuming RS MUST compute and store **both** token hashes unless certain of the encoding (CWT-consuming RSs need only one hash).
  - Token hashes are computed in binary format per RFC 6920 Section 6 (embedding the hash algorithm ID in byte 0); `sha-256` is mandatory to implement.

## 3. TRL Endpoint Operations and CBOR Wire Format

The TRL endpoint supports `GET` only and returns `2.05 Content` with Content-Format `262` (`application/ace-trl+cbor`) carrying a CBOR map:

| Parameter  | CBOR Key | CBOR Type             | Usage                                                                         |
| ---------- | -------- | --------------------- | ----------------------------------------------------------------------------- |
| `full_set` | `0`      | array of `bytes`      | Unordered set of pertaining revoked token hashes (Full query, REQUIRED on AS) |
| `diff_set` | `1`      | array of `diff_entry` | Reverse-chronological `[removed, added]` patch pairs (Diff query, OPTIONAL)   |
| `cursor`   | `2`      | `null` or `uint`      | Current `last_index` / batch index (Cursor extension, OPTIONAL)               |
| `more`     | `3`      | `bool`                | `true` if further diff entries remain beyond `MAX_DIFF_BATCH`                 |

### Query Modes and Cursor Extension

- **Full Query**: `GET /revoke/trl` returns `full_set` (plus `cursor` if Cursor extension is supported).
- **Diff Query (`?diff=N`)**: AS retains up to `MAX_N >= 1` chronological update items per requester. `diff=0` requests up to `MAX_N`; `diff=N` requests `min(N, MAX_N, SIZE)` entries in reverse chronological order.
- **Cursor Extension (`?diff=N&cursor=P`)**: Assigns wraparound `index` in `[0, MAX_INDEX]` (`MAX_INDEX >= MAX_N - 1`, RECOMMENDED `>= 2^32 - 1`, `<= 2^64 - 1`) and caps responses at `MAX_DIFF_BATCH <= MAX_N`. If both `P` and `(P + 1) % (MAX_INDEX + 1)` were evicted, the AS returns `diff_set: []`, `cursor: null`, `more: true`, signaling the requester to perform a Full Query.
- **Error Responses**: Invalid parameters return `4.00 Bad Request` with Content-Format `257` (`application/concise-problem-details+cbor`) carrying Custom Problem Detail key `1` (`ace-trl-error = { 0: int, ? 1: uint / null }`) with error IDs `0` (_Invalid parameter value_), `1` (_Invalid set of parameters_, e.g., `cursor` without `diff`), and `2` (_Out of bound cursor value_).

## 4. Device Revocation Handling and IANA Registrations

- On receiving a TRL update, devices MUST expunge matching stored access tokens. RSs MUST retain revoked token hashes until they have both seen the token and know it has expired (evicting oldest first only under memory pressure), and MUST track `exi`-claim `cti`/`jti` sequence numbers (`sn*`) before deleting hashes to prevent replay of revoked+expired `exi` tokens.
- Requesters SHOULD combine CoAP Observe with periodic Full Query polling to mitigate notification suppression.
- **IANA Registrations**: Media type `application/ace-trl+cbor`, CoAP Content-Format ID `262`, Custom Problem Detail Key `1` (`ace-trl-error`), `ACE Token Revocation List Parameters` registry, and `ACE Token Revocation List Errors` registry.

## 5. Verification Contract (Landing Side)

This document is strictly additive and docs-only (`compiled_by_producer: false`). Landing verification should confirm:

1. Markdown formatting, strict ASCII encoding, and accurate RFC 9770 CBOR keys, error IDs, and token-hash rules.
2. Zero unintended edits outside `doc/living/spec-gen/21513-b690/track-e-ace-revoked-token-notification-rfc9770.md`.

## 6. Related Governance

- Fleet scheduler governance and Surface 9 OpenClaw trial / Surface 4 workflow inventory are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md).
