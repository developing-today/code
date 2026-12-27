# RFC 9981: Resource Public Key Infrastructure (RPKI) Manifest Number Handling

- **Document:** [RFC 9981](https://www.rfc-editor.org/info/rfc9981/)
- **Status:** Proposed Standard (IETF Standards Track; Updates RFC 9286)
- **Working Group / Area:** SIDROPS / Operations and Management (OPS)
- **Published:** May 2026
- **DOI:** `10.17487/RFC9981`
- **Authors:** T. Harrison (APNIC), G. Michaelson (APNIC), J. Snijders (BSD Software Development)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Statement and Scope (Section 1)

RPKI manifests (RFC 9286) carry a 20-octet `manifestNumber` that issuers
increment by 1 on each issuance and Relying Parties (RPs) verify as strictly
increasing (RFC 9286 Section 4.2.1). RFC 9286 did not define recovery behavior
if a bug (e.g., large increments, delay-free reissuance loops, or misconfiguration)
causes `manifestNumber` to hit its maximum value (`2^159 - 1`). While a
subordinate CA can recover via key rollover (RFC 6489), an RPKI Trust Anchor
(TA) cannot easily roll its key without global Trust Anchor Locator (TAL,
RFC 8630) redistribution. RFC 9981 updates RFC 9286 to allow safe
`manifestNumber` reset via a manifest filename change.

## 2. Manifest Number Reset Rules (Sections 2-3)

1. **RP Reset on Filename Change (Updates RFC 9286 Section 4.2.1):** For a
   given CA, an RP **MUST NOT** reject a new manifest solely because its
   `manifestNumber` is not greater than the previously validated manifest **if**
   the new manifest has a different filename from the previously validated
   manifest. The RP resets its stored `manifestNumber` for that CA.
2. **Restricted CA Usage & Operator Alerting:** To preserve replay protection,
   CAs **SHOULD NOT** change manifest filenames except when necessary to recover
   from manifest-number exhaustion/invalidity. An RP **MUST** alert its
   operators whenever a CA's manifest filename changes.
3. **Replay Protection via `thisUpdate`:** Although the `manifestNumber`
   monotonicity check is momentarily bypassed on filename change, the RP still
   enforces the RFC 9286 check that `thisUpdate` is more recent than the cached
   manifest.
4. **Manifest Filename Definition (Section 3):** The manifest filename is the
   final path segment of the `accessLocation` URI in an `id-ad-rpkiManifest`
   Subject Information Access (SIA) entry (RFC 6487 Section 4.8.8.1).
   - If a CA certificate contains multiple `id-ad-rpkiManifest` SIA entries, an
     RP may compare against any one filename from the previous CA certificate;
     the filename has changed if that filename does not appear in any
     `id-ad-rpkiManifest` SIA entry of the new CA certificate.
   - Consequently, a CA with multiple `id-ad-rpkiManifest` entries wishing to
     trigger a reset **MUST** ensure that **none** of the previous manifest
     filenames appear in the newly issued CA certificate.

## 3. Manifest SIA Verification (Section 4)

To block replay attacks across mismatched publication paths:

- RPs **MUST** verify that the `accessLocation` URI in one of the
  `id-ad-signedObject` SIA entries in the manifest's EE certificate **exactly
  matches** the URI presented in the RRDP (RFC 8182) `publish` element or the
  path presented by the remote rsync server.
- If this exact URI match fails, the fetch has failed and the RP **MUST**
  proceed per RFC 9286 Section 6.6.

## 4. Operational, Comparison, Security, and IANA Notes (Sections 5-9)

- **Comparison with RFC 8488 (Section 5):** Differs from RFC 8488 Section 3.2.1
  (which collects all unexpired valid manifests for a CA and picks the highest
  `manifestNumber`).
- **General Permanent Invalidity (Sections 6-7):** RPs should consider alerting
  operators and offering a cache-reset escape hatch for other permanent
  invalidity states without forcing CA/TA key rollovers; CA software may trigger
  a filename change automatically at a threshold or after operator confirmation.
- **Security Considerations (Section 8):** Retains all RFC 9286 security
  considerations; `thisUpdate` validation (Section 2) plus exact
  `id-ad-signedObject` SIA URI verification (Section 4) defend against replay
  during a filename transition.
- **IANA Considerations (Section 9):** No IANA actions.
