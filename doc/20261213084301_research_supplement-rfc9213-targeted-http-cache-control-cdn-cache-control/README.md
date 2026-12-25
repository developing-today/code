# Research Supplement: Targeted HTTP Cache Control (`RFC 9213` & `CDN-Cache-Control`)

- **Batch**: `21513-b102` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C133`-`C135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes multi-tier HTTP cache targeting conventions and the `CDN-Cache-Control` response header from [RFC 9213: Targeted HTTP Cache Control](https://www.rfc-editor.org/info/rfc9213/) (June 2022).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why `Cache-Control` Alone Breaks Multi-Tier Caching

Standard `Cache-Control` has limited target granularity (`s-maxage` distinguishes shared caches from browsers, but extensions like `stale-while-revalidate` or `no-store` apply uniformly across all layers). RFC 9213 defines a standard framework for response headers targeting specific cache classes and standardizes **`CDN-Cache-Control`** for Content Delivery Network caches:

- **Independent CDN vs. Browser Policies**: Sending `CDN-Cache-Control: max-age=600` alongside `Cache-Control: no-store` instructs CDN caches to store and serve the response as fresh for 600 seconds while preventing browsers and non-CDN caches from storing it at all.
- **Forwarding Behavior**: CDN caches that consume `CDN-Cache-Control` typically forward it to downstream CDN layers, though they may strip it when configured and known to be unused downstream.

### 2.2 Dictionary Structured Fields Syntax & Error Handling

- **Strict Structured Fields Parsing**: Every targeted cache-control header is an HTTP **Dictionary Structured Field** (not legacy `Cache-Control` syntax). Using a legacy `Cache-Control` parser introduces interoperability bugs because error handling differs.
- **Type Mapping**: Directive values map to Structured Field types -- absent values map to Boolean `true` (e.g., `no-store`), quoted strings to String, and tokens to Integer/Decimal/Token (e.g., `max-age` as Integer). Implementations must not coerce mismatched types (such as accepting a Decimal for `max-age`).
- **Fail-Safe Fallback**: If a targeted field is empty or encounters a **parsing error**, the cache **must ignore that targeted field entirely** and fall back to less-specific mechanisms (e.g., `Cache-Control`).

## 3. Architecture & Operational Guardrails

| Hazard                                                                               | Root Cause                                                                                                            | Guardrail                                                                                                                            |
| ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| CDN silently ignores `CDN-Cache-Control` and falls back to `Cache-Control: no-store` | Malformed Structured Field syntax (e.g., unquoted string starting with non-alphabetic character or decimal `max-age`) | Serialize `CDN-Cache-Control` with a compliant RFC 9651 Structured Fields serializer and lint in CI                                  |
| Stale content pinned in browsers after origin purge                                  | Relying on `Cache-Control: max-age=600` instead of separating edge and client TTLs                                    | Set short browser `Cache-Control` (or `no-cache`/`no-store`) and long `CDN-Cache-Control: max-age=...` paired with active CDN purges |
| Vendor-specific cache headers collide across multi-CDN deployments                   | Using proprietary headers (`Surrogate-Control`, vendor-prefixed headers) inconsistently                               | Standardize on `CDN-Cache-Control` (RFC 9213) as the portable baseline across CDN providers                                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9213: Targeted HTTP Cache Control -- RFC Editor](https://www.rfc-editor.org/info/rfc9213/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | CDN silently ignores `CDN-Cache-Control` and falls back to `Cache-Control: no-store` | Malformed Structured Field syntax (e.g., unquoted string starting with non-alphabetic character or decimal `max-age`) | Serialize `CDN-Cache-Control` with a compliant RFC 9651 Structured Fields serializer and lint in CI |
  | Stale content pinned in browsers after origin purge | Relying on `Cache-Control: max-age=600` instead of separating edge and client TTLs | Set short browser `Cache-Control` (or `no-cache`/`no-store`) and long `CDN-Cache-Control: max-age=...` paired with active CDN purges |
  | Vendor-specific cache headers collide across multi-CDN deployments | Using proprietary headers (`Surrogate-Control`, vendor-prefixed headers) inconsistently | Standardize on `CDN-Cache-Control` (RFC 9213) as the portable baseline across CDN providers |
