# RFC 10027 (BCP 247): Best Current Practice for Security of Cross-Device Flows

- **Source:** [RFC 10027](https://www.rfc-editor.org/info/rfc10027/)
- **DOI:** `10.17487/RFC10027`
- **Status:** Best Current Practice (BCP 247, IETF Stream, OAUTH WG / SEC Area)
- **Published:** August 2026
- **Authors:** P. Kasselman (Defakto Security), D. Fett (Authlete), F. Skokan (Okta)
- **Normative Basis:** RFC 6749 (OAuth 2.0), RFC 7636 (PKCE), RFC 7662 (Token Introspection), RFC 8628 (Device Authorization Grant), OpenID CIBA 1.0, OpenID CAEP 1.0 / SSF 1.0, FIDO CTAP 2.2, W3C WebAuthn Level 3, IEEE 802.15.4-2024
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Threat Model and Core Vulnerability

Cross-device flows span a **Consumption Device** (e.g., smart TV, kiosk, whiteboard, or desktop) and an **Authorization Device** (e.g., smartphone or authenticated workstation). Because there is no mutually authenticated channel between the two devices, the end user is forced to act as the channel authenticator -- deciding whether a QR code, user code, or push prompt originated from a legitimate context.

RFC 10027 defines two primary attack classes (excluding colluding-user scenarios):

- **Cross-Device Consent Phishing (CDCP):** In cross-device authorization flows (e.g., OAuth 2.0 Device Authorization Grant RFC 8628, OpenID CIBA, OpenID.SIOPv2, OpenID.VP), an attacker initiates an authorization request on their own Consumption Device and uses social engineering to alter the context (embedding QR/user codes in phishing emails, placing copied QR stickers on physical assets, or bombarding users with push notifications). Rather than harvesting passwords, the attacker obtains access and refresh tokens even when strong MFA is enforced.
- **Cross-Device Session Phishing (CDSP):** In cross-device session transfer flows (e.g., device onboarding, application bootstrap, OpenID.VCI Pre-Authorized Code Flow), an attacker tricks an authenticated user into initiating a session transfer on their Authorization Device and forwarding the resulting QR/session transfer code to the attacker's Consumption Device.

## 2. Normative Best Practices (Section 2)

1. Implementers **MUST** perform a risk assessment weighing CDCP/CDSP risks against user benefits before deploying cross-device flows.
2. Implementers **SHOULD** avoid cross-device flows if identified risks cannot be sufficiently mitigated.
3. Implementers **SHOULD** follow the protocol selection hierarchy in Section 4 (preferring phishing-resistant, proximity-verified flows).
4. Implementers **MUST** select appropriate defense-in-depth mitigations from Section 3 matching their risk assessment.
5. Implementers **SHOULD** include **proximity enforcement** as one of the selected mitigations whenever feasible.
6. Cross-device protocols (and cross-device modes of dual-mode protocols such as SIOPv2 or OpenID.VP) **SHOULD NOT** be used for **same-device** scenarios; use OAuth 2.0 Authorization Code Grant with PKCE (RFC 6749 + RFC 7636) or OpenID Connect Core instead.

## 3. Flow Patterns (Section 3)

| Flow Category                 | Pattern                             | Mechanism / Examples                                                                                                                                   |
| ----------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Cross-Device Authorization    | User-Transferred Session Data       | Consumption Device displays QR/user code from AS; user scans/enters on Authorization Device (e.g., RFC 8628, OpenID.VP).                               |
| Cross-Device Authorization    | Backchannel-Transferred Session     | Consumption Device triggers AS via backchannel; AS pushes prompt to Authorization Device (e.g., CIBA).                                                 |
| Cross-Device Authorization    | User-Transferred Authorization Data | Consumption Device triggers AS via backchannel; AS sends OTP/code to Authorization Device; user enters code on Consumption Device.                     |
| Cross-Device Session Transfer | Cross-Device Session Transfer       | Authenticated user initiates transfer on Authorization Device; transfers session code/QR to Consumption Device (e.g., OpenID.VCI Pre-Authorized Code). |

## 4. Practical Defense-in-Depth Mitigations (Section 6.1)

Mitigations operate across three defensive phases (**Prevent**, **Disrupt**, **Recover**):

| Mitigation                                 | Phase(s)         | Key Mechanism & Trade-offs                                                                                                                                                                                                                     |
| ------------------------------------------ | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Establish Proximity**                    | Prevent, Disrupt | Physical connection, wireless ranging (NFC, BLE -- as in FIDO CDA / W3C Digital Credentials API -- or UWB per IEEE 802.15.4z), shared network/IP check, or relative GNSS/IP geolocation. Watch for NAT/VPN false negatives and privacy impact. |
| **Short-Lived / Time-Bound Codes**         | Disrupt          | Shrinks window for phishing relay (note: dynamic phishing kits like SquarePhish request codes on demand).                                                                                                                                      |
| **One-Time / Limited-Use Codes**           | Disrupt          | Prevents mass-mailing a single QR/user code to multiple victims.                                                                                                                                                                               |
| **Unique Codes + Deny List**               | Disrupt          | Detects repeated submission of the same code across victims via sliding-window deny lists.                                                                                                                                                     |
| **Content Filtering**                      | Disrupt          | Anti-spam / messaging filters detect repeated QR/user codes sent across recipients.                                                                                                                                                            |
| **Detect and Remediate**                   | Recover          | Invalidate compromised tokens via Token Introspection (RFC 7662) and terminate sessions via OpenID CAEP / Shared Signals Framework (SSF).                                                                                                      |
| **Trusted Devices**                        | Prevent          | Restrict flow initiation to pre-registered, MDM-managed, or hardware-attested (TPM) Consumption Devices.                                                                                                                                       |
| **Trusted Networks**                       | Prevent          | Restrict initiation to corporate/perimeter IP sets or SIM-verified networks.                                                                                                                                                                   |
| **Limited Scopes**                         | Recover          | Issue reduced-privilege tokens for unauthenticated-channel flows.                                                                                                                                                                              |
| **Short-Lived Tokens**                     | Recover          | Limit access/refresh token lifetimes based on risk context.                                                                                                                                                                                    |
| **Rate Limits**                            | Prevent, Disrupt | Cap per-client code requests and per-user push prompts (mitigates MFA fatigue / consent overload).                                                                                                                                             |
| **Sender-Constrained Tokens**              | Recover          | Bind issued tokens to device keys (ideally hardware-backed) to prevent token export and resale.                                                                                                                                                |
| **User Education & Context-Preserving UX** | Prevent          | Clearly display who initiated the flow, where, and why; give "Decline" equal or default prominence; reinforce where legitimate QR codes appear.                                                                                                |
| **Authenticate then Initiate**             | Prevent          | Require phishing-resistant authentication on the Consumption Device before initiating a backchannel flow.                                                                                                                                      |
| **Request Initiation Verification**        | Disrupt          | Deliver an out-of-band OTP/PIN to confirm user-initiated requests.                                                                                                                                                                             |
| **Request Binding with Out-of-Band Data**  | Disrupt          | Embed user-entered out-of-band context (serial, PIN, location) into the QR code for verification on the Authorization Device.                                                                                                                  |

## 5. Protocol Selection Guidance (Section 6.2)

1. **Preferred -- FIDO2 / WebAuthn with CTAP 2.2 Hybrid Transports (FIDO CDA):** **SHOULD** be used whenever devices support BLE and WebAuthn/CTAP 2.2. Proves physical proximity via encrypted BLE advertisements and origin-bound asymmetric cryptography. Combine with OAuth 2.0 Authorization Code Grant + PKCE (RFC 6749 + RFC 7636) to replace RFC 8628 for smart TVs/whiteboards. For verifiable credential presentation, use the W3C Digital Credentials API with BLE proximity.
2. **Secondary -- OpenID CIBA:** Use when FIDO CDA is unavailable, the Consumption Device can capture a user identifier, and the AS can reach a registered Authorization Device. Pair with proximity, rate limits, and trusted-device/network controls.
3. **Last Resort -- OAuth 2.0 Device Authorization Grant (RFC 8628):** Least-common-denominator fallback only when device constraints rule out safer options. Avoid for sensitive, high-value, or business-critical resources; always layer proximity or pre-registered trusted-device controls.

## 6. Formal Analysis Summary and IANA (Sections 6.3, 8)

- **Formal Methods:** Web Infrastructure Model (WIM) analyses of SIOPv2 (Bauer 2022) and GNAP (Helmschmidt 2022) confirmed cross-device request replay attacks and showed Cross-Device Stubs (trusted-device linking) mitigate them; ASLan++/SATMC analyses (Pernpruner et al. 2020, 2023) formalized "implicit attacks" (CDCP) and validated out-of-band request binding and verification mitigations.
- **IANA:** No IANA actions.
