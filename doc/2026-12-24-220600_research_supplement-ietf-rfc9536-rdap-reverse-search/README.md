# Research Supplement: IETF RFC 9536 - Registration Data Access Protocol (RDAP) Reverse Search

- **Primary Source**: M. Loffredo and M. Martinelli, "Registration Data Access Protocol (RDAP) Reverse Search", IETF RFC 9536, Proposed Standard, DOI 10.17487/RFC9536, April 2024 (<https://www.rfc-editor.org/info/rfc9536/>).
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Batch `21513-b650`, Track D `D859-D861`).

## Summary

IETF RFC 9536 specifies an RDAP extension (`reverse_search`) that enables RDAP servers to provide reverse search queries based on the relationship between a searchable resource type and a related resource type, with the domain-to-entity relationship defined as the primary concrete case.

## Core Mechanism and Query Model

1. **Reverse Search Triple**: A reverse search is defined by the tuple `<searchable resource type, related resource type, property>` paired with a mapping to the corresponding RDAP object member using a JSONPath expression (RFC 9535).
2. **Related Resource Type Scope**: Although the model accommodates multiple related resource types, RFC 9536 defines concrete reverse searches only for `related-resource-type` equal to `"entity"`; reverse searches for other RFC 9082 resource types or extensions may be defined by future specifications.
3. **Predicate Evaluation**: To evaluate whether a candidate object matches a predicate, the server applies its reverse search property mapping to produce a list of values (each of which MUST be a JSON number or string) and tests whether the search pattern matches one or more values.
4. **IANA Registration Requirement**: Servers MUST NOT provide or implement reverse searches or reverse search mappings that are not registered with IANA. The registered extension identifier `reverse_search` applies to both URI path segments and response extensions.
5. **Policy Enforcement**: Servers MAY restrict how predicates are combined into valid search conditions and return HTTP `400 (Bad Request)` for disallowed or problematic queries.

## Privacy and Security Considerations

RFC 9536 highlights three primary privacy threats cataloged in RFC 6973 when exposing reverse search in RDAP:

- **Correlation**: Linking otherwise distinct registration records across shared entity attributes.
- **Disclosure**: Exposing registrant or contact associations beyond direct lookup expectations.
- **Misuse of data**: Automated harvesting or unauthorized profiling of registration relationships.

To mitigate these risks, servers can scope query results via implicit predicates (for example, restricting results to a specific registrar) or gate access to authorized roles such as dispute resolution providers.

## Architectural Relevance

For registry, directory, and federated lookup designs in `developing-today/code`, RFC 9536 illustrates a disciplined pattern for adding inverse-index queries to a REST/JSON protocol: declare an explicit extension identifier, bind searchable fields through registered JSONPath mappings, enforce strict scalar matching rules, and apply policy-driven implicit predicates to bound correlation and disclosure risks.
