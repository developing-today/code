# Research Supplement: RFC 8624 -- DNSSEC Algorithm Implementation Requirements

- **Batch**: `21513-b363` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E481`-`E483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Wouters and O. Sury, _Algorithm Implementation Requirements and Usage Guidance for DNSSEC_, RFC 8624 (June 2019; obsoletes RFC 6944; updated by RFC 9157; obsoleted by RFC 9904) -- https://www.rfc-editor.org/info/rfc8624/

## 1. Separate Signing vs. Validation Matrix for `DNSKEY` Algorithms (E481)

RFC 8624 decouples **signing** requirements (for authoritative zone signers) from **validation** requirements (for validating resolvers) so deprecated algorithms can be phased out for new signatures while resolvers continue validating legacy zones during transition:

- **Mandatory / Recommended Modern Algorithms**:
  - `RSASHA256` (Algorithm `8`): `MUST` implement for both signing and validation; widely deployed and strong.
  - `ECDSAP256SHA256` (Algorithm `13`): `MUST` implement for both signing and validation; recommended for new deployments due to compact signatures and strong security.
  - `ED25519` (Algorithm `15`): `RECOMMENDED` for signing and validation (RFC 8080).
  - `ECDSAP384SHA384` (Algorithm `14`) and `RSASHA512` (Algorithm `10`): `MAY` sign / `RECOMMENDED` validate (`RSASHA512` `NOT RECOMMENDED` for signing).
- **Deprecated / Prohibited Algorithms**:
  - `RSAMD5` (`1`), `DSA` (`3`), `DSA-NSEC3-SHA1` (`6`): `MUST NOT` sign and `MUST NOT` validate (`DSA` is vulnerable to private-key recovery under weak/compromised RNGs).
  - `RSASHA1` (`5`, does not support NSEC3) and `RSASHA1-NSEC3-SHA1` (`7`): `NOT RECOMMENDED` for signing while retained as `MUST` validate during gradual deprecation.
  - `ECC-GOST` (`12`, GOST R 34.11-94): superseded by GOST R 34.11-2012 (not standardized for DNSSEC); `MUST NOT` sign / `MAY` validate.

## 2. `DS` / `CDS` Digest Requirements and Rollover Sequencing (E482)

- **`DS` and `CDS` Digest Type Matrix (Section 3.3)**:
  - `SHA-256` (Digest Type `2`): `MUST` implement for both delegation signing and validation; strong and universally deployed.
  - `SHA-384` (Digest Type `4`): `MAY` generate / `RECOMMENDED` validate (modest 384-bit strength margin over SHA-256).
  - `SHA-1` (Digest Type `1`): `MUST NOT` use for new `DS` generation, `MUST` still validate legacy chains during transition.
  - `GOST R 34.11-94` (Digest Type `3`): `MUST NOT` generate / `MAY` validate.
- **Critical Operational Ordering (Section 5)**: Upgrading a `DS` digest algorithm **simultaneously** with rolling to a new KSK causes DNSSEC validation failures. Operators **MUST complete the `DS` digest algorithm upgrade first** before initiating a new KSK rollover.

## 3. Spec-Gen Invariants and Test Targets (E483)

- **DNSSEC Algorithm Policy Test Targets**:
  1. Verify a conformant zone signer rejects `RSAMD5` (`1`), `DSA` (`3`), `DSA-NSEC3-SHA1` (`6`), and `DS` `SHA-1` (`1`) for new zone signing while accepting `RSASHA256` (`8`), `ECDSAP256SHA256` (`13`), and `ED25519` (`15`).
  2. Verify a validating resolver treats zones signed exclusively with `MUST NOT` validate algorithms (`1`, `3`, `6`) as insecure/unsupported rather than accepting forged signatures.
  3. Verify a zone using `NSEC3` cannot be signed with `RSASHA1` (`5`) (which lacks NSEC3 support).
  4. Verify an automated rollover state machine enforces sequential separation between a `DS` digest upgrade (`SHA-1` -> `SHA-256`) and a KSK key rollover.
- **Primary Source**: P. Wouters and O. Sury, _Algorithm Implementation Requirements and Usage Guidance for DNSSEC_, RFC 8624 (June 2019; obsoletes RFC 6944; updated by RFC 9157; obsoleted by RFC 9904) -- https://www.rfc-editor.org/info/rfc8624/
