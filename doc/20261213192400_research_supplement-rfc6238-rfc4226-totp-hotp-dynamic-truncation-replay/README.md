# Research Supplement: RFC 6238 TOTP & RFC 4226 HOTP -- Dynamic Truncation, Time Steps & Replay Defense

- **Batch**: `21513-b123` (`code-producer-seat`)
- **Track / Cells**: Track E (`E160`-`E162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the HMAC-based One-Time Password (`HOTP`) dynamic truncation algorithm and its time-based `TOTP` extension from [RFC 4226: HOTP: An HMAC-Based One-Time Password Algorithm](https://www.rfc-editor.org/info/rfc4226/) and [RFC 6238: TOTP: Time-Based One-Time Password Algorithm](https://www.rfc-editor.org/info/rfc6238/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Dynamic Truncation (`DT`) in RFC 4226

- **Event-Based Moving Factor**: HOTP computes an HMAC over an 8-byte moving counter value (`C`) using a shared symmetric key (`K`) and extracts a short decimal passcode via **dynamic offset truncation**.
- **Offset Extraction**: For a 160-bit (20-byte) HMAC-SHA-1 digest `String[0..19]`, `OffsetBits` is the low-order 4 bits of `String[19]`, yielding `0 <= Offset <= 15`. The algorithm extracts the 4 bytes `String[Offset..Offset+3]`, masks the most significant bit to produce a 31-bit unsigned integer (avoiding signed/unsigned ambiguity), and reduces modulo `10^Digit` (typically 6 or 8 digits).
- **Resynchronization**: Because event counters can drift if a prover generates unused codes, verifiers maintain a bounded look-ahead window and may require a short consecutive sequence of HOTP values (`L`, default `1`) during resynchronization.

### 2.2 Time-Based Moving Factor & Key Sizing in RFC 6238

- **Time-Step Conversion**: TOTP replaces the HOTP event counter with a time-step counter derived from Unix time divided by a step size `X` (commonly 30 seconds), yielding short-lived OTP values without requiring persistent client-side counter increments.
- **Hash & Key Length Sizing**: RFC 6238 allows stronger HMAC hash functions (such as HMAC-SHA-256 and HMAC-SHA-512) in addition to HMAC-SHA-1. Keys SHOULD be generated with a cryptographically strong pseudorandom generator (following RFC 4086) and SHOULD match the length of the underlying HMAC output to facilitate interoperability and avoid unnecessary entropy bottlenecks.
- **Brute-Force & Replay Controls**: Because truncated 6-digit OTPs have only `10^6` possible values, security depends on strict server-side rate limiting/throttling, tight clock-skew tolerance windows, and tracking the last accepted time-step so a valid TOTP code cannot be replayed within the same time step.

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                           | Guardrail                                                                                                   |
| ------------------------------------------------- | ------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| Same-window TOTP replay                           | Accepting any code within the current `+/-1` time step without recording consumption | Persist the last accepted time-step counter per token and reject any submission with `T <= last_accepted_T` |
| Online brute-force guessing against 6-digit space | Omitting attempt throttling or allowing wide clock-drift windows                     | Enforce strict per-account exponential backoff/lockout and keep drift tolerance to minimal adjacent steps   |
| Undersized or predictable shared keys             | Deriving keys from weak PRNGs or short ASCII strings                                 | Generate CSPRNG keys sized to the HMAC digest length (20 bytes for SHA-1, 32 for SHA-256, 64 for SHA-512)   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6238: TOTP: Time-Based One-Time Password Algorithm -- RFC Editor](https://www.rfc-editor.org/info/rfc6238/)
- [RFC 4226: HOTP: An HMAC-Based One-Time Password Algorithm -- RFC Editor](https://www.rfc-editor.org/info/rfc4226/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Same-window TOTP replay | Accepting any code within the current `+/-1` time step without recording consumption | Persist the last accepted time-step counter per token and reject any submission with `T <= last_accepted_T` |
  | Online brute-force guessing against 6-digit space | Omitting attempt throttling or allowing wide clock-drift windows | Enforce strict per-account exponential backoff/lockout and keep drift tolerance to minimal adjacent steps |
  | Undersized or predictable shared keys | Deriving keys from weak PRNGs or short ASCII strings | Generate CSPRNG keys sized to the HMAC digest length (20 bytes for SHA-1, 32 for SHA-256, 64 for SHA-512) |
