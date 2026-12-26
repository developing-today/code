# Research Supplement: RFC 8252 (BCP 212) -- OAuth 2.0 for Native Apps

- **Batch**: `21513-b118` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E154`-`E156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes native desktop and mobile OAuth 2.0 authorization-flow requirements, external user-agent mandates, and loopback/redirect URI patterns from [RFC 8252: OAuth 2.0 for Native Apps (BCP 212)](https://www.rfc-editor.org/info/rfc8252/) and [RFC 9700: Best Current Practice for OAuth 2.0 Security](https://www.rfc-editor.org/info/rfc9700/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 External User-Agent Mandate vs. Embedded Webviews

- **Mandatory External User-Agent (Section 6)**: Native apps **MUST** perform OAuth 2.0 authorization requests using an **external user-agent** -- specifically the platform's system browser or OS-provided in-app browser tab (`ASWebAuthenticationSession` / Chrome Custom Tabs) -- rather than an embedded webview.
- **Why Embedded Webviews Are Disallowed**: Embedded webviews allow the host app to inspect cookies, keystrokes, and user authentication inputs directly, breaking the OAuth trust boundary, preventing single sign-on (SSO) with existing browser sessions, and training users to enter passwords into untrusted UI surfaces.

### 2.2 Redirect URI Patterns & Public-Client Protections

- **Three Approved Redirect Patterns (Section 7)**:
  1. **Private-Use URI Schemes** (reverse-domain notation such as `com.example.app:/oauth2redirect`): Supported on mobile/desktop platforms, though vulnerable to scheme hijacking by malicious apps unless paired with PKCE.
  2. **Claimed "https" Scheme URI Redirection** (App Links / Universal Links): Preferred on mobile platforms because the OS cryptographically associates the HTTPS domain with the verified app package.
  3. **Loopback Interface Redirection (Section 7.3)**: Preferred for desktop and CLI apps. The native app binds a local HTTP listener on `http://127.0.0.1:<port>/...` or `http://[::1]:<port>/...` (preferring IP literals over `localhost` to avoid DNS/hosts resolution pitfalls). Per RFC 8252 Section 7.3 and RFC 9700, authorization servers MUST allow any ephemeral port on registered loopback redirect URIs.
- **PKCE Mandatory for Native Public Clients**: Because native apps cannot safely embed static client authentication material and custom/loopback redirect URIs can be intercepted on shared devices, native apps MUST use Proof Key for Code Exchange (PKCE, `S256`) on every authorization code flow.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                | Guardrail                                                                                                             |
| ----------------------------------------------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Password harvesting risk & broken SSO                       | Rendering the IdP login page inside an embedded WebView / Electron window | Always launch the OS system browser or OS-isolated in-app browser tab (`ASWebAuthenticationSession` / Custom Tabs)    |
| Authorization code interception by another local app        | Using a custom URI scheme or loopback redirect without PKCE               | Enforce PKCE (`code_challenge_method=S256`) and prefer Claimed HTTPS links on mobile or ephemeral loopback on desktop |
| `localhost` redirect failures on IPv4/IPv6 dual-stack hosts | Registering `http://localhost` instead of numeric loopback literals       | Bind and register `http://127.0.0.1` or `http://[::1]` with ephemeral port matching per RFC 8252 Section 7.3          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8252: OAuth 2.0 for Native Apps (BCP 212) -- RFC Editor](https://www.rfc-editor.org/info/rfc8252/)
- [RFC 9700: Best Current Practice for OAuth 2.0 Security -- RFC Editor](https://www.rfc-editor.org/info/rfc9700/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Password harvesting risk & broken SSO | Rendering the IdP login page inside an embedded WebView / Electron window | Always launch the OS system browser or OS-isolated in-app browser tab (`ASWebAuthenticationSession` / Custom Tabs) |
  | Authorization code interception by another local app | Using a custom URI scheme or loopback redirect without PKCE | Enforce PKCE (`code_challenge_method=S256`) and prefer Claimed HTTPS links on mobile or ephemeral loopback on desktop |
  | `localhost` redirect failures on IPv4/IPv6 dual-stack hosts | Registering `http://localhost` instead of numeric loopback literals | Bind and register `http://127.0.0.1` or `http://[::1]` with ephemeral port matching per RFC 8252 Section 7.3 |
