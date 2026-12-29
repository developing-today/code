# RFC 9745: The Deprecation HTTP Response Header Field

## Metadata

- **Specification**: IETF RFC 9745 (Proposed Standard, Internet Standards Track)
- **Publication Date**: March 2025
- **Authors**: S. Dalal, E. Wilde
- **Working Group / Area**: Building Blocks for HTTP APIs (HTTPAPI) / Web and Internet Transport (WIT)
- **Publication Stream**: IETF
- **DOI**: `10.17487/RFC9745`
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9745/
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9745 defines the `Deprecation` HTTP response header field and the `deprecation` link relation type so HTTP servers and API providers can signal at runtime that a resource (identified by a URI per RFC 9110 Section 3.1) will be or has been deprecated, and direct client developers to deprecation policies and migration guides.

Requirement keywords (`MUST`, `MUST NOT`, `SHOULD`, `MAY`) follow BCP 14 (RFC 2119, RFC 8174). Header syntax and date parsing follow Structured Field Values for HTTP (RFC 9651).

## 2. The `Deprecation` HTTP Response Header Field

### 2.1 Syntax (Section 2.1)

- `Deprecation` is an **Item** Structured Header Field whose value MUST be a **Date** as defined in Section 3.3.7 of RFC 9651 (an integer Unix timestamp prefixed by `@`).
- The timestamp conveys when deprecation takes effect:
  - **Future timestamp**: The resource will be deprecated at that date/time.
  - **Past timestamp**: The resource was deprecated at that date/time.
- Example (Friday, June 30, 2023 at 23:59:59 UTC):

```http
Deprecation: @1688169599
```

### 2.2 Scope (Section 2.2)

- By default, `Deprecation` applies solely to the resource identified with the HTTP response in which it appears (RFC 9110 Section 6.4.2).
- A resource provider MAY document an expanded scope (for instance, emitting `Deprecation` only on an API home document to cover the entire API). However, consumers unaware of such custom scoping rules will interpret the header strictly as single-resource scoped.
- Because `Deprecation` is an optional lifecycle hint, client applications should remain functional even in its absence.

## 3. The `deprecation` Link Relation Type (Section 3)

- Servers may pair `Deprecation` (or precede it before deprecation occurs) with an HTTP `Link` header field (RFC 8288) using `rel="deprecation"` pointing to deprecation policies, timelines, or migration documentation (human-readable or machine-readable):

```http
Deprecation: @1688169599
Link: <https://developer.example.com/deprecation>; rel="deprecation"; type="text/html"
```

- Exposing a `rel="deprecation"` link without a `Deprecation` header signals that the resource is not yet deprecated while making the provider's deprecation policy discoverable in advance.

## 4. Interaction with the `Sunset` Header Field (Section 4)

- To communicate when a deprecated resource is expected to become non-operational / unresponsive, servers can combine `Deprecation` with the `Sunset` HTTP response header field (RFC 8594):

```http
Deprecation: @1688169599
Sunset: Sun, 30 Jun 2024 23:59:59 UTC
```

- **Ordering Invariant**: The timestamp in `Sunset` MUST NOT be earlier than the timestamp in `Deprecation`. If a client detects an inverted pair (e.g., due to deployment misconfiguration), the client developer SHOULD consult the resource developer for clarification.
- **Format Note**: For historical reasons, `Sunset` (RFC 8594) uses an HTTP-date format rather than an RFC 9651 Structured Field Date (`@...`).

## 5. Resource Behavior (Section 5)

- Deprecation is purely informational and does not alter the functional semantics or behavior of the resource. Clients may continue invoking the resource in the same way after deprecation is signaled (though non-functional properties such as performance or latency may degrade over time).

## 6. IANA Considerations

| Registry                                           | Name          | Registration Details                                                                                              | Reference            |
| -------------------------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------- | -------------------- |
| HTTP Field Name Registry (RFC 9110 Section 16.3.1) | `Deprecation` | Status: `permanent`; Structured Type: `Item`                                                                      | RFC 9745 Section 6.1 |
| Link Relation Types (RFC 8288 Section 4.2)         | `deprecation` | Description: Refers to documentation (intended for human consumption) about the deprecation of the link's context | RFC 9745 Section 6.2 |

## 7. Security Considerations

- **Hint Semantics**: `Deprecation` is an advisory hint, not a guarantee.
- **Documentation Verification and Transport Security**: Client developers SHOULD verify the authenticity and accuracy of linked deprecation documentation. Unless served over HTTPS, `Link` header targets lack confidentiality and integrity guarantees (RFC 8288 Section 5).
- **Past vs. Future Dates**: Once the `Deprecation` date is in the past, client developers MUST no longer assume that resource behavior will remain unchanged. When the date is in the future, developers SHOULD plan migration to recommended replacement resources ahead of the effective date.

## 8. Conformance Checklist

- [ ] Format `Deprecation` strictly as an RFC 9651 Structured Field Item of type Date (`@<unix-seconds>`).
- [ ] Ensure any paired `Sunset` header timestamp is greater than or equal to the `Deprecation` timestamp.
- [ ] Serve `Link: <...>; rel="deprecation"` over HTTPS pointing to accurate deprecation policy and migration docs.
- [ ] Preserve existing functional resource behavior when adding the `Deprecation` header.
