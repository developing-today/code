# Research Supplement: IETF RFC 9588 - Kerberos Simple Password-Authenticated Key Exchange (SPAKE) Pre-authentication

- **Batch / Track**: `21513-b655` / Track G (`G865-G867`)
- **Primary Source**: IETF RFC 9588, *Kerberos Simple Password-Authenticated Key Exchange (SPAKE) Pre-authentication* (Proposed Standard, Security Area, N. McCallum, August 2024)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9588/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Classic Kerberos timestamp pre-authentication is vulnerable to offline brute-force password cracking by passive eavesdroppers. RFC 9588 defines a Password-Authenticated Key Exchange (PAKE) pre-authentication mechanism for Kerberos based on **SPAKE** (registered as pre-authentication type `151`). It prevents offline password guessing without requiring a separately established TLS/FAST tunnel, while also supporting integrated second-factor authentication over the trust relationship established by the shared long-term key.

## 2. Normative Specification Summary

### 2.1 PAKE Security Properties and Four-Step Flow

- RFC 9588's PAKE design guarantees three core properties:
  1. Each side of the exchange contributes fresh entropy.
  2. Passive attackers cannot determine the shared key.
  3. Active attackers cannot mount a machine-in-the-middle attack.
- The SPAKE exchange completes in minimal round trips (computing the shared key after one message from each party) across four stages:
  1. Calculation and exchange of public keys using group constants `M` and `N`.
  2. Calculation of the shared secret `K`.
  3. Derivation of an encryption key `K'`.
  4. Verification of `K'`.
- The shared secret scalar multiplier `w` MUST be derived from the initial reply key.
- The KDC chooses a secret scalar `x` and the client chooses a secret scalar `y` randomly and uniformly; neither the KDC nor the client MUST reuse `x` or `y` across authentications involving different initial reply keys.

### 2.2 Second Factors, Hints, and IANA Registries

- RFC 9588 establishes two Specification Required IANA registries:
  - **Kerberos Second-Factor Types**: signed 32-bit integer IDs (`-2147483648` to `2147483647`), with `0` reserved, positive integers for IETF-specified protocols, negative integers for private/experimental use, and initial entry `1` (`SF-NONE`, indicating no second factor; when `SF-NONE` is used in `SPAKESecondFactor`, the `data` field MUST be omitted).
  - **Kerberos SPAKE Groups**: records group ID, name, specification, serialization, multiplier length/conversion, SPAKE `M` and `N` constants, and associated hash function.
- `PA-SPAKE-HINT` advertises the KDC's supported `groups` and `factors` inside authentication sets; a KDC MUST NOT place `PA-SPAKE-HINT` directly in a top-level `pa-value` field.

## 3. Architectural Relevance to `developing-today/code`

1. **Zero-Tunnel Offline Brute-Force Resistance**: Embedding SPAKE directly into pre-authentication removes offline dictionary attacks against password-derived keys without adding certificate infrastructure.
2. **Strict Nonce/Scalar Freshness**: Prohibiting reuse of secret scalars `x`/`y` across distinct initial reply keys prevents key-recovery leaks across concurrent or retried sessions.
3. **Extensible Second-Factor Envelope**: Defining a clean `SF-NONE` baseline alongside a typed second-factor registry lets authentication protocols layer WebAuthn, TOTP, or hardware tokens without redesigning the core handshake.

## 4. Verification Checklist for Downstream Implementers

- Verify `x` and `y` are generated freshly from a CSPRNG per authentication attempt and never reused across different initial reply keys.
- Confirm `SPAKESecondFactor` with `SF-NONE` (ID `1`) strictly omits the `data` field.
- Confirm `PA-SPAKE-HINT` appears only inside authentication sets and never directly in a `pa-value` field.
