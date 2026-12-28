# RFC 9517: A URN Namespace for the Data Documentation Initiative (DDI)

- **RFC:** [RFC 9517](https://www.rfc-editor.org/info/rfc9517/)
- **DOI:** `10.17487/RFC9517`
- **Status:** Informational (Independent Submission Stream)
- **Published:** January 2024
- **Author:** J. Wackerow
- **Scope:** Registers the formal URN Namespace Identifier (NID) `ddi` per RFC 8141 for metadata products maintained by the Data Documentation Initiative (DDI) Alliance.

## 1. Purpose and Metadata Ecosystem

The Data Documentation Initiative (DDI) Alliance develops open metadata standards for describing social, behavioral, economic, and health sciences research data across the research lifecycle. Registered DDI metadata products span multiple representations:

- **DDI-Codebook** (XML Schema)
- **DDI-Lifecycle** (XML Schema)
- **XKOS** (Extended Knowledge Organization System, OWL/RDF)
- **SDTL** (Structured Data Transformation Language, JSON Schema)
- **DDI-CDI** (Cross Domain Integration, UML model)

These standards align with Dublin Core, SDMX, ISO/IEC 11179, and ISO 19115. The `ddi` URN namespace provides globally unique, persistent, and resolvable identifiers for DDI-described resources such as datasets, variables, questions, controlled vocabularies, and metadata items.

## 2. Syntax and Namespace-Specific String (NSS)

A `ddi` URN follows RFC 8141 with a three-part Namespace-Specific String (NSS) aligned with the ISO/IEC 11179-6 International Registration Data Identifier (IRDI):

```abnf
ddi-urn             = "urn:ddi:" agency-identifier ":"
                      resource-identifier ":" version-identifier

agency-identifier   = top-level-domain "." ddi-authority-id
                      *( "." ddi-sub-authority-id )

resource-identifier = restricted-string *( "/" restricted-string )
version-identifier  = restricted-string *( "/" restricted-string )
restricted-string   = 1*( unreserved / sub-delims / "@" )
```

### Component Constraints

| Component             | Case Sensitivity            | Constraints                                                                                                                                  |
| --------------------- | --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `urn:ddi:` prefix     | Case-insensitive            | Fixed URN scheme and registered NID                                                                                                          |
| `agency-identifier`   | Case-insensitive (RFC 4343) | Reversed DNS domain labels; max 255 octets total, max 63 octets per label (RFC 2181 / RFC 1035); TLD is an ISO 3166 alpha-2 code or IANA TLD |
| `resource-identifier` | Case-sensitive              | Slash-separated `restricted-string` tokens (`unreserved`, `sub-delims`, `@` per RFC 3986); no percent-encoding                               |
| `version-identifier`  | Case-sensitive              | Slash-separated `restricted-string` tokens; no percent-encoding                                                                              |

### Lexical Equivalence

Two `ddi` URNs are lexically equivalent if and only if:

1. The `urn:ddi:<agency-identifier>:` prefix matches case-insensitively.
2. The remaining `<resource-identifier>:<version-identifier>` suffix matches byte-for-byte (case-sensitively).

### Examples

- `urn:ddi:us.ddia1:R-V1:1`
- `urn:ddi:us.ddia1:PISA-QS.QI-2:1`
- `urn:ddi:int.ddi.cv:AggregationMethod:1.0`

## 3. Resolution Architecture (DDDS and U-NAPTR)

Resolution of `ddi` URNs uses the Dynamic Delegation Discovery System (DDDS, RFC 3401 / RFC 3402 / RFC 3403) and URI-Enabled NAPTR (U-NAPTR, RFC 4848) rooted at `ddi.urn.arpa`:

1. **First Well Known Rule (FWKR):** Extract `<agency-identifier>`, normalize to lowercase, reverse the dot-separated DNS labels, and append `.ddi.urn.arpa`.
2. **NAPTR Query:** Query DNS NAPTR records for the resulting domain.
   - Flag `"u"` indicates a terminal rule yielding a target URI directly.
   - Flag `"s"` indicates an SRV lookup (RFC 2782 / RFC 3958) for service discovery.
3. **Service Identifiers (per RFC 2483):**
   - `I2R`: Identifier to Resource (repository retrieval).
   - `I2C`: Identifier to Characteristics (registry metadata lookup).
   - `I2L` / `I2Ls`: Identifier to Location(s) (URN resolution to one or more URLs).

## 4. IANA Considerations

- Updated the `ddi` entry in the IANA **Formal URN Namespaces** registry to reference RFC 9517.
- Registered the NAPTR delegation record in `urn.arpa`:

```text
ddi IN NAPTR 100 10 "" "" "" registry.ddialliance.org.
```

## 5. Security Considerations

- **Agency Governance:** Identifier uniqueness and authority assignment rely on DDI Alliance agency vetting and registration policies.
- **DNS Resolution Security:** Because resolution depends on DNS NAPTR lookups under `ddi.urn.arpa`, deployments inherit DNS threat considerations (RFC 3833) and U-NAPTR security guidance (RFC 4848). Implementations SHOULD protect lookups using DNSSEC validation and encrypted transports such as DNS over HTTPS (DoH, RFC 8484) where confidentiality and integrity of resolution responses are required.
