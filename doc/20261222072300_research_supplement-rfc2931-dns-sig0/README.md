# Research Supplement: RFC 2931 -- DNS Request and Transaction Signatures (`SIG(0)`)

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track E (`E700-E702`)
- **Primary Standard**: IETF RFC 2931 (September 2000), _DNS Request and Transaction Signatures (SIG(0)s)_
- **Related Standards**: RFC 8945 (TSIG), RFC 2535 / RFC 4034 (DNSSEC `KEY` / `SIG`), RFC 2136 (DNS `UPDATE`)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

While `TSIG` (RFC 8945) authenticates DNS messages using shared symmetric HMAC secrets (ideal for server-to-server transfers and high-rate updates), symmetric key distribution scales poorly when many independent clients (e.g., hosts performing dynamic DNS `UPDATE`s) need to authenticate to an authoritative server. RFC 2931 defines `SIG(0)` -- a public-key transaction signature carried as a `SIG` Resource Record (`TYPE = 24`) in the Additional Section of a DNS message with `Type Covered = 0`.

## 2. `SIG(0)` Resource Record Wire Format

A `SIG(0)` record MUST appear as the **last** RR in the Additional Section of the DNS message (with `ARCOUNT` incremented by 1 when transmitted, but decremented by 1 when computing the signature digest):

| Field                  | Normative Value for `SIG(0)` (RFC 2931 Section 3)              |
| :--------------------- | :------------------------------------------------------------- |
| `OWNER`                | Root domain `.` (`0x00`)                                       |
| `TYPE`                 | `SIG` (`24`)                                                   |
| `CLASS`                | `ANY` (`255`)                                                  |
| `TTL`                  | `0`                                                            |
| `Type Covered`         | `0` (distinguishes transaction `SIG(0)` from RRset signatures) |
| `Algorithm`            | Public-key algorithm number matching the signer's `KEY` RR     |
| `Labels`               | `0`                                                            |
| `Original TTL`         | `0`                                                            |
| `Signature Expiration` | 32-bit unsigned epoch seconds (upper bound of validity window) |
| `Signature Inception`  | 32-bit unsigned epoch seconds (lower bound of validity window) |
| `Key Tag`              | 16-bit key tag of the signer's `KEY` RR                        |
| `Signer's Name`        | Owner name of the `KEY` RR used to verify the signature        |
| `Signature`            | Asymmetric signature bytes                                     |

## 3. Signature Calculation and Verification

1. **Signed Request**: Compute the cryptographic signature over:
   - `SIG(0) RDATA` (all fields up to and including `Signer's Name`, **excluding** the `Signature` field itself), followed by
   - The complete DNS request wire message **without** the `SIG(0)` RR and with `ARCOUNT` decremented by 1.
2. **Signed Response**: Compute the signature over:
   - `SIG(0) RDATA` (excluding `Signature`), followed by
   - The **request's** `SIG(0)` `Signature` field (binding the response cryptographically to the specific request), followed by
   - The DNS response wire message without its `SIG(0)` RR and with `ARCOUNT` decremented by 1.
3. **Time-Window Replay Protection**: Verifiers check that current UTC time lies within `[Signature Inception - fudge, Signature Expiration + fudge]` (RFC 2931 recommends a default validity window on the order of 300 seconds / 5 minutes).
4. **Error Signaling**: Unlike `TSIG` (which echoes an unsigned `TSIG` error RR), `SIG(0)` errors are signaled via standard DNS RCODEs (`BADSIG` / `BADKEY` / `BADTIME` via Extended RCODE in EDNS0 `OPT`, or `FORMERR`/`NOTAUTH`).

## 4. `SIG(0)` vs. `TSIG` Trade-Offs

| Dimension              | `SIG(0)` (RFC 2931)                                                 | `TSIG` (RFC 8945)                        |
| :--------------------- | :------------------------------------------------------------------ | :--------------------------------------- |
| Cryptography           | Asymmetric public key (`KEY` RR published in DNS or pre-configured) | Symmetric HMAC shared secret             |
| Key Management         | Scales to many independent dynamic-update clients                   | Best for pairwise server-to-server trust |
| CPU Cost               | Higher per-message verify/sign cost                                 | Very low HMAC cost                       |
| Multi-message TCP AXFR | Less common; TSIG preferred                                         | Standard multi-message chaining          |

## 5. Implementation & Audit Checklist for Spec-Gen

- Verify `SIG(0)` is positioned strictly as the final RR in the Additional Section and strip it (decrementing `ARCOUNT` by 1) before hashing.
- Enforce `OWNER == "."`, `CLASS == ANY (255)`, `TTL == 0`, `Type Covered == 0`, `Labels == 0`, and `Original TTL == 0`.
- Bind response signatures to the request's `SIG(0)` signature bytes to prevent cross-transaction replay.
- Enforce bounded `[Inception, Expiration]` time checks using RFC 1982 serial number arithmetic for 32-bit timestamps.
