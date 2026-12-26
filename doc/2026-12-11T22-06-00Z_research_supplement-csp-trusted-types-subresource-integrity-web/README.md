# Research Supplement: Strict CSP, Trusted Types, SRI, and Cross-Origin Isolation (Track E: E43-E45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E43 strict nonce-based Content Security Policy CSP Level 3 with strict-dynamic vs. host allowlists, E44 Trusted Types API eliminating DOM XSS sinks in rich document editors, E45 Subresource Integrity SRI and COOP/COEP isolation for rendering untrusted user content in ID)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID renders rich user-authored Markdown, HTML previews, diagrams, and interactive embeds inside a web UI that also holds authenticated session capabilities. A single DOM XSS bug in a Markdown renderer or preview widget can exfiltrate session credentials or mutate documents silently:

1. Why do modern security guidelines favor strict nonce/hash-based CSP (`'strict-dynamic'`) over traditional domain allowlists?
2. How does the Trusted Types API turn dangerous DOM sinks (`innerHTML`, `eval`, `script.src`) into compile-time/runtime policy-checked boundaries?
3. How do Subresource Integrity (SRI), `COOP`/`COEP`, and sandboxed iframes protect ID when loading third-party assets or untrusted user embeds?

## 2. Primary Source Findings

### 2.1 Strict Nonce/Hash CSP vs. Domain Allowlists (E43)

Traditional host-based CSP allowlists (`script-src https://cdn.example.com`) are routinely bypassed via JSONP endpoints, open redirects, or user-uploaded bundles hosted on the same CDN. Strict CSP Level 3 replaces allowlists with a per-response cryptographic nonce (`'nonce-<random>'`) or script hash combined with `'strict-dynamic'`, `object-src 'none'`, and `base-uri 'none'` (see [MDN: Content Security Policy (CSP)](https://developer.mozilla.org/en-US/docs/Web/HTTP/CSP)).

- **Self-hosted advantage**: Because ID bundles its own frontend assets rather than pulling scripts from ad networks, enforcing `default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'` (plus per-request script nonces if inline boot scripts exist) is both clean and low-maintenance.

### 2.2 Trusted Types for DOM XSS Elimination (E44)

Even with strict CSP blocking external scripts, client-side code that passes unsanitized strings into `element.innerHTML`, `document.write()`, or `Range.createContextualFragment()` introduces DOM XSS. Enabling `Content-Security-Policy: require-trusted-types-for 'script'` instructs supporting browsers to reject raw strings at ~60+ dangerous DOM sinks unless they pass through an explicitly registered `trustedTypes.createPolicy(...)` sanitizer (such as a single DOMPurify wrapper) (see [MDN: Trusted Types API](https://developer.mozilla.org/en-US/docs/Web/API/Trusted_Types_API)).

- **Centralized auditability**: Security reviewers only need to audit the 1-2 named Trusted Types policies in the codebase rather than hunting for every HTML sink across hundreds of components.

### 2.3 Subresource Integrity (SRI) and Cross-Origin Isolation (E45)

- **SRI**: Any external stylesheet or script loaded from a third-party origin must carry an `integrity="sha384-..."` attribute and `crossorigin="anonymous"` so a compromised CDN cannot silently serve tampered code (see [MDN: Subresource Integrity](https://developer.mozilla.org/en-US/docs/Web/Security/Subresource_Integrity)).
- **COOP & COEP**: Setting `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` (or `credentialless`) isolates the browsing context group from cross-origin Spectre-style side-channel leaks and unlocks high-resolution timers / `SharedArrayBuffer` for multi-threaded WASM workers (see [MDN: Cross-Origin-Opener-Policy](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cross-Origin-Opener-Policy) and [MDN: Cross-Origin-Embedder-Policy](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cross-Origin-Embedder-Policy)).
- **Untrusted user HTML**: Render user-authored HTML/SVG previews inside a separate origin (or `<iframe sandbox="allow-scripts">` **never** combining `allow-scripts` with `allow-same-origin`).

## 3. Design Implications for ID

| Defense Layer    | Recommended Default for ID                                                         | Guardrail                                                                     |
| :--------------- | :--------------------------------------------------------------------------------- | :---------------------------------------------------------------------------- |
| Baseline CSP     | `default-src 'self'; script-src 'self'; object-src 'none'; base-uri 'none'`        | Roll out with `Content-Security-Policy-Report-Only` first to catch edge cases |
| DOM XSS sinks    | Centralize HTML sanitization in one Trusted Types policy (`id-html-sanitizer`)     | Ban raw `innerHTML` in lint rules outside the sanitizer module                |
| External assets  | Self-host all core JS/CSS/fonts; require SRI `sha384` if any CDN asset remains     | Eliminates third-party availability and supply-chain coupling                 |
| User HTML embeds | Isolate in sandboxed iframe without `allow-same-origin` + `allow-scripts` together | Prevents embedded previews from reading ID session cookies or DOM             |

## 4. Open Questions and Follow-Up Hooks

- Does enabling `COOP: same-origin` + `COEP: credentialless` unlock multi-threaded WASM (e.g., local SQLite/Tantivy search in the browser) without breaking OAuth popup redirects?
- Should ID expose a local CSP violation reporting endpoint (`/api/csp-report`) during development and E2E Playwright runs so regressions fail CI immediately?

## 5. Primary Sources

1. [MDN: Content Security Policy (CSP)](https://developer.mozilla.org/en-US/docs/Web/HTTP/CSP)
2. [MDN: Trusted Types API](https://developer.mozilla.org/en-US/docs/Web/API/Trusted_Types_API)
3. [MDN: Subresource Integrity (SRI)](https://developer.mozilla.org/en-US/docs/Web/Security/Subresource_Integrity)
4. [MDN: `Cross-Origin-Opener-Policy` (COOP)](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cross-Origin-Opener-Policy)
5. [MDN: `Cross-Origin-Embedder-Policy` (COEP)](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cross-Origin-Embedder-Policy)
   | Defense Layer | Recommended Default for ID | Guardrail |
   | :--- | :--- | :--- |
   | Baseline CSP | `default-src 'self'; script-src 'self'; object-src 'none'; base-uri 'none'` | Roll out with `Content-Security-Policy-Report-Only` first to catch edge cases |
   | DOM XSS sinks | Centralize HTML sanitization in one Trusted Types policy (`id-html-sanitizer`) | Ban raw `innerHTML` in lint rules outside the sanitizer module |
   | External assets | Self-host all core JS/CSS/fonts; require SRI `sha384` if any CDN asset remains | Eliminates third-party availability and supply-chain coupling |
   | User HTML embeds | Isolate in sandboxed iframe without `allow-same-origin` + `allow-scripts` together | Prevents embedded previews from reading ID session cookies or DOM |
