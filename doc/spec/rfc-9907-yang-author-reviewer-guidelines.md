# RFC 9907 (BCP 216): Guidelines for Authors and Reviewers of Documents Containing YANG Data Models

- **Source:** [RFC 9907](https://www.rfc-editor.org/info/rfc9907/) (DOI: `10.17487/RFC9907`)
- **Status:** Best Current Practice (`BCP 216`, March 2026, NETMOD Working Group, OPS Area)
- **Authors:** A. Bierman, M. Boucadair (Ed.), Q. Wu
- **Relationships:** Obsoletes RFC 8407; updates RFC 8126 (Section 4.30.3 for IANA-maintained YANG modules)
- **Scope:** Authoritative authoring, validation, security, NMDA, and IANA maintenance guidelines for YANG 1.1 (RFC 7950) and YANG 1.0 (RFC 6020) data models in NETCONF (RFC 6241) and RESTCONF (RFC 8040).

## 1. Document Structure and Terminology (Sections 2-3)

- **Data Model vs. Module (Section 2.5):** Use "YANG data model" for the overall design (title, abstract, narrative); use "YANG module" when referencing a specific `*.yang` file, augmentation, or deviation. Avoid "YANG data module".
- **Required Sections:** Narrative overview (including classification as Service, Network, or Device Model per RFC 8309/8969), Definitions, Security Considerations, IANA Considerations, and Normative/Informative References.
- **Code Components (Section 3.2):** Normative modules MUST be wrapped in `<CODE BEGINS> file "<module>@<YYYY-MM-DD>.yang"` and `<CODE ENDS>`. Example modules (`example-*`) MUST NOT use `<CODE BEGINS>` and MUST NOT contain RFC 2119 normative keywords, though they MUST still be validated.
- **Tree Diagrams & Folding (Sections 3.4-3.5):** Include RFC 8340 tree diagrams (move diagrams >1 page to an appendix). Prefer built-in YANG line breaking (`+`) before RFC 8792 folding; keep lines within 69 chars (`pyang -f yang --keep-comments --yang-line-length 69`).
- **Validation & Extraction Tools (Sections 3.10-3.11):** Validate normative modules with `pyang --ietf`, XPath with `yanglint`, JSON examples (RFC 7951) with `yangson` or `yanglint`, and extraction with `rfcstrip` or `xym`. Use documentation-reserved values (RFC 5737, RFC 3849, RFC 9637, RFC 5398, RFC 2606, `example:` URIs).

## 2. Core YANG Usage Guidelines (Section 4)

- **Naming & Identifiers (Sections 4.1-4.3):** IETF normative modules MUST start with `ietf-`; IANA-maintained modules MUST start with `iana-`. Published module names and namespace URIs (`urn:ietf:params:xml:ns:yang:<module-name>`) MUST NOT be changed or reused. Identifiers MUST be 1-64 chars (lowercase letters, digits, dashes preferred); lists and leaf-lists SHOULD be singular inside plural containers.
- **Top-Level & Types (Sections 4.10-4.14):**
  - Top-level database data definitions MUST NOT be `mandatory true`.
  - Use `identityref` for distributed extensibility; `enumeration` for single-authority fixed sets.
  - Prefer `boolean` over `empty` for flags; order `union` member types from most restrictive to least restrictive; bound strings with `length` and single-quoted `pattern` statements.
  - Reuse standard types (e.g., RFC 9911 `ietf-yang-types` / `ietf-inet-types`).
  - `description` is MANDATORY on `anydata`, `anyxml`, `augment`, `choice`, `container`, `extension`, `feature`, `grouping`, `identity`, `leaf`, `leaf-list`, `list`, `notification`, `rpc`, and `typedef`.
  - In YANG 1.1, use `anydata` (never `anyxml`) for conceptual YANG subtrees; prefer `action` over `rpc` when scoped to a data node (enabling per-instance NACM control).
- **XPath & Constraints (Sections 4.5-4.6, 4.18-4.20):**
  - Use `derived-from-or-self()` with explicit module prefix for `identityref` comparisons.
  - Avoid `int64`/`uint64` in numeric XPath expressions exceeding 53-bit IEEE 754 double precision; avoid `position()`, `last()`, `id()`, `lang()`, `preceding`/`following` axes.
  - Prefer `if-feature` over `when` where static capability gating suffices; avoid redundant `case + when` wrappers; avoid overly strict constraints on operational state data (NMDA Section 5.3 of RFC 8342).
  - Never include `deviation` statements in published IETF modules.
- **NMDA Compliance (Section 4.23):** Combine configuration and operational state in unified subtrees (`config true` + `config false` counters); deprecate legacy `/foo-state` trees (`status deprecated` for at least 1 year before `obsolete`).
- **Tags & Abstract Structures (Sections 4.28-4.29):** Register design-time `module-tag` values in IANA `IETF YANG Module Tags` (RFC 8819). Prefer `structure` / `augment-structure` (RFC 8791) over `yang-data` (RFC 8040).

## 3. Security Considerations Template (Section 3.7)

Unless a module uses only RFC 8791 `structure` or YANG extensions (RFC 7952), specifications MUST follow the Section 3.7.1 template:

- Require secure transports (SSH RFC 4252, TLS RFC 8446, QUIC RFC 9000), mutual authentication, and NACM (RFC 8341, normative reference).
- Explicitly enumerate sensitive writable nodes (`config true`), sensitive readable nodes (`config false` and `config true`), and harmful RPCs/actions, or state that none exist.

## 4. IANA-Maintained YANG Modules (Sections 3.8, 4.30, 5)

- Every normative YANG module MUST be registered in both the IETF XML Registry (`ns`) and the `YANG Module Names` registry (explicitly declaring `Maintained by IANA? Y/N` per RFC 9890).
- When a protocol relies on an IANA registry, prefer an `iana-*` IANA-maintained YANG module over duplicating values in an `ietf-*` module.
- RFCs defining an initial IANA-maintained module MUST instruct IANA to: (1) direct new registrations to the authoritative registry rather than the module, (2) update the module whenever the registry changes, (3) map registry names to legal YANG identifiers (e.g., spelling out leading digits), (4) prepend dated `revision` statements citing `IANA_FOO_URL_With_REV` and triggering RFCs, and (5) omit unassigned, reserved, and experimental values unless explicitly overridden.
