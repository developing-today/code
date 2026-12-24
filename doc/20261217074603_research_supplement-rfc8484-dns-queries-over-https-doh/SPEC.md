# DoH Client Spec: Endpoint Pinning and DNS ID Normalization (RFC 8484)

Follow-up to issue #27191, beside the RFC 8484 research supplement in
this directory. This is the normative checklist for any DNS-over-HTTPS
client or server written in this repo. It changes no behaviour by
itself; new code is reviewed against it, and the one existing DoH
endpoint is audited against it below.

## 1. Configured-endpoint pinning

- R1. A DoH client resolves only through URIs present in its explicit
  configuration. It MUST NOT extend resolution to a URI learned from
  DNS data, an HTTP redirect, a response header, or page content.
  RFC 8484 Section 3: clients MUST NOT extend DNS resolution
  privileges to URIs not recognized as configured DoH servers.
- R2. The scheme is always `https`. A configured `http` URI is a
  configuration error, rejected at startup, never silently upgraded
  or used as a fallback.
- R3. Redirects from a configured endpoint are not followed to a
  different origin. A same-origin redirect may be followed only if
  the redirect target still matches the configured URI template;
  otherwise the exchange fails as a transport error (Section 3).
- R4. URI Templates (RFC 6570) are expanded exactly once, with the
  single `dns` variable. No other template variables are populated
  from query data, so a crafted qname cannot inject path or query
  parameters into the request URI.
- R5. Fallback between configured endpoints is allowed only within
  the configured set, in configured order or by measured latency.
  Exhausting the set is a resolution failure, not a licence to try
  an unconfigured resolver or to downgrade to plaintext DNS unless
  the operator configured that downgrade explicitly.

## 2. DNS message ID normalization

- R6. For cacheable GET requests the DNS message ID is fixed to 0
  before base64url encoding into the `dns` parameter. Semantically
  identical queries then produce byte-identical URIs, so HTTP caches
  can actually hit (RFC 8484 Sections 4 and 5.1). A random ID per
  query fragments the cache and leaks a per-query correlator.
- R7. For POST requests the ID is also normalized to 0 unless the
  client multiplexes several outstanding queries over one exchange
  and genuinely needs IDs to demultiplex; HTTP/2 stream IDs already
  do that job, so the exception needs a written justification.
- R8. Responses are matched to queries by the HTTP exchange, not by
  the DNS ID. A response whose ID differs from the (normalized) query
  ID is still validated on question section contents; an ID mismatch
  alone is not a spoofing signal over an authenticated HTTPS channel,
  and must not be treated as one.
- R9. The question section is validated before an answer is used:
  qname, qtype, and qclass in the response must match the query.
  Normalizing the ID removes one accidental check; this is the
  deliberate replacement.

## 3. HTTP errors vs DNS errors

- R10. The two error planes stay separate (RFC 8484 Section 4.2.1).
  A non-200 HTTP status is a transport/processing failure: no DNS
  answer exists, retry/fallback policy applies, and the failure is
  never surfaced to callers as NXDOMAIN or SERVFAIL.
- R11. A 200 response carrying `application/dns-message` is a DNS
  answer even when its rcode is an error (NXDOMAIN, REFUSED,
  SERVFAIL). It is returned as a DNS result, cached per DNS TTL and
  negative-caching rules, and not retried as a transport failure.
- R12. A 200 response with a different Content-Type, a truncated
  body, or an unparseable DNS message is a transport failure under
  R10, never a DNS answer.
- R13. Retry policy distinguishes the planes: transport failures may
  retry on another configured endpoint; DNS error rcodes do not
  trigger endpoint-hopping (that would turn REFUSED into a resolver
  shopping oracle).

## 4. Header-fingerprinting entropy

- R14. Requests carry the minimum header set: `Accept:
  application/dns-message` for GET, plus `Content-Type:
  application/dns-message` for POST. No cookies, no Authorization
  unless the configured endpoint requires it, no Referer, no
  client-hint or user-agent strings beyond what the HTTP stack
  sends by default for every request it makes.
- R15. Header set and ordering are constant across queries from one
  client build. Per-query variation (randomized casing, optional
  headers appearing only for some qtypes) is a fingerprinting and
  correlation channel and is prohibited.
- R16. Cache directives are deliberate: a client that wants HTTP
  caching sends cacheable GETs (R6) and honours response
  Cache-Control bounded by DNS TTLs; a client that does not want
  caching says so uniformly, not per query.

## 5. Audit: existing endpoint (2026-12-24)

`pkgs/pkarr-worker/src/index.ts` is a DoH *server* (POST /dns-query
and the RFC 8484 GET form), not a client, so R1-R9 bind its future
clients rather than it. Server-side conformance observed:

- Answers are `application/dns-message` with HTTP 200 and the DNS
  rcode in the body (REFUSED for out-of-zone names, NOERROR/NODATA
  for in-zone misses) -- the R10/R11 separation held correctly.
- Malformed messages and multi-question queries get HTTP 400, and
  bodies over 4096 bytes get 413: transport-plane failures, no
  fabricated DNS answer. Consistent with R12.
- Responses carry `Cache-Control: no-store`, so ID normalization
  (R6) buys nothing against this endpoint today; clients still
  normalize, because the rule is about the client's behaviour
  against any configured endpoint, not this one.
- It is lookup-only for its own origin and refuses other names,
  which is the server-side mirror of R1: no open-resolver surface.

No divergence requiring a code change was found. If a DoH client is
added to the repo, R1-R16 are its acceptance checklist and this
section gains a client audit entry.

Refs #27191
Refs #21513
Refs #18437
Refs #20785
