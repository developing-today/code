# RFC 10097: Tiebreaking Resource Public Key Infrastructure (RPKI) Trust Anchors

- **Document:** RFC 10097 (Proposed Standard, November 2026; updates RFC 8630)
- **Authors:** J. Snijders (BSD Software Development), T. Buehler (OpenBSD), T. de Kock (RIPE NCC)
- **Working Group / Area:** SIDR Operations (SIDROPS) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10097/
- **DOI:** https://doi.org/10.17487/RFC10097
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Threat Model

In RPKI, a Trust Anchor (TA) is a self-signed X.509 CA certificate anchored by a Trust Anchor Locator (TAL, RFC 8630). TA operators periodically reissue TA certificates to update validity periods (RFC 5280), Subject Information Access (SIA) URIs, Certificate Policies, or Internet Number Resources (INRs, RFC 3779). Because a TA is a self-signed root with no covering CRL, old TA certificates (some historically issued with validity periods up to a century) cannot be revoked. An on-path attacker or stale cache on an unauthenticated fetch channel can replay an older, still-valid TA certificate.

RFC 10097 updates RFC 8630 Section 3 (upgrading `SHOULD` to `MUST`) by specifying a deterministic three-tier preorder so Relying Parties (RPs) consistently select the intended TA certificate and TA operators can always issue a successor certificate strictly preferred over every prior issuance.

## 2. Mandatory RP Validation and Tiebreaking Procedure (Section 2)

To retrieve and validate a putative TA certificate from a TAL, an RP **MUST** execute these six ordered steps:

1. **Fetch:** Retrieve the object from a TA URI in the TAL. If retrieval fails, use the locally cached copy of the TA.
2. **Profile & self-signature check:** Confirm the retrieved object is a current, validly self-signed RPKI CA certificate conforming to RFC 6487. If invalid, fall back to the locally cached TA.
3. **TAL public-key match:** Confirm the public key in the TAL matches the retrieved certificate's public key. If mismatched, fall back to the locally cached TA. If matched and no locally cached TA exists, accept the newly retrieved TA.
4. **Tier 1 -- More recent `notBefore` (RFC 6487 Section 4.6.1):** Compare `notBefore` timestamps. If the newly retrieved TA has a **less recent** `notBefore`, keep the locally cached TA; if **more recent**, adopt the newly retrieved TA.
5. **Tier 2 -- Shorter validity period (when `notBefore` is equal):** Compare validity durations (`notAfter - notBefore`). If the newly retrieved TA has a **longer** validity period, keep the locally cached TA; if **shorter**, adopt the newly retrieved TA.
6. **Tier 3 -- Most recently fetched (when both `notBefore` and `notAfter` are equal):** If the newly retrieved TA differs from the cached copy, adopt the newly retrieved TA (reflecting what the TA operator currently publishes).

## 3. Security and IANA Considerations (Sections 3-4)

- **Replay resistance and determinism (Section 3):** Standardizing this tiebreaking preorder prevents an on-path adversary from rolling back an RP to an older TA certificate whenever a newer issuance is cached, avoiding unexpected certification path validation failures or stale SIA/INR views across RPs.
- **IANA Considerations (Section 4):** Requires **no IANA actions**.
