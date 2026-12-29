# RFC 9873: Additional Email Address Extension for the Extensible Provisioning Protocol (EPP)

- **RFC:** 9873
- **Title:** Additional Email Address Extension for the Extensible Provisioning Protocol (EPP)
- **Category:** Proposed Standard (IETF Stream, REGEXT Working Group / OPS Area)
- **Published:** October 2025
- **Authors:** D. Belyavsky, J. Gould, S. Hollenbeck
- **DOI:** `10.17487/RFC9873`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9873/>
- **XML Namespace URI:** `urn:ietf:params:xml:ns:epp:addlEmail-1.0`
- **XML Schema URI:** `urn:ietf:params:xml:schema:epp:addlEmail-1.0`
- **Related Standards:** RFC 5730 (EPP Core), RFC 5733 (EPP Contact Mapping), RFC 5321, RFC 5322, RFC 5890 (IDNA2008), RFC 6530/6531/6532 (SMTPUTF8), RFC 7451 (EPP Extension Registry), STD 95 (RDAP)

## 1. Purpose and Scope

The base EPP contact object mapping (RFC 5733) normatively references RFC 5322 for `<contact:email>`, which supports only ASCII email addresses. RFC 9873 defines an EPP command-response extension allowing a second email address to be associated with an EPP contact object. That additional address may be either:

- An internationalized SMTPUTF8 email address (RFC 6530 / RFC 6531), allowing the base ASCII `<contact:email>` to serve as a delivery fallback; or
- An alternate ASCII-only email address for delivery resilience.

This extension does **not** modify any other EPP extension containing email addresses. Users should account for message forwarding between the two addresses (a reply to an ASCII address may originate from an SMTPUTF8 address, or vice versa).

## 2. Email Address Syntax and Validation (Section 2)

- SMTPUTF8 addresses **MUST** be validated according to Section 3.3 of RFC 6531, which extends RFC 5321 `Mailbox`, `Local-part`, and `Domain` ABNF rules to allow `UTF8-non-ascii` (Section 3.1 of RFC 6532) in the local-part and U-labels (Section 2.3.2.1 of RFC 5890) in the domain-part.
- XML is case-sensitive. Implementations **MUST NOT** depend on the conventional prefix `addlEmail` and **MUST** use a namespace-aware XML parser and serializer for `urn:ietf:params:xml:ns:epp:addlEmail-1.0`.

## 3. Extension Element Model (Section 3)

The `<addlEmail:addlEmail>` wrapper contains a single child element:

- **`<addlEmail:email>`:** Holds the second ASCII or SMTPUTF8 email address.
  - An empty element (`<addlEmail:email/>`) unsets the additional email address in `<update>` commands and signals that no additional email address is set in `<info>` responses.
  - **Optional `primary` attribute** (`xs:boolean`, default `false`): Indicates whether the extension email address should be treated as the primary contact email address. The `primary` attribute **MUST NOT** be present when `<addlEmail:email/>` is empty.
- **Disclosure Inheritance:** The `<contact:disclose><contact:email/>` `flag` attribute (Section 2.9 of RFC 5733) **MUST** also be applied to all additional email addresses added by a contact extension.
- **Association Rule:** The extension email address is associated only with the base `<contact:email>` address. Any future extension supporting further addresses must explicitly define their association semantics.

## 4. Session Negotiation and Obligations (Section 4)

### 4.1 Signaling Support (Section 4.1)

- Server advertises `urn:ietf:params:xml:ns:epp:addlEmail-1.0` inside `<svcExtension><extURI>` of the EPP `<greeting>` (Section 2.4 of RFC 5730).
- Client signals support by including `urn:ietf:params:xml:ns:epp:addlEmail-1.0` inside `<svcExtension><extURI>` of the EPP `<login>` command.

### 4.2 Negotiated Session Requirements (Section 4.2.1)

When both sides negotiate the extension:

- **Server MUST:**
  1. Accept SMTPUTF8-compliant addresses for extended contact objects in the session.
  2. Validate email addresses using Section 2 SMTPUTF8 rules.
  3. Store email properties supporting internationalized characters.
  4. Return SMTPUTF8-compliant addresses in EPP responses.
  5. Support the SMTPUTF8 SMTP extension (RFC 6531) when sending or receiving mail.
- **Client MUST:**
  1. Provide SMTPUTF8-compliant addresses for extended contact objects.
  2. Accept SMTPUTF8-compliant addresses in EPP responses.
  3. Support RFC 6531 when sending or receiving mail.

### 4.3 Unnegotiated Session Prohibition (Section 4.2.2)

- Neither client nor server **MUST** provide or return an extended contact object with this extension if support was not successfully negotiated at session start.

## 5. EPP Command Mapping (Section 5)

| EPP Command              | Request Extension       | Response Extension      | Notes                                                                                                                                    |
| ------------------------ | ----------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `<check>`                | None                    | None                    | Unchanged from RFC 5730/5733                                                                                                             |
| `<info>`                 | None                    | `<addlEmail:addlEmail>` | Returned alongside `<resData>`; `<addlEmail:email/>` when unset                                                                          |
| `<transfer>` (query)     | None                    | None                    | Unchanged                                                                                                                                |
| `<create>`               | `<addlEmail:addlEmail>` | None                    | Client includes `<addlEmail:email>` (with optional `primary="true"`) to set alternate email                                              |
| `<delete>`               | None                    | None                    | Unchanged                                                                                                                                |
| `<renew>`                | None                    | None                    | Unchanged                                                                                                                                |
| `<transfer>` (transform) | None                    | None                    | Unchanged                                                                                                                                |
| `<update>`               | `<addlEmail:addlEmail>` | None                    | Sets or unsets (`<addlEmail:email/>`) alternate email; server **MUST** return EPP error code `2201` if alternate email cannot be applied |

## 6. Formal XML Schema Summary (Section 6)

- Target namespace: `urn:ietf:params:xml:ns:epp:addlEmail-1.0` (`elementFormDefault="qualified"`).
- Root element: `addlEmail` of complexType `addlEmailType`.
- `addlEmailType`: `<sequence>` containing required single `email` element of type `addlEmail:emailType`.
- `emailType`: `<simpleContent>` extending `xs:token` with optional `<attribute name="primary" type="boolean" default="false"/>`.

## 7. IANA Registrations (Section 7)

- **IETF XML Registry (RFC 3688):**
  - Namespace URI: `urn:ietf:params:xml:ns:epp:addlEmail-1.0` (Registrant: IESG)
  - Schema URI: `urn:ietf:params:xml:schema:epp:addlEmail-1.0` (Registrant: IESG)
- **EPP Extension Registry (RFC 7451):**
  - Name: `Additional Email Address Extension for the Extensible Provisioning Protocol (EPP)`
  - Document Status: Standards Track, Reference: RFC 9873, TLDs: Any, Status: Active.

## 8. Security and Privacy Considerations (Sections 8-9)

- **Unconstrained Unicode Mitigation:** Because EPP contact emails are surfaced in RDAP and copy-pasted during domain transfers, deployments **SHOULD** restrict SMTPUTF8 addresses against unconstrained Unicode threats (RFC 6530 Sections 10.1 and 13).
  - Domain-part **SHOULD** conform to IDNA2008 (RFC 5895) and registries **SHOULD** verify domain syntax and code points against the IANA IDNA Tables registry (`https://www.iana.org/assignments/idna-tables`) to reduce U-label homograph hijacking risks.
  - Local-part **SHOULD** restrict code points (for example, disallowing characters outside Unicode Standard Annex #31).
- **Normalization and Storage Testing:** Local-parts are not normalized during MX lookup; implementers should test database storage of tricky sequences such as `U+0061 U+0300 U+00E0` (RFC 5198 Section 3).
- **Privacy (Section 9):** `<addlEmail:email>` values carry the same personal-data protection obligations as `<contact:email>`, including when published via RDAP (STD 95).
