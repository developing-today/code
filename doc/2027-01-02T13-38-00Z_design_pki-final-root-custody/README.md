# PKI final design — roots, custody, workers (#9163, #9155)

Status: final design for ceremony. No production root key material
exists yet; generation happens only in the ceremony below, never on
a shared seat. Drew order 2027-01-02: ensure the initial root
certificates contain everything that cannot be added later without
regeneration. Drew decisions 2027-01-02 (all resolved below):
legal O, ML-DSA 87/65/44 tiers, root validity to 2050-07-07,
escrow laptop/Bitwarden/1Password, minimal anchors.

## Core principle

Self-signed roots are **minimal and permissive**; all narrowing
lives in cross-certificates and purpose intermediates, where
validators actually enforce it. A constraint baked into a root can
only block a future use; a constraint omitted from the root can
always be added one level down. Purpose restriction for a root
lives in trust-bundle/trust-store metadata, which can change
without reissuing.

## Root set

Four independent roots, one key each, generation 1 partition A:
Ed25519, P-256 (ECDSA-SHA256), RSA-4096 (PKCS#1 v1.5 SHA-256,
e=65537, default), and ML-DSA-87 (decision 2, resolved). ML-DSA
tiers: 87 root / 65 intermediate / 44 leaf, parent never smaller
than child (engine defaults in the ML-DSA tier change).
Cross-graph: 6 classical↔classical + 3 classical→ML-DSA
cross-certificates (13 root-level certs); ML-DSA never signs
classical roots by default. PQ-only verifiers anchor on the
ML-DSA root with an all-ML-DSA path; certificate policy alone
does not enforce PQ-only.

### Root certificate profile (irreversible fields)

- v3; subject `C=US, O=DEVELOPING.TODAY LLC, CN=Developing Today
Root <ALG> CA A G1` (legal O per Drew 2027-01-02: DEVELOPING.TODAY
  LLC, WI DFI entity D066898, principal office Eau Claire, WI;
  address for records 2800 E Enterprise Ave STE 333, Appleton, WI
  54913 — records address only, not in the DN; engine CN pattern;
  unique per key — never reuse a DN across keys; no L/ST/email/DC).
  Issuer byte-identical.
- Serial: 16-octet CSPRNG, positive. Validity: notBefore backdated
  24h, notAfter **2050-07-07T12:00:00Z** (decision 3, resolved by
  Drew 2027-01-02; explicit ceremony notAfter, not the engine 20y
  default). Dates ≥2050 encode as GeneralizedTime per RFC 5280;
  validator matrix in ceremony step 3 must include any stack that
  caps at 2049 before first trust.
- basicConstraints critical `CA:TRUE`, **pathLen absent**
  (unlimited). The engine previously hardcoded pathLen 1, which
  permanently capped topology at one intermediate tier; fixed in
  the same change as this record. Cross-certificates carry
  pathLen 2; issuing intermediates pathLen 0.
- keyUsage critical `keyCertSign + cRLSign` only. No
  digitalSignature (blurs OCSP responder delegation), no
  encipherment/agreement.
- **No EKU, no nameConstraints, no certificatePolicies, no
  policyConstraints/mappings, no AIA, no CDP, no SAN/IAN** on
  self-signed roots. EKU in a root is a permanent purpose ceiling
  in enforcing stacks; a root cannot revoke itself, so CDP/AIA
  would point at its own children.
- SKI present, AKI = own SKI, keyIdentifier only. Derivation
  frozen: rcgen default, truncated SHA-256 of the SPKI BIT STRING
  contents. Same SKI for the same key in self-signed, cross, and
  reissued certs.
- Encoding: DER, UTF8String DN (C= PrintableString), fixed RDN
  order, SPKI params RSA NULL / EC namedCurve / Ed25519+ML-DSA
  absent (RFC 8410/9881), TBS signature algorithm byte-matches
  outer. Publish DER+PEM; fingerprints SHA-256 over DER.

### Cross / intermediate / leaf profile

Same subject/SPKI/SKI/KU as the subject root; issuer-side fields
differ: serial from issuer space, validity capped to issuer
(cross ≤10–15y — engine-enforced cap `min(root notAfter,
notBefore + 15y)`, `--cross-not-after`/`--cross-valid-for` for an
in-cap explicit value, past-cap refused; intermediates ≤10y
expiring ≥1y before issuer),
pathLen decremented, `inhibitAnyPolicy=0` critical on CA certs,
and frozen distribution extensions (implemented in fleet-cert
when a base domain is set; synthetic bundles without one embed
nothing):

- AIA: `id-ad-ocsp → http://pki.developing.today/ocsp`,
  `id-ad-caIssuers → http://pki.developing.today/ca/<issuer-id>.crt`
- CDP: exactly one
  `http://pki.developing.today/crl/<issuer-id>.crl`
- issuer-id: `root-<algo>-g<gen>` for roots,
  `<algo>-<partition>-g<gen>` for issuers. Plain HTTP by design:
  signatures provide integrity; HTTPS creates revocation
  bootstrap loops. **This host and these paths are permanent** —
  every issued certificate embeds them.
- Purpose intermediates may add EKU narrowing and critical
  nameConstraints (permitted subtrees for _every_ name form, or
  the unlisted forms stay unconstrained). Web issuers already
  support permitted-DNS constraints.
- certificatePolicies: specific OID + versioned CPS qualifier
  (`http://pki.developing.today/cps/…`) on intermediates/leaves,
  never anyPolicy, no userNotice. OID arc is decision 4; policies
  can be added at intermediate level later without touching
  roots, so this does not block the ceremony.
- OCSP responders: issued directly by the CA they vouch for, EKU
  OCSPSigning only, KU digitalSignature, ocsp-nocheck, no CDP,
  short validity. Default scope: CRL for root-issued
  intermediates, OCSP for intermediate-issued leaves.
- Broker leaves unchanged: CRL-only, no AIA/CDP URLs.

## Workers and distribution (live / this change)

One no-key Worker (`pkgs/pki-ocsp`) on `pki.developing.today`,
R2 bucket `pki-artifacts`, GitHub Pages mirror
`pki.developing-today.com`:

| Path                                      | Serves                           | Absence         |
| ----------------------------------------- | -------------------------------- | --------------- |
| `/ocsp`, `/ocsp/*`                        | pre-signed OCSP responses only   | 503 fail-closed |
| `/ca/<issuer-id>.crt`                     | AIA caIssuers DER/PEM            | 404             |
| `/crl/<issuer-id>.crl`                    | CDP CRLs, `application/pkix-crl` | 404             |
| `/roots/*`, `/cross/*`, `/bundles/*`      | trust anchors/bundles            | 404             |
| `/cps/*`, `/manifest.json`, `/index.json` | CPS + signed manifest            | 404             |

Issuance is deliberately **not** a Worker: no signing key is ever
online. CRL/OCSP responses are signed offline and published;
stale OCSP is refused, never extended. Routes declared in
`infra/cloudflare/pki.tf` and the Worker config; deploy via cf
CLI only.

DNS: DNSSEC complete on both domains; CAA lists public issuers
(private CA issuance is not CAA-governed — no self entry needed).
TLSA/DANE: not published — the pki host's own TLS cert is
Cloudflare-issued and rotates; pinning without automation would
break the distribution host. Revisit with automated TLSA updates.

## Custody and ceremony

Escrow to exactly three approved destinations: encrypted laptop
storage, authorized Bitwarden project, authorized 1Password
vault — SOPS/age archives with independent recovery recipients,
integrity checks, and a tested restoration before first use.
R2 is researched-only, client-side-encrypted if ever used.
Bootstrap must not depend on the service it recovers (no escrow
decryption path through fleet PKI itself). Migration path to
offline/hardware signing stays open; root signing only via an
explicitly passed authorized signer source, no ambient discovery.

Ceremony script:

1. Decisions 1–3 resolved 2027-01-02; decision 4 (policy OID arc)
   pending IANA PEN issuance and does not block roots. Freeze this
   profile + engine build.
2. Offline ceremony host (laptop, network off), verified fleet
   binary checksum, generate root set with base domain
   `developing.today`.
3. Verify all 13 certs: profile checklist above, cross-graph
   matrix, chain validation per algorithm + PQ-only rejection of
   classical paths, fingerprints read aloud/recorded out-of-band.
4. Issue first intermediates + CRLs + OCSP responders; publish
   roots/cross/bundles/CRLs/manifest to R2 + Pages mirror; verify
   AIA/CDP/OCSP URLs live and byte-identical to manifest hashes.
5. Escrow to the three destinations; restore-test one archive on
   a second machine; record fingerprints/SKIs in escrow inventory.
6. Wipe ceremony plaintext keys outside escrow; announce bundle
   fingerprints out-of-band before first trust.

## Decisions (Drew, 2027-01-02 — resolved)

1. Subject naming: `O=DEVELOPING.TODAY LLC, C=US` + engine CN
   pattern. Legal entity DEVELOPING.TODAY LLC, WI DFI D066898,
   principal office Eau Claire, WI; address for records 2800 E
   Enterprise Ave STE 333, Appleton, WI 54913.
2. ML-DSA tiers: **87 root / 65 intermediate / 44 leaf**, parent
   never smaller than child.
3. Root validity: notAfter **2050-07-07T12:00:00Z** (explicit
   ceremony value; GeneralizedTime encoding).
4. Policy OID arc: IANA PEN application submitted for
   DEVELOPING.TODAY LLC (request PIA2-U1N-L0A); arc
   `1.3.6.1.4.1.<PEN>` once issued, else UUID arc `2.25.…`; one
   shared policy family across roots (no mappings). Policies live
   on intermediates/leaves, so PEN issuance gates first
   intermediate policy assignment, not root generation.

## Content-plane blockers before first issuance (audit 2027-01-02)

Serving plane is live; these gate the ceremony publish step, not
the root profile: (1) publish layout must emit DER singles at
`/ca/<issuer-id>.crt` + CRLs at `/crl/<issuer-id>.crl` (bundle
PEM paths today differ; generation slugs keep URLs immutable);
(2) CRL/OCSP publisher automation — batch sign, upload with
required this/next_update metadata, rotate before expiry, alarm;
(3) PEM media type vs `application/pkix-cert` (DER only) and
secondary-mirror verify contradiction; (4) scheduled
`publish verify --live` + expiry/mirror-drift monitoring.
AIA/CDP embedding (this change) must not ship to production
certs until (1)+(2) answer at the embedded URLs.
