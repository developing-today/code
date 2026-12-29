# Research Supplement: Track A (Cells A892-A894) - RPKI Trust Anchor Keys (RFC 9691)

- Batch: `21513-b674` (`offset-producer-seat`)
- Issue references: Refs #21513, Refs #18437, Refs #20785
- Primary source: [RFC 9691: A Profile for Resource Public Key Infrastructure (RPKI) Trust Anchor Keys (TAKs)](https://www.rfc-editor.org/info/rfc9691/) (December 2024, Proposed Standard, SIDROPS WG, C. Martinez, G. Michaelson, T. Harrison, T. Bruijnzeels, R. Austein)
- Producer status: producer-complete (`compiled_by_producer: false`); awaiting landing verification

## 1. Cell A892 - Protocol and Object Contract Summary

RFC 9691 defines an in-band RPKI digitally signed object for Trust Anchor Keys (TAKs), enabling Trust Anchor (TA) operators to signal current and successor public keys plus CA certificate locations to Relying Parties (RPs) without relying solely on out-of-band Trust Anchor Locator (TAL, RFC 8630) updates. A primary motivation is planned TA key rollover during Hardware Security Module (HSM) vendor migrations where private keys cannot be exported.

Key normative object parameters from Sections 2, 3, and 11:

- CMS Signed Object template: follows RFC 6488 (CMS wrapper per RFC 5652), DER-encoded ASN.1 (`RPKISignedTrustAnchorList-2021`, OID `1.2.840.113549.1.9.16.0.74`).
- Content type OID (`id-ct-signedTAL`): `1.2.840.113549.1.9.16.1.50` (must appear in both `encapContentInfo.eContentType` and `signerInfo` content-type signed attribute).
- File extension and media type: `.tak` in the RPKI Repository Name Schemes registry; media type `application/rpki-signed-tal`.
- `TAK` ASN.1 structure: `version INTEGER DEFAULT 0` (MUST be 0), `current TAKey`, optional `predecessor [0] TAKey`, and optional `successor [1] TAKey`. Each `TAKey` carries `comments` (UTF8String sequence), `certificateURIs` (at least one rsync or HTTPS `IA5String`), and DER `subjectPublicKeyInfo`.
- Validation rules (Section 2.3): one-time-use EE certificate issued directly by the TA CA certificate, unique key pair, SIA `id-ad-signedObject` pointing to the TAK publication URL, RFC 3779 INRs marked `inherit`, exactly one `.tak` object on the TA manifest, and `current.subjectPublicKeyInfo` matching the issuing TA CA certificate. On any validation failure, the RP MUST ignore the TAK object and proceed as if absent.

## 2. Cell A893 - Key Rollover Lifecycle and Acceptance Timers

RFC 9691 Sections 4, 5, 6, and 9 specify a four-phase planned TA key rollover with a mandatory 30-day acceptance timer:

1. Phase 1 (Add TAK for Key Pair A): publish a TAK under key pair A listing only `current = A`.
2. Phase 2 (Add Key Pair B): publish an equivalent repository under a separate directory (`id-ad-caRepository` / `id-ad-rpkiManifest`) for key pair B with identical IP/AS delegations. Update key pair A's TAK with `successor = B` and publish key pair B's TAK with `current = B, predecessor = A`.
3. Relying Party cross-verification and 30-day acceptance timer (Section 4): when an RP sees a `successor`, it performs top-down validation of the successor TA, confirms mutual binding (`successor.current == initial.successor` and `successor.predecessor == initial.current`), starts a 30-day acceptance timer, and continues production validation with `current`. If the successor key and certificate URIs remain unchanged when the 30-day timer expires, the RP transitions its local TA state to `successor` (or alerts the operator in manual mode per Section 4.1).
4. Phase 3 and Phase 4 (Update TAL and Retire A): publish a new TAL for B (using distinct URIs from the TAK to measure RP TAK adoption), maintain key pair A during the transition window, then remove A's repository and destroy A's private key (reusing old URLs or returning errors so stale TALs fail loudly rather than waiting 30 days per historical key hop).
5. Operational guard (Section 9.1): if a TA withdraws a broken `successor`, it SHOULD NOT re-add the exact same `successor` key and URI set unchanged, because RPs that missed the withdrawal could expire their timers early; changing the successor URI set forces all RPs to reset their 30-day acceptance timer.

## 3. Cell A894 - Mapping to `developing-today/code` (`pkgs/id`)

For `pkgs/id` trust-anchor and root-identity key management (Refs #21513, #18437):

- In-band trust-anchor rotation: `pkgs/id` root key rotation can adopt RFC 9691's bidirectional `current`/`predecessor`/`successor` binding so peers verify mutual attestation across old and new trust anchors before switching.
- Staged acceptance timer: a deterministic cooldown timer (analogous to the 30-day RP acceptance window) lets nodes test a staged successor trust anchor before cutting over, while cancelling the timer immediately if the successor changes or fails cross-validation.
- Fail-closed URI handling: per Section 2.3, clients MUST NOT silently overwrite configured bootstrap URIs when `current` URIs drift; URI migrations should ride the explicit `successor` state transition (even when `subjectPublicKeyInfo` is unchanged).
- Multi-key equivalence and withdrawal hygiene: serving parallel trust-anchor repositories under isolated namespaces with atomic publication updates prevents split-brain validation during key migration, and rotating endpoint URIs on re-staged keys prevents premature timer expiry.

## 4. Verification Notes

This is a docs-only research supplement (`compiled_by_producer: false`). Landing verification should confirm clean patch replay on `main`, Markdown formatting, strict ASCII encoding, and source URL resolution for [RFC 9691](https://www.rfc-editor.org/info/rfc9691/).
