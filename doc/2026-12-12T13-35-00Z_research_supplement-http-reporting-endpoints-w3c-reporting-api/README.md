# Track E Supplement (E82-E84): HTTP Reporting-Endpoints Header & W3C Reporting API

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Platform Security, Browser Isolation & HTTP Headers) -- `E82`, `E83`, `E84`
- **Created**: 2026-12-12T13:35:00Z

## 1. Scope & Motivation

Detecting Content Security Policy (CSP) violations, browser deprecations,
crash reports, Cross-Origin-Opener-Policy (COOP) isolation breaks, and
Permissions-Policy violations in production requires out-of-band browser
telemetry. The standardized `Reporting-Endpoints` HTTP response header replaces
the deprecated, non-standard JSON-valued `Report-To` header and the legacy CSP
`report-uri` directive with a clean Structured Field dictionary that routes
batched `application/reports+json` `POST` reports to named HTTPS collectors.

## 2. Syntax, Named Endpoints & CSP Integration (`E82`)

| Feature                                   | Header Syntax & Behavior                                                                                     | Operational Role                                                                                                                |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- |
| **`Reporting-Endpoints` Header**          | `Reporting-Endpoints: csp-endpoint="https://example.com/csp-reports", default="https://example.com/reports"` | Comma-separated dictionary mapping `<endpoint-name>="<https-url>"`; **non-secure (`http://`) URLs are ignored**                 |
| **`default` Endpoint**                    | `Reporting-Endpoints: default="https://example.com/reports"`                                                 | Fallback collector for reports without a header-level endpoint selector (e.g., browser deprecation reports, Permissions-Policy) |
| **CSP `report-to` Directive**             | `Content-Security-Policy: default-src 'self'; report-to csp-endpoint`                                        | Routes `CSPViolationReport` (`type: "csp-violation"`) via `POST` with `Content-Type: application/reports+json`                  |
| **`Content-Security-Policy-Report-Only`** | Supports all CSP directives except `sandbox`; requires `report-to` (or fallback `report-uri`) to have effect | Enables zero-breakage staging/dry-run validation of strict CSP rules in production                                              |
| **Legacy Compatibility (`report-uri`)**   | `Content-Security-Policy: ...; report-uri /csp-report; report-to csp-endpoint`                               | Browsers supporting `report-to` ignore `report-uri`; dual-emitting covers older user agents during migration                    |

Primary references:

- MDN Web Docs -- `Reporting-Endpoints` HTTP Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Reporting-Endpoints
- MDN Web Docs -- `Content-Security-Policy: report-to` Directive: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/report-to
- MDN Web Docs -- `Content-Security-Policy-Report-Only` Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy-Report-Only
- MDN Web Docs -- `Report-To` Header (Deprecation Notice): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Report-To

## 3. Common Deployment Pitfalls (`E83`)

- **Using Non-HTTPS Collector URLs or Unquoted Values**: `Reporting-Endpoints`
  requires quoted HTTPS URIs; `http://` URLs or unquoted values are silently
  ignored by browsers, resulting in zero telemetry.
- **Sending `Content-Security-Policy-Report-Only` Without `report-to`**: A
  report-only policy without a valid reporting directive has no effect and
  produces no server-side visibility.
- **Unbounded Collector Ingestion / Missing CORS & Rate Limits**: Violation
  spikes (e.g., from a noisy browser extension or misdeployed CDN asset) can
  flood the collector endpoint unless ingestion is rate-limited, sampled, and
  separated from primary application traffic.

## 4. Browser Violation Telemetry Guidelines for ID (`E84`)

1. **Migrate From `Report-To` to `Reporting-Endpoints` With Named Collectors**:
   Define dedicated HTTPS endpoints (e.g., `csp-endpoint`, `default`) and
   accept `Content-Type: application/reports+json` on an isolated ingestion
   route.
2. **Stage New CSP Policies With `Content-Security-Policy-Report-Only` First**:
   Dual-emit `report-to` alongside `report-uri` during transition periods, and
   monitor violation rates before flipping to enforcing `Content-Security-Policy`.
3. **Scrub PII & Rate-Limit Report Ingestion**: Strip sensitive query strings
   or fragments from reported URLs and cap per-IP report volume so client-side
   report bursts cannot degrade backend services.
   | Feature | Header Syntax & Behavior | Operational Role |
   | --- | --- | --- |
   | **`Reporting-Endpoints` Header** | `Reporting-Endpoints: csp-endpoint="https://example.com/csp-reports", default="https://example.com/reports"` | Comma-separated dictionary mapping `<endpoint-name>="<https-url>"`; **non-secure (`http://`) URLs are ignored** |
   | **`default` Endpoint** | `Reporting-Endpoints: default="https://example.com/reports"` | Fallback collector for reports without a header-level endpoint selector (e.g., browser deprecation reports, Permissions-Policy) |
   | **CSP `report-to` Directive** | `Content-Security-Policy: default-src 'self'; report-to csp-endpoint` | Routes `CSPViolationReport` (`type: "csp-violation"`) via `POST` with `Content-Type: application/reports+json` |
   | **`Content-Security-Policy-Report-Only`** | Supports all CSP directives except `sandbox`; requires `report-to` (or fallback `report-uri`) to have effect | Enables zero-breakage staging/dry-run validation of strict CSP rules in production |
   | **Legacy Compatibility (`report-uri`)** | `Content-Security-Policy: ...; report-uri /csp-report; report-to csp-endpoint` | Browsers supporting `report-to` ignore `report-uri`; dual-emitting covers older user agents during migration |
