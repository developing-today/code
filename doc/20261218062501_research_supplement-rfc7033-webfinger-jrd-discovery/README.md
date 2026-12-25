# RFC 7033 -- WebFinger Protocol and JSON Resource Descriptor (JRD)

- **Track / Cells**: Track C (`C442`, `C443`, `C444`)
- **Batch**: `21513-b334` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc7033/
- **Authors**: P. Jones, G. Salgueiro, M. Jones, and J. Smarr (Standards Track, September 2013)

## 1. Protocol Endpoint and Query Model

WebFinger discovers metadata about entities identified by URIs that are not directly dereferenceable as network locators (such as `acct:` or email URIs).

- **Transport**: A WebFinger request MUST be sent over HTTPS to the well-known endpoint `/.well-known/webfinger`.
- **Query parameters**:
  - `resource` (required): Percent-encoded target URI (for example, `acct%3Acarol%40example.com`).
  - `rel` (optional, repeatable): Filters returned link relation objects to specific link relation types (for example, OpenID Connect issuer discovery).

## 2. JSON Resource Descriptor (JRD) Structure

Responses return a JRD document (`application/jrd+json`). Clients MUST ignore unknown members rather than treating them as errors.

- `subject`: URI identifying the entity described by the JRD.
- `links`: Array of independent link relation objects, each containing `rel` and optional members:
  - `type`: Media type string (RFC 6838) of the target resource.
  - `href`: Target resource URI string.
  - `titles`: Map of BCP 47 language tags (or `"und"` for unknown/unspecified) to human-readable titles, with at most one entry per tag per link relation object.
- Subject-specific and link-specific `properties` maps use URI keys defined by the consuming application specification.

## 3. Security, Privacy, and Abuse Considerations (Section 9)

1. **Account enumeration**: Unauthenticated WebFinger endpoints can reveal whether a given `acct:` or email URI exists; servers may require authentication or apply rate limiting to limit harvesting.
2. **Information reliability**: WebFinger itself does not attest to the accuracy of user-supplied links or properties; clients must apply domain-appropriate trust checks before acting on returned endpoints.
