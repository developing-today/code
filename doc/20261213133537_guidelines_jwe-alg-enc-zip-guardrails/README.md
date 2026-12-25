# Guidelines — JWE `alg`/`enc` allowlists, protected-header binding, and `zip` guardrails (#25031)

- Created: 2026-12-13 (UTC) · Kind: guidelines record · Issue: developing-today/code#25031
- Source supplement: `doc/20261213123102_research_supplement-rfc7516-jwe-compact-json-serialization-aead-cek/README.md`
- Normative references: RFC 7516 (JWE), RFC 7518 (JWA), RFC 8725 (JOSE best current practices).
- Scope: every fleet service that decrypts a JWE it did not itself produce — token
  intake, sealed payloads, and any future JOSE surface. Encryption we both produce
  and consume still follows §2 so a future consumer split inherits safe defaults.

## 1. Allowlists are explicit, per-endpoint, and fail closed

A JWE header names two algorithms chosen by the sender: `alg` (key management) and
`enc` (content encryption). Both are attacker-controlled input until the token is
authenticated, so the receiver — never the token — decides what is acceptable.

1. **Server-side allowlist for `alg`.** Each receiving endpoint configures the exact
   set of key-management algorithms it accepts (e.g. `RSA-OAEP-256`, `ECDH-ES+A256KW`,
   or `dir` only where a pre-shared CEK is the design). Anything not on the list is
   rejected before any key lookup or cryptographic operation. There is no default
   list inherited from a JOSE library: library defaults have historically included
   algorithms the deployment never intended to accept.
2. **Server-side allowlist for `enc`.** Likewise an exact set of content-encryption
   algorithms (fleet default: `A256GCM`; `A128CBC-HS256` only for a named legacy
   peer). Non-AEAD content encryption is never on a fleet list.
3. **`alg=none` does not exist for JWE.** A JWE always carries an encrypted key
   (possibly empty only for `dir` with a directly shared CEK, which is itself an
   allowlist entry, never a fallback). Any code path that treats an unencrypted or
   unsigned payload as a JWE is a defect.
4. **Key type is bound to the allowlist entry.** An allowlisted `alg` is accepted
   only with a key of the matching type and curve/size (an RSA key is never tried
   as an HMAC secret — the classic RS256→HS256 confusion class, RFC 8725 §2.1).
   Keys are selected by `kid` from the endpoint's own key set; a `jku`/`x5u` header
   pointing at a remote key set is rejected unless that endpoint was explicitly
   configured to trust that exact URL (RFC 8725 §2.4).
5. Rejection is uniform and early: unknown `alg`, unknown `enc`, mismatched key
   type, and unknown `kid` all produce the same error and the same log shape, so
   the endpoint is not an algorithm/key oracle.

## 2. Security-critical parameters live in the protected header

JWE integrity protects the **protected header** (it is the AEAD additional
authenticated data) — and, in the compact serialisation, nothing else header-like
is authenticated. The unprotected and per-recipient headers are not integrity
protected in the same way and must not carry anything security-relevant.

1. Parameters that decide how the token is processed — `alg`, `enc`, `zip`, and any
   fleet-private processing switch — are placed by producers in the protected
   header, and consumers read them **only** from there. A value arriving in an
   unprotected header that duplicates a protected parameter is a rejection, not
   an override and not a merge (duplicate-parameter ambiguity is an attack surface;
   RFC 7515/7516 already forbid producers from emitting conflicting duplicates).
2. `crit` (critical) extensions: a consumer that does not understand every header
   parameter listed in `crit` rejects the token (RFC 7516 §4.3). Ignoring `crit`
   silently converts an extension the sender marked mandatory into an optional
   one and voids the sender's security intent.
3. `typ`/`cty` are checked when the endpoint expects a specific media type; they
   are routing hints, never a substitute for the allowlist — a token cannot talk
   its way into a different endpoint's algorithm set by relabelling itself.

## 3. `zip` decompression: disabled by default, strictly capped when enabled

The `zip` parameter (only registered value: `DEF`) decompresses the plaintext after
decryption. Because decryption succeeds before decompression runs, a small,
validly encrypted token can expand without bound — a decompression bomb delivered
through an authenticated channel, bypassing every request-size limit applied to
the ciphertext.

1. **Default: `zip` is not supported.** Producers never emit it; consumers reject
   any token whose protected header carries `zip` unless the endpoint has
   explicitly opted in. Compression buys little on the small payloads JOSE carries
   and costs an unbounded-expansion primitive.
2. **When an endpoint opts in**, all of the following hold:
   - a hard cap on decompressed size, enforced **streaming** (the decoder stops at
     the cap; it never materialises the full plaintext first) — fleet default cap
     1 MiB, and never more than the endpoint's own maximum legitimate payload;
   - a hard cap on the expansion ratio (decompressed ÷ ciphertext) as a second,
     independent trip — fleet default 100:1;
   - decompression failure, cap breach, and ratio breach are the same rejection,
     raised before any plaintext reaches application code.
3. The caps are endpoint configuration, not token input: a header can never raise
   them. `zip` values other than `DEF` are rejected outright.

## 4. Verification checklist (the three checks issue #25031 names)

| #   | Check                                                      | Pass condition                                                                                                                                                                                                       |
| --- | ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Explicit server-side allowlists for `alg` and `enc`        | Token with off-list `alg` or `enc` rejected before key use; `alg` accepted only with matching key type; no library-default list in effect                                                                            |
| 2   | Security-critical parameters bound in the protected header | Moving `alg`/`enc`/`zip` to an unprotected header, or duplicating them with a different value, is rejected; unknown `crit` entries rejected                                                                          |
| 3   | `zip` disabled or strictly capped                          | Token with `zip=DEF` rejected at a default endpoint; at an opted-in endpoint, a bomb fixture (small ciphertext, > cap expansion) is cut off streaming at the cap and rejected before application code sees plaintext |

Minimum negative test vectors for any fleet JWE consumer: off-list `alg`; off-list
`enc`; RSA public key presented for an HMAC `alg`; `jku` pointing at an unconfigured
URL; protected/unprotected duplicate `enc` with differing values; unknown `crit`
entry; `zip=DEF` bomb fixture at both a default and an opted-in endpoint.

## 5. Fleet application

- New JWE intake lands with §1 allowlists in endpoint configuration and the §4
  vectors in its tests; "the library handles it" is not evidence.
- Existing consumers are audited on next touch: any consumer reading `alg`/`enc`
  from an unprotected header, or honouring `zip` without caps, is filed as a
  security defect at the priority of the surface it guards.
- Producers emit `alg`, `enc` (and `zip`, if ever opted in) in the protected header
  only, so the parameters that steer decryption are the parameters the AEAD tag
  covers.

Author: Archer lane 0707-L (charlie ADVANCE 2026-12-13), for code#25031.
