# Research Supplement: RFC 9110 Sections 10.1.5 & 10.2.4 -- `User-Agent`, `Server` & Product Disclosure

- **Batch**: `21513-b179` (`code-producer-seat`)
- **Track / Cells**: Track E (`E235`-`E237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) ([RFC 9110 Metadata & Security Considerations](https://datatracker.ietf.org/doc/rfc9110/)) covering Section 10.1.5 (`User-Agent`), Section 10.2.4 (`Server`), product token syntax, Disclosure of Product Information, and Section 17.8 (Privacy of Server Log Information).

## 2. Product Token Syntax & Context Fields (`E235`)

- **Shared `product` grammar**: Both `User-Agent` (Section 10.1.5, request context) and `Server` (Section 10.2.4, response context) identify originating software using product tokens of the form `product = token ["/" product-version]`, optionally accompanied by parenthesized comments (analogous to optional software comments permitted in `Via`, Section 7.6.3).
- **Distinct roles**: `User-Agent` describes the client software originating the request for diagnostics, interoperability, and traffic attribution, while `Server` describes the origin server software handling the request.

## 3. Disclosure of Product Information & Log Privacy (`E236`)

- **Fingerprinting and reconnaissance surface**: RFC 9110 explicitly warns under _Disclosure of Product Information_ that `User-Agent` (Section 10.1.5), `Via` (Section 7.6.3), and `Server` (Section 10.2.4) frequently reveal software identities, versions, and underlying runtime details. Overly verbose `Server` headers simplify automated targeting of known patch-level vulnerabilities, while overly detailed `User-Agent` strings enable passive client fingerprinting.
- **Privacy of server logs (Section 17.8)**: Because `User-Agent` and related request context fields are routinely persisted in access logs, operators must treat server logs as privacy-sensitive data subject to retention limits and access controls.

## 4. Production Hardening Guardrails (`E237`)

- **Minimize `Server` banner detail on public edges**: Strip or normalize granular version numbers, OS distributions, and backend module lists at reverse proxies and ingress controllers.
- **Never use `User-Agent` for authorization or security checks**: `User-Agent` is caller-supplied and trivially spoofed; restrict its use to telemetry, rate-limit diagnostics, and non-security compatibility workarounds.
- **Emit concise, purposeful `User-Agent` strings from automated clients**: Include only a stable service/tool token and contact or doc identifier when calling external APIs without leaking internal hostnames or private build metadata.

## 5. Actionable Engineering Takeaways

1. **Normalize or omit detailed `Server` headers at edge gateways**: Reduces automated reconnaissance without affecting HTTP semantics.
2. **Keep outbound service `User-Agent` values concise (`product/version`)**: Satisfies API operator identification requirements while avoiding internal stack leakage.
3. **Apply retention and access policies to HTTP access logs (RFC 9110 Section 17.8)**: Prevents long-lived `User-Agent` and request-metadata correlation risks.

## 6. References

- [IETF RFC 9110: HTTP Semantics (Sections 10.1.5, 10.2.4, 17.8)](https://datatracker.ietf.org/doc/html/rfc9110)
- [IETF Datatracker: RFC 9110 Document Overview](https://datatracker.ietf.org/doc/rfc9110/)
