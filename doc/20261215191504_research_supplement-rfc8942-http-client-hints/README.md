# Research Supplement: RFC 8942 HTTP Client Hints

- **Batch**: `21513-b219` (`code-producer-seat`)
- **Track / Tasks**: Track E (`E289`, `E290`, `E291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8942, _HTTP Client Hints_, Experimental, February 2021: https://www.rfc-editor.org/info/rfc8942/

## 1. Opt-In Proactive Negotiation and `Accept-CH` Syntax (E289)

RFC 8942 defines HTTP Client Hints -- request header fields used by HTTP user agents to share device, viewport, or client capability metadata for proactive content negotiation -- together with the `Accept-CH` response header field that servers use to opt in.

`Accept-CH` is an RFC 8941 Structured Field **List** (`sf-list`) whose members are Structured Field **Tokens**:

```http
Accept-CH: Sec-CH-Example, Sec-CH-Example-2
```

Servers wishing to receive Client Hints SHOULD emit `Accept-CH` as early as possible (such as on the initial top-level navigation response). A subsequent `Accept-CH` response header from the same origin overrides any previously persisted opt-in list for that origin.

## 2. Secure Transport and Origin-Scoping Guarantees (E290)

To limit passive fingerprinting and prevent cleartext leakage, RFC 8942 imposes strict transport and scope rules on persisted `Accept-CH` preferences:

| Constraint                | Requirement in RFC 8942 Section 3.1                                                                                                                                                                                                                  |
| :------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Secure transport          | An `Accept-CH` opt-in MUST be ignored if delivered over non-secure transport (any scheme other than `https`).                                                                                                                                        |
| Origin binding            | Persisted preferences are bound strictly to the exact origin (for example, `https://site.example`), lasting for the user-agent-defined session.                                                                                                      |
| Same-origin subresources  | Applied to subsequent navigations and same-origin resource requests initiated by that origin (for example, `https://site.example/image.jpg`).                                                                                                        |
| Subdomains & cross-origin | NOT automatically sent to sibling/subdomains (`https://foobar.site.example/`), cross-origin subresources (`https://thirdparty.example/resource.js`), or requests to `https://site.example` initiated from another origin (`https://other.example/`). |

## 3. Caching (`Vary`) and Privacy Considerations (E291)

- **Mandatory `Vary` headers for cacheable responses**: Whenever a server selects a cacheable representation based on one or more Client Hints, it must include those hint field names in the `Vary` response header so shared and private caches partition cache keys correctly:

```http
Vary: Sec-CH-Example, Sec-CH-Example-2
```

- **Registry and programmatic filtering**: Specifications defining Client Hint request headers register them in IANA's Permanent Message Header Field Names registry; consistent naming conventions (such as the `Sec-CH-` prefix) allow privacy filters and proxies to identify and strip unrecognized hints programmatically.

## 4. Implementation Checklist for Spec-Gen Tooling

- Parse `Accept-CH` as an RFC 8941 Structured Field List of Tokens and ignore it completely on non-HTTPS origins.
- Scope persisted `Accept-CH` state strictly by exact origin tuple (scheme, host, port) without leaking hints to subdomains or third-party subresources.
- Emit matching `Vary` entries for every Client Hint header inspected during response selection on cacheable endpoints.
