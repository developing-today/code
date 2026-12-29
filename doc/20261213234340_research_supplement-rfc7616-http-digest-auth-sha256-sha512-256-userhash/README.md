# Research Supplement: RFC 7616 -- HTTP Digest Access Authentication (`SHA-256`, `SHA-512-256` & `userhash`)

- **Batch**: `21513-b132` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E172`-`E174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP Digest Access Authentication algorithm upgrades, `userhash` privacy protection, and Unicode/PRECIS interoperability caveats from [RFC 7616: HTTP Digest Access Authentication](https://www.rfc-editor.org/info/rfc7616/) and [RFC 8489: STUN (Section 14.4 `USERHASH` / PRECIS comparison)](https://www.rfc-editor.org/info/rfc8489/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `SHA-256` & `SHA-512-256` Algorithms and Digest Encoding

- **Modernizing Legacy RFC 2617 Digest**: RFC 7616 updates HTTP Digest Access Authentication by adding `SHA-256` and `SHA-512-256` (and their `-sess` variants). While `MD5` remains defined for backwards compatibility with RFC 2617, RFC 7616 explicitly marks `MD5` as **NOT RECOMMENDED**.
- **Canonical Hex Representation**: Digests are encoded from most-significant to least-significant bit, four bits at a time, into lowercase ASCII hexadecimal (`0123456789abcdef`), with output length determined by the negotiated hash algorithm.

### 2.2 Username Hashing (`userhash="true"`) & Normalization Interoperability

- **Protecting Usernames on the Wire**: To avoid transmitting cleartext usernames in the `Authorization` header, a server SHOULD advertise `userhash=true` in `WWW-Authenticate`. When supported by the client, the client MUST compute the username hash **after** all other digest calculations (using the same algorithm) and send `userhash=true` in `Authorization`.
- **Internationalization & Storage Limitations**: RFC 7616 warns of password-storage constraints (servers must store `H(username:realm:password)` or equivalent per-algorithm digests, which weakens offline brute-force resistance compared to salted memory-hard KDFs like Argon2id). As noted in RFC 8489, traditional HTTP Digest did not apply PRECIS/Unicode normalization, so non-ASCII usernames require explicit `charset=UTF-8` and normalization policy alignment.

## 3. Architecture & Operational Guardrails

| Hazard                                                     | Root Cause                                                                           | Guardrail                                                                                                  |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| Weak MD5 downgrade or cleartext username leakage           | Advertising `MD5` or omitting `userhash=true` in `WWW-Authenticate` challenges       | Advertise `SHA-256` / `SHA-512-256` with `userhash=true` and run HTTP Digest strictly over TLS             |
| Offline password-hash cracking if server DB is compromised | Digest requires unsalted/fast-hash `A1` values instead of Argon2id/scrypt            | Prefer modern token/mTLS/OAuth2 auth over TLS for new services; restrict Digest to legacy interoperability |
| Cross-client auth failures on non-ASCII usernames          | Divergent Unicode normalization across clients lacking PRECIS OpaqueString/NFC rules | Enforce `charset=UTF-8` and normalize usernames consistently at account provisioning                       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7616: HTTP Digest Access Authentication -- RFC Editor](https://www.rfc-editor.org/info/rfc7616/)
- [RFC 8489: STUN (Section 14.4 `USERHASH` & HTTP Digest Normalization Notes) -- RFC Editor](https://www.rfc-editor.org/info/rfc8489/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Weak MD5 downgrade or cleartext username leakage | Advertising `MD5` or omitting `userhash=true` in `WWW-Authenticate` challenges | Advertise `SHA-256` / `SHA-512-256` with `userhash=true` and run HTTP Digest strictly over TLS |
  | Offline password-hash cracking if server DB is compromised | Digest requires unsalted/fast-hash `A1` values instead of Argon2id/scrypt | Prefer modern token/mTLS/OAuth2 auth over TLS for new services; restrict Digest to legacy interoperability |
  | Cross-client auth failures on non-ASCII usernames | Divergent Unicode normalization across clients lacking PRECIS OpaqueString/NFC rules | Enforce `charset=UTF-8` and normalize usernames consistently at account provisioning |
