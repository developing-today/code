# RFC 7725 HTTP `451 Unavailable For Legal Reasons`: Blocking-Entity Attribution, Caching Defaults, and Transparency Limits

- **Batch**: `21513-b210` (Track E, items `E277`-`E279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [IETF RFC 7725 -- An HTTP Status Code to Report Legal Obstacles](https://httpwg.org/specs/rfc7725.html)

## 1. Semantics and Intermediary Origination (`E277`)

RFC 7725 (Proposed Standard, February 2016) defines `451 Unavailable For Legal Reasons` to signal that access to a resource is denied as a consequence of a legal demand (such as a court order, regulatory mandate, or copyright takedown).

- **Origin or intermediary**: The server emitting `451` need not be the origin server; an ISP, CDN, DNS/proxy intermediary, or hosting platform may generate the response.
- **Human-readable explanation**: RFC 7725 recommends including an explanation in the response representation describing the legal demand, the class of resources affected, and the authority or policy involved.

## 2. `Link` Header with `rel="blocked-by"` (`E278`)

RFC 7725 registers the `blocked-by` link relation type for use in the `Link` response header:

- **Implementing entity vs. mandating authority**: `rel="blocked-by"` is explicitly defined to identify the **entity implementing the block** (for example, the ISP, hosting provider, or cache operator), **not** the government, court, or legal authority that mandated the block. Administrative or legal-authority details belong in the human-readable response body.
- **Common implementation pitfall**: Crawls of real-world `451` deployments frequently find implementations mistakenly placing the mandating legal authority in `rel="blocked-by"` instead of the implementing operator.

## 3. Default Cacheability and Security Considerations (`E279`)

- **Cacheable by default**: Unlike `428 Precondition Required`, a `451` response is **cacheable by default** unless overridden by the request method definition or explicit `Cache-Control` directives -- allowing caches to absorb repeated requests for long-lived legal takedowns.
- **No guarantee of transparency**: Per RFC 7725 Section 5, clients cannot rely on servers emitting `451`; legal authorities may prohibit disclosure of a restriction, causing operators to return generic errors (`403`, `404`, or connection resets) instead.

## 4. Implementation Audit Checklist

- Populate `Link: <operator-uri>; rel="blocked-by"` with the URI of the blocking operator, placing legal-order citations in the response body.
- Set explicit `Cache-Control` directives (for example, `Cache-Control: private` or short `max-age`) when legal blocks are geo-specific or subject to rapid reversal.
