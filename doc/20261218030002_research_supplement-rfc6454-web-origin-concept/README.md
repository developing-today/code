# Research Supplement: RFC 6454 -- The Web Origin Concept

- **Track / Cells**: Track C (`C433`-`C435`)
- **Batch**: `21513-b327`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 6454 -- The Web Origin Concept (A. Barth, December 2011)](https://www.rfc-editor.org/info/rfc6454/)

## 1. The `(scheme, host, port)` Triple

RFC 6454 formalizes the **same-origin security boundary** used by web user agents to isolate untrusted web content and control cross-origin resource access.

An origin derived from a hierarchical URI (such as `http` or `https`) is represented as a **scheme/host/port triple**:

- **Scheme**: Lowercased URI scheme (e.g., `https`).
- **Host**: Canonicalized host identifier (lowercased ASCII / IDNA-processed domain or IP literal).
- **Port**: Explicit port number, or the default port for the scheme (e.g., `80` for `http`, `443` for `https`).

Two URIs are **same-origin** if and only if their scheme, host, and port components match exactly. Any difference in scheme (`http` vs. `https`), subdomain (`a.example.com` vs. `b.example.com`), or port (`:443` vs. `:8443`) makes two URIs cross-origin.

## 2. Opaque Origins and `null` Serialization

Not every URI maps to a shared `(scheme, host, port)` triple (for example, `data:` URIs, sandboxed contexts, or cross-origin redirects). Such contexts receive a globally unique opaque origin that is **not** same-origin with any other origin, and serializes as the literal token **`null`** in the HTTP `Origin` header field.

## 3. The `Origin` HTTP Request Header

RFC 6454 defines the `Origin` request header so user agents can inform servers which origin initiated a request (such as cross-origin XHR/Fetch or state-changing requests):

- Contains the ASCII serialization of the initiating origin (e.g., `Origin: https://app.example.com`) or `Origin: null` when redirected across origins or initiated from an opaque origin.
- RFC 6454 defines the syntax and semantics of the `Origin` header while leaving response-side access control policies (such as CORS) to companion specifications.

## 4. Security Takeaways for Web Services

1. **Never Trust `Origin: null` as Privileged**: Allowing `Origin: null` in cross-origin allowlists opens endpoints to sandboxed iframes and cross-origin redirect chains.
2. **Exact Triple Matching**: Validate the full `(scheme, host, port)` triple rather than prefix/suffix string checks on the `Origin` header (which can be bypassed by domains like `example.com.attacker.test`).
3. **Normalize Default Ports**: Ensure origin comparators treat `https://example.com` and `https://example.com:443` consistently as the same origin.
