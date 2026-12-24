# Research Supplement: RFC 9163 (`Expect-CT` Extension for HTTP) -- CT Compliance & Failure Reporting

- **Batch**: `21513-b189` (`code-producer-seat`)
- **Track / Cells**: Track B (`B250`-`B252`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9163: Expect-CT Extension for HTTP](https://www.rfc-editor.org/info/rfc9163/), its working-group draft [draft-ietf-httpbis-expect-ct-08](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-expect-ct), and the [RFC Editor Certificate Transparency index](https://www.rfc-editor.org/subjects/certificate-transparency/), covering how HTTP servers opt into user-agent Certificate Transparency (CT) enforcement and failure reporting.

## 2. `Expect-CT` Header Syntax & Strict Parsing (`B250`)

- **Opt-in CT policy evaluation**: An Expect-CT Host returns the `Expect-CT` HTTP response header field over authenticated, non-anonymous TLS so user agents (UAs) evaluate connections for valid Signed Certificate Timestamps (SCTs) against their CT Policy.
- **Directive grammar constraints**:
  - Directive names are case-insensitive and order is insignificant, but no directive may appear more than once in a single header field.
  - UAs MUST ignore any malformed `Expect-CT` header field and MUST NOT attempt to repair syntax errors; missing or malformed headers MUST NOT modify existing Known Expect-CT Host metadata.
  - Unknown directives are ignored while recognized valid directives in an otherwise conformant header continue to be processed.

## 3. Secure-Transport Processing & `report-uri` Telemetry (`B251`)

- **Two-part processing model**: RFC 9163 separates requests over authenticated secure transport (TLS) from non-secure transports (plain TCP); `Expect-CT` metadata is established and evaluated strictly over secure transport.
- **Failure reporting via `report-uri`**: When a UA receives an `Expect-CT` header containing the optional `report-uri` directive over a connection that is **not** CT-qualified (and has not already reported for that connection), the UA SHOULD send a JSON report (`expect-ct-report` top-level key, including `port` and `effective-expiration-date`) to the configured `report-uri`, allowing operators to detect CT misconfigurations or misissued certificates before enabling hard enforcement.

## 4. Transition Mechanism, Usability, & Privacy (`B252`)

- **Temporary transition design**: RFC 9163 (published as an Experimental RFC in June 2022) was explicitly designed as a low-friction transition mechanism while browsers migrated toward universal mandatory Certificate Transparency for all publicly trusted TLS certificates.
- **Denial-of-service & privacy guidance**: Because enforcing CT on a Known Expect-CT Host blocks connections on policy failure, UAs are advised to explain the CT validation failure clearly in UI. Because cached Known Expect-CT Host state produces remotely detectable behavior, UAs should also let privacy-sensitive users inspect and clear stored Expect-CT host entries.

## 5. Actionable Engineering Takeaways

1. **Validate `Expect-CT` syntax strictly in test suites if still emitting it**: Duplicate directives or malformed parameters cause UAs to silently drop the entire header rather than partially applying it.
2. **Use `report-uri` telemetry before enforcing hard CT failures on private/internal PKIs**: Surfaces missing SCT stapling or proxy interception issues without causing sudden user-facing outages.
3. **Treat `Expect-CT` as a historical transition layer on the public web**: Modern public-web CAs and browsers enforce universal CT natively; focus operational effort on SCT delivery (TLS extension, OCSP stapling, or X.509 embedded SCTs) and CT log monitoring.

## 6. References

- [RFC 9163: Expect-CT Extension for HTTP -- RFC Editor](https://www.rfc-editor.org/info/rfc9163/)
- [IETF Datatracker: `draft-ietf-httpbis-expect-ct-08`](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-expect-ct)
- [RFC Editor: Certificate Transparency RFCs](https://www.rfc-editor.org/subjects/certificate-transparency/)
