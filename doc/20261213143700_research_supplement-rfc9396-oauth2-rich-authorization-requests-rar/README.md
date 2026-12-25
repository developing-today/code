# Research Supplement: RFC 9396 -- OAuth 2.0 Rich Authorization Requests (RAR)

- **Batch**: `21513-b114` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E148`-`E150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes fine-grained, structured OAuth 2.0 authorization requests defined in [RFC 9396: OAuth 2.0 Rich Authorization Requests](https://www.rfc-editor.org/rfc/rfc9396), focusing on the `authorization_details` parameter, token/resource server propagation, and front-channel tampering defenses.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `authorization_details` Structure & Common Fields

- **JSON Array of Typed Objects**: Unlike coarse-grained flat `scope` strings, `authorization_details` carries a JSON array of objects, each describing fine-grained authorization requirements for a specific resource type.
- **Required `type` Field**: Every object MUST contain a string `type` field unique within the Authorization Server (AS) context that defines the schema of allowable members; multiple objects of the same `type` MAY appear in one array.
- **Reusable Common Fields**: RFC 9396 defines optional common building-block fields (`locations`, `actions`, `datatypes`, `identifier`, `privileges`) alongside API-specific fields (e.g., payment initiation amount, currency, and creditor).
- **Metadata Discovery**: Authorization servers publish supported types via `authorization_details_types_supported`; clients MAY register expected types via `authorization_details_types`.

### 2.2 Consent Enrichment, Token Propagation & Security

- **Consent & Downscoping**: During user consent, the AS MAY enrich or narrow requested `authorization_details` (such as binding a selected account or expiration). At the token endpoint, clients MAY request a subset of previously granted `authorization_details` for an access token.
- **Resource Server (RS) Enforcement**: The AS MUST convey the approved `authorization_details` to the Resource Server (for example, as a JWT claim or via token introspection) so the RS enforces exact transaction-level constraints.
- **Integrity Against Front-Channel Tampering (Section 12)**: Because authorization requests traverse the user agent, clients MUST protect `authorization_details` against modification or swapping when integrity matters -- using signed Request Objects ([RFC 9101](https://www.rfc-editor.org/rfc/rfc9396)) or Pushed Authorization Requests (PAR, RFC 9126). String comparisons follow RFC 8259 with no extra normalization.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                   | Guardrail                                                                                                          |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| User-agent tampering with transaction amount or target | Passing `authorization_details` in an unsigned front-channel query string                    | Pair RFC 9396 with PAR (RFC 9126) or signed JAR Request Objects (RFC 9101) for integrity protection                |
| Resource Server ignores fine-grained constraints       | Treating RAR as consent-UI-only metadata while enforcing only coarse `scope` values          | Embed granted `authorization_details` in access tokens / introspection responses and enforce every field at the RS |
| HTTP header limit rejections on large RAR tokens       | Embedding verbose multi-object `authorization_details` arrays directly in Bearer JWT headers | Cap object verbosity, use opaque tokens + introspection for large payloads, or tune proxy header limits            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9396: OAuth 2.0 Rich Authorization Requests -- RFC Editor](https://www.rfc-editor.org/rfc/rfc9396)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | User-agent tampering with transaction amount or target | Passing `authorization_details` in an unsigned front-channel query string | Pair RFC 9396 with PAR (RFC 9126) or signed JAR Request Objects (RFC 9101) for integrity protection |
  | Resource Server ignores fine-grained constraints | Treating RAR as consent-UI-only metadata while enforcing only coarse `scope` values | Embed granted `authorization_details` in access tokens / introspection responses and enforce every field at the RS |
  | HTTP header limit rejections on large RAR tokens | Embedding verbose multi-object `authorization_details` arrays directly in Bearer JWT headers | Cap object verbosity, use opaque tokens + introspection for large payloads, or tune proxy header limits |
