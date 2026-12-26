# RFC 9788: Header Protection for Cryptographically Protected Email

- **Batch / Track**: `21513-b695` / Track D (`D919-D921`)
- **Primary Source**: RFC 9788 -- _Header Protection for Cryptographically Protected Email_ (D. K. Gillmor, B. Hoeneisen, A. Melnikov; IETF LAMPS WG; August 2025; Proposed Standard; updates RFC 8551)
- **Canonical URL**: https://www.rfc-editor.org/rfc/rfc9788.html
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Update to RFC 8551

RFC 9788 supersedes the legacy S/MIME 3.1 `message/rfc822` wrapping scheme (`RFC8551HP`, Section 3.1 of RFC 8551), which caused legacy MUAs to display protected messages as unreadable or detached forwarded attachments. Instead, RFC 9788 copies all composer-known Non-Structural Header Fields directly onto the root of the **Cryptographic Payload** (the **Inner Header Section**), providing end-to-end cryptographic integrity and authenticity without an intervening `message/rfc822` wrapper. The mechanism is specified for S/MIME (RFC 8551) and also applies to PGP/MIME (RFC 3156 / RFC 9580).

- **In Scope**: Single-signature signed-only messages and signed-and-encrypted messages (encrypt outside, sign inside).
- **Out of Scope**: Encrypted-only (unsigned) messages, triple-wrapped messages, multi-signature messages, and signatures placed outside encryption.
- **Legacy Generation Prohibition**: Conformant MUAs **MUST NOT** generate `RFC8551HP` messages (though they MAY render or reply to incoming `RFC8551HP` messages per Section 4.10).

## 2. Internet Message Format Extensions

### 2.1 `Content-Type` Parameters

| Parameter           | Valid Values          | Placement & Normative Rules                                                                                                                                                                                                                                                                                                                                        |
| ------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `hp`                | `"clear"`, `"cipher"` | MUST appear only on the `Content-Type` at the root of the Cryptographic Payload (MUST be ignored elsewhere). `"clear"` indicates signed-only Header Protection; `"cipher"` indicates signed-and-encrypted Header Protection. MUST NOT emit `hp="cipher"` on an unencrypted message; renderers MUST NOT treat `hp="cipher"` as proof of an actual encryption layer. |
| `hp-legacy-display` | `1`                   | Placed only on a `text/plain` or `text/html` Main Body Part leaf inside an encrypted Cryptographic Payload when a decorative Legacy Display Element was prepended for decryption-capable Legacy MUAs. MUST NOT be added to attachments (`Content-Disposition: attachment`) or non-Main Body Parts.                                                                 |

### 2.2 `HP-Outer` Header Field

- Used **only** in the Inner Header Section at the root of the Cryptographic Payload of an **encrypted** message (never in signed-only messages; MUST be ignored if placed elsewhere).
- ABNF: `hp-outer = "HP-Outer:" [FWS] field-name ": " hp-outer-value CRLF`
- A composing MUA **MUST** emit one `HP-Outer` field for every Non-Structural Header Field intentionally placed in the unprotected Outer Header Section.
- Any inner Non-Structural Header Field absent from `HP-Outer` was removed from the Outer Header Section; any inner field whose `(name, value)` does not match an `HP-Outer` entry was obscured. This defeats active intermediaries that strip outer headers to trick recipients into overestimating header confidentiality.

## 3. Header Confidentiality Policies (HCPs)

An HCP is a local composer function `hcp(name, val_in) -> val_out` applied only to Non-Structural Header Fields on encrypted messages (`val_out` is either identical to `val_in`, `null` for removal, or 7-bit clean printable ASCII / RFC 2047 encoded-word without control or NUL characters). The HCP name never appears on the wire.

| Registered HCP           | Behavior                                                                                                                        | Recommended Default                                            |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| `hcp_baseline`           | Replaces `Subject` with literal `[...]`; removes `Comments` and `Keywords` (`null`); passes all other fields unchanged.         | **Yes** (Recommended default; MUST obscure at least `Subject`) |
| `hcp_shy`                | Extends `hcp_baseline`: strips display-names from `From`, `To`, `Cc` (retaining `addr-spec` only) and normalizes `Date` to UTC. | No                                                             |
| `hcp_no_confidentiality` | Returns `val_in` unchanged for all fields.                                                                                      | No (MUST NOT be default without local override)                |

- **From `addr-spec` Preservation**: `hcp("From", val_in)` SHOULD preserve the `addr-spec` so MTA-authenticated outer `From` checks do not trigger false mismatch warnings.
- **Usability**: MUAs SHOULD NOT require Ordinary Users to choose or define an HCP.

## 4. Receiving, Rendering, and Reply/Forward Safety

1. **Header Extraction (`HeaderSetsFromMessage`)**: Splits inner Cryptographic Payload headers into `refouter` (parsed from `HP-Outer`) and `refprotected` (all other inner Non-Structural headers), completely independent of the untrusted Outer Header Section.
2. **Per-Field Protection State (`HeaderFieldProtection`)**: Assigns each protected `(h, v)` exactly one state: `unprotected`, `signed-only`, `encrypted-only`, or `signed-and-encrypted`. A field is confidential only if the message is encrypted, `hp="cipher"`, and `(h, v)` is absent from `refouter`. If an originally signed-only message (`hp="clear"`) is wrapped in encryption in transit, missing `HP-Outer` entries MUST NOT be treated as confidential.
3. **Legacy Display Stripping**: Conformant MUAs MUST hide `hp-legacy-display="1"` elements on render and drop them from replies/forwards:
   - `text/plain`: discard leading lines up to and including the first blank line (composer MUST unfold whitespace and strip embedded double newlines).
   - `text/html`: omit `<div class="header-protection-legacy-display">` inside `<body>` (composer MUST HTML-escape `<`, `>`, `'`, `"`, `&`).
4. **From Header Field Mismatch Defense**: Compare inner vs actual outer `From` `addr-spec` (converting IDNA U-labels to A-labels per RFC 5890/5891, case-insensitive ASCII domain comparison, then local-part match). If there is a mismatch **and** no valid signature bound to the inner `From` address, the MUA SHOULD warn the user (showing both addresses) and fall back to rendering the outer `From` when relying on MTA authentication.
5. **Reply/Forward Leakage & Misdirection Prevention**:
   - Destination fields (`To`, `Cc`, `Reply-To`, `Mail-Followup-To`) MUST be populated strictly from protected headers (never outer headers), blocking MITM reply-redirection attacks.
   - `ReferenceHCP(refmsg, respond)` computes a single-use ephemeral HCP by diffing `respond(refprotected)` against `respond(refouter)` so previously confidential headers never leak into cleartext replies even if the replying MUA uses a more conservative HCP.
6. **Transit-Added Headers**: Renderers MAY surface known transit-added outer headers such as `List-*` and `Archived-At` (optionally verified via DKIM/ARC). Automated email control channels MUST rely only on protected headers and MUST strip Legacy Display Elements before parsing.

## 5. IANA Registrations and Conformance Checks

- **Permanent Message Header Field Names**: Registered `HP-Outer` (protocol `mail`, status `standard`); added RFC 9788 reference to `Content-Type`.
- **Mail Header Confidentiality Policies** (new registry under MAIL Parameters): `hcp_no_confidentiality` (`N`), `hcp_baseline` (`Y`), `hcp_shy` (`N`). Policy: Specification Required for `Recommended=N`; IETF Review (with Designated Expert) for `Recommended=Y` or flipping `Recommended`.
- **Conformance Checks**:
  1. Confirm `hp="clear"` / `hp="cipher"` appears only at the Cryptographic Payload root and `hp="cipher"` is never emitted without encryption.
  2. Confirm `hcp_baseline` replaces `Subject` with `[...]`, removes `Comments`/`Keywords`, and records all exposed outer headers in `HP-Outer`.
  3. Confirm `ReferenceHCP` prevents confidential header leakage in replies and destination addresses come strictly from protected headers.
  4. Confirm `From` mismatch without a bound valid signature raises a warning and falls back to outer `From`.
