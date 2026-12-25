# Track E Supplement (E67-E69): W3C Permissions-Policy Header & iframe Feature Delegation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Security, Browser Sandboxing, Auth & Transport Hardening) -- `E67`, `E68`, `E69`
- **Created**: 2026-12-12T08:59:00Z

## 1. Scope & Motivation

Content Security Policy (CSP) governs where scripts and resources load from,
and `iframe sandbox` restricts frame capabilities broadly, but neither provides
granular per-origin control over powerful browser APIs (`camera`, `microphone`,
`geolocation`, `payment`, `usb`, `fullscreen`). W3C Permissions Policy
(superseding the legacy `Feature-Policy` header) lets top-level documents
disable unused hardware/privacy APIs outright and delegate specific features
only to explicitly trusted embedded origins.

## 2. Header Syntax, Allowlists & `iframe allow` Inheritance (`E67`)

`Permissions-Policy` is a Structured Field dictionary (`<directive>=<allowlist>`),
whereas `<iframe allow="...">` retains space-separated legacy allowlist syntax:

| Allowlist Value         | HTTP `Permissions-Policy` Syntax                | `<iframe allow="...">` Equivalent                     | Effect                                                                                                  |
| ----------------------- | ----------------------------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| **Empty (disable all)** | `geolocation=()`                                | `allow="geolocation 'none'"`                          | Disables feature in top-level document AND all nested `<iframe>`s regardless of origin                  |
| **Same-origin only**    | `camera=(self)`                                 | `allow="camera 'self'"`                               | Allowed in top-level document and same-origin frames; blocked in cross-origin frames                    |
| **Specific origins**    | `geolocation=(self "https://maps.example.com")` | `allow="geolocation 'self' https://maps.example.com"` | Note: origins are quoted in the HTTP header, unquoted in `<iframe allow>`                               |
| **Frame `src` origin**  | N/A (header-only)                               | `allow="geolocation"` (shorthand for `'src'`)         | Grants feature only to the `iframe`'s declared `src` origin (if also permitted by parent's HTTP header) |
| **All origins**         | `fullscreen=*`                                  | `allow="fullscreen *"`                                | Allowed in top-level and all nested frames (avoid for sensitive sensors)                                |

Primary references:

- W3C Specification -- Permissions Policy: https://www.w3.org/TR/permissions-policy/
- MDN Web Docs -- Permissions Policy Guide & Syntax: https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Permissions_Policy

## 3. Inheritance & Security Pitfalls (`E68`)

- **Strict Narrowing Across Frame Boundaries**: A child `<iframe allow="...">`
  can only _narrow_ or delegate within the parent document's `Permissions-Policy`
  header -- it cannot re-enable a feature disabled by `feature=()` in the top-
  level header. Conversely, if a frame redirects to an unapproved origin, the
  parent's origin-scoped allowlist blocks the rogue origin automatically.
- **Permission Prompt Piggybacking**: Without `Permissions-Policy`, third-party
  scripts running in the top-level browsing context share the user's prior
  origin-level grants for `camera`, `microphone`, or `geolocation` without
  triggering a new prompt.
- **Complementary to `iframe sandbox`**: Permissions Policy does not replace
  CSP or `<iframe sandbox>`; combine them so untrusted embeds remain isolated
  from storage, top-navigation, and sensitive device APIs simultaneously.

## 4. Browser Hardening Guidelines for ID (`E69`)

1. **Ship a Default-Deny Baseline `Permissions-Policy` Header on All HTML
   Responses**: Explicitly disable unused powerful APIs (e.g.,
   `camera=(), microphone=(), geolocation=(), usb=(), payment=()`).
2. **Scope Delegated Features to Explicit Origins at Both Layers**: List the
   exact trusted origin in the top-level `Permissions-Policy` header AND grant
   only the minimum feature in the specific `<iframe allow="...">` attribute.
3. **Avoid Mixing Legacy `Feature-Policy` and `Permissions-Policy` Syntax**:
   Remember that `Permissions-Policy` uses Structured Field parentheses and
   quoted origin strings (`(self "https://...")`), whereas `iframe allow` uses
   unquoted origins and `'self'`/`'none'`.
   | Allowlist Value | HTTP `Permissions-Policy` Syntax | `<iframe allow="...">` Equivalent | Effect |
   | --- | --- | --- | --- |
   | **Empty (disable all)** | `geolocation=()` | `allow="geolocation 'none'"` | Disables feature in top-level document AND all nested `<iframe>`s regardless of origin |
   | **Same-origin only** | `camera=(self)` | `allow="camera 'self'"` | Allowed in top-level document and same-origin frames; blocked in cross-origin frames |
   | **Specific origins** | `geolocation=(self "https://maps.example.com")` | `allow="geolocation 'self' https://maps.example.com"` | Note: origins are quoted in the HTTP header, unquoted in `<iframe allow>` |
   | **Frame `src` origin** | N/A (header-only) | `allow="geolocation"` (shorthand for `'src'`) | Grants feature only to the `iframe`'s declared `src` origin (if also permitted by parent's HTTP header) |
   | **All origins** | `fullscreen=*` | `allow="fullscreen *"` | Allowed in top-level and all nested frames (avoid for sensitive sensors) |
   can only _narrow_ or delegate within the parent document's `Permissions-Policy`
