# Track E Supplement (E64-E66): HTTP Strict Transport Security (HSTS, RFC 6797) & Preload List Rollout

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Security, Browser Sandboxing, Auth & Transport Hardening) -- `E64`, `E65`, `E66`
- **Created**: 2026-12-12T07:37:00Z

## 1. Scope & Motivation

HTTP Strict Transport Security (HSTS, RFC 6797) instructs browsers to upgrade
plaintext `http://` navigations and subresource requests to `https://` and to
refuse click-through overrides on TLS certificate errors. Standard header-driven
HSTS still has a Trust-On-First-Use (TOFU) window before the first HTTPS visit;
the browser HSTS preload list closes that window, but imposes irreversible
subdomain-wide commitments that can break legacy or internal hosts if rolled out
hastily.

## 2. RFC 6797 Directives & `hstspreload.org` Requirements (`E64`)

| Directive / Requirement     | Semantics                                                                               | Preload List Requirement (`hstspreload.org`)                                                                                      |
| --------------------------- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| **`max-age=<seconds>`**     | Duration the browser caches the HTTPS-only policy (`max-age=0` clears a dynamic policy) | At least `31536000` seconds (1 year); `63072000` (2 years) recommended                                                            |
| **`includeSubDomains`**     | Extends HTTPS-only enforcement to every nested subdomain                                | **Required** -- applies to ALL subdomains, including private/internal ones                                                        |
| **`preload`**               | Non-RFC-6797 opt-in signal authorizing inclusion in browser preload lists               | **Required** on the base registrable domain's HTTPS response                                                                      |
| **Redirect & Header Chain** | Browsers ignore `Strict-Transport-Security` over plaintext HTTP                         | Port 80 (if open) must redirect to HTTPS on the **same host** first; the HTTPS apex must emit HSTS even when redirecting to `www` |

Primary references:

- IETF RFC 6797 -- HTTP Strict Transport Security (HSTS): https://www.rfc-editor.org/info/rfc6797/
- HSTS Preload List Submission & Requirements: https://hstspreload.org/

## 3. Operational Pitfalls & Staged Rollout (`E65`)

- **Internal Subdomain Breakage**: Preloading covers every subdomain under the
  registrable domain -- including corporate intranet, staging, or IoT hosts that
  are not publicly reachable and may lack trusted TLS certificates. Removal from
  browser preload lists takes months across release channels.
- **Duplicate HSTS Headers**: When both a CDN edge and an origin server emit
  `Strict-Transport-Security`, RFC 6797 instructs user agents to process only the
  first header, and `hstspreload.org` rejects duplicate headers as an error.
- **Staged `max-age` Ramp**: Validate `includeSubDomains` safely by ramping
  `max-age` in stages: `300` (5 minutes) -> `604800` (1 week) -> `2592000`
  (1 month) -> `31536000` / `63072000`, adding `preload` only after every
  subdomain and internal tool is verified HTTPS-ready.

## 4. Transport Hardening Guidelines for ID (`E66`)

1. **Assign a Single Layer to Own `Strict-Transport-Security`**: Emit HSTS at the
   edge/reverse proxy on every HTTPS response (including redirects and `4xx`/`5xx`
   error pages) and strip duplicate origin headers.
2. **Use Staged `max-age` Before Enabling `includeSubDomains` or `preload`**:
   Audit DNS zones and internal hostnames before committing a registrable domain
   to `hstspreload.org`.
3. **Redirect `http://apex` -> `https://apex` Before `https://www`**: Preserve
   same-host HTTPS upgrade semantics so both RFC 6797 clients and the preload
   validator observe the apex HSTS header on the first HTTPS hop.
   | Directive / Requirement | Semantics | Preload List Requirement (`hstspreload.org`) |
   | --- | --- | --- |
   | **`max-age=<seconds>`** | Duration the browser caches the HTTPS-only policy (`max-age=0` clears a dynamic policy) | At least `31536000` seconds (1 year); `63072000` (2 years) recommended |
   | **`includeSubDomains`** | Extends HTTPS-only enforcement to every nested subdomain | **Required** -- applies to ALL subdomains, including private/internal ones |
   | **`preload`** | Non-RFC-6797 opt-in signal authorizing inclusion in browser preload lists | **Required** on the base registrable domain's HTTPS response |
   | **Redirect & Header Chain** | Browsers ignore `Strict-Transport-Security` over plaintext HTTP | Port 80 (if open) must redirect to HTTPS on the **same host** first; the HTTPS apex must emit HSTS even when redirecting to `www` |
