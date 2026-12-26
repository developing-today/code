# Track E Supplement (E97-E99): RFC 8628 OAuth 2.0 Device Authorization Grant & Polling Controls

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth & Web Application Defense) -- `E97`, `E98`, `E99`
- **Created**: 2026-12-12T19:10:00Z

## 1. Scope & Motivation

Internet-connected devices that lack a full browser or comfortable keyboard
(smart TVs, CLIs, IoT appliances, printers) cannot execute standard
redirect-based OAuth 2.0 authorization-code flows. RFC 8628 (August 2019)
defines the OAuth 2.0 Device Authorization Grant, splitting user authentication
onto a secondary browser-capable device while the constrained client polls the
token endpoint.

## 2. Protocol Flow & Polling Error Semantics (`E97`)

1. **Device Authorization Request**: Client sends `POST` to
   `device_authorization_endpoint` (`client_id`, `scope`) and receives
   `device_code` (high-entropy, never shown to user), `user_code` (short,
   human-enterable), `verification_uri` (plus optional
   `verification_uri_complete` for QR codes), `expires_in`, and `interval`
   (default **5 seconds** if omitted).
2. **User Verification (Out-of-Band)**: User visits `verification_uri` on a
   phone/laptop, authenticates, confirms `user_code`, and approves or denies.
3. **Token Polling (`grant_type=urn:ietf:params:oauth:grant-type:device_code`)**:

| Token Endpoint Error                                        | Client Action Required by RFC 8628                                                          |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| **`authorization_pending`**                                 | Keep polling at the current `interval`                                                      |
| **`slow_down`**                                             | Keep polling, but **increase `interval` by 5 seconds** for this and all subsequent requests |
| **`access_denied`** / **`expired_token`** / any other error | **Stop polling immediately** and surface error to user                                      |
| **Connection timeout**                                      | Unilaterally reduce polling frequency (exponential backoff) before retrying                 |

## 3. Security Boundaries & Phishing Defenses (`E98`)

- **Mandatory User Confirmation for `verification_uri_complete`**: When a
  client presents a QR code or pre-filled link containing `user_code`, RFC 8628
  Section 3.3.1 requires the verification page to display the code and ask the
  user to confirm it matches the physical device in front of them, because a
  pre-filled link alone cannot prove who initiated the flow.
- **Separate Entropy & Rate-Limiting Budgets**: Because `user_code` is short
  for human entry, the authorization server MUST strictly rate-limit failed
  `user_code` submissions and keep `expires_in` short; `device_code` must carry
  high cryptographic entropy and remain confidential to the polling device.
- **Not a Replacement for Browser-Capable Native Apps**: Mobile and desktop
  apps with system browsers should use Authorization Code + PKCE (RFC 8252),
  not RFC 8628, because Device Grant relies on human verification rather than
  redirect-bound PKCE.

## 4. Operational Best Practices (`E99`)

- **Enforce `Cache-Control: no-store`**: Return `Cache-Control: no-store` on
  both device-authorization and token responses so proxies never cache
  `device_code` or issued tokens.
- **Protect Against Fleet Polling Storms**: Always return explicit `interval`
  values and enforce server-side `slow_down` responses so large device fleets
  cannot overwhelm the token endpoint during outages.

## 5. Primary References

- RFC 8628 -- OAuth 2.0 Device Authorization Grant (IETF Standards Track, August 2019):
  https://www.rfc-editor.org/info/rfc8628/
- Authlib Documentation -- RFC 8628 OAuth 2.0 Device Authorization Grant:
  https://docs.authlib.org/en/stable/oauth2/specs/rfc8628.html
  | Token Endpoint Error | Client Action Required by RFC 8628 |
  | --- | --- |
  | **`authorization_pending`** | Keep polling at the current `interval` |
  | **`slow_down`** | Keep polling, but **increase `interval` by 5 seconds** for this and all subsequent requests |
  | **`access_denied`** / **`expired_token`** / any other error | **Stop polling immediately** and surface error to user |
  | **Connection timeout** | Unilaterally reduce polling frequency (exponential backoff) before retrying |
