# Research Supplement: RFC 8553 (BCP 222) -- DNS Attrleaf Changes: Fixing Specifications That Use Underscored Node Names

- **Batch**: `21513-b543` (`code-producer-seat`)
- **Track / Cells**: Track E (`E721-E723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8553 (BCP 222), _DNS Attrleaf Changes: Fixing Specifications That Use Underscored Node Names_ (D. Crocker, March 2019): <https://www.rfc-editor.org/info/rfc8553/>
  - IETF BCP 222 Subseries Index (RFC 8552 and RFC 8553): <https://www.rfc-editor.org/info/bcp222/>

## 1. Relationship to RFC 8552 and BCP 222

Together with RFC 8552, RFC 8553 forms **BCP 222**. While RFC 8552 defined the architectural model for underscored attribute-leaf DNS names and established the IANA _"Underscored and Globally Scoped DNS Node Names"_ registry, RFC 8553 updates existing IETF template specifications that had previously created underscored node names in an uncoordinated fashion drawing from the same namespace.

## 2. Underscored RRset Patterns Audited (Section 2)

RFC 8553 reviews how underscored leaf labels are attached to three major RRset families:

1. **`TXT` RRset (Section 2.1)**: Service-specific metadata records hung below underscored labels (such as `_dmarc` or `_domainkey`) to scope interpretation without colliding with hostnames.
2. **`SRV` RRset (Section 2.2)**: Two-label underscored prefixes `_Service._Proto.Name` (where `_TCP` and `_UDP` are the most common case-insensitive protocol labels).
3. **`URI` RRset (Section 2.3)**: Underscored service/parameter prefixes ordered from most specific to least specific (reversing Enumservice sequences from RFC 6117 or service/transport pairs) so delegation across DNS zones remains possible.

## 3. Normative Specification Updates (Section 3)

RFC 8553 provides explicit boilerplate and normative patches for three specification classes:

- **SRV Specifications (Section 3.1)**: Supplies a reusable IANA Considerations registration template and specifies that the SRV RRset's global (closest-to-root) protocol underscored node name (`_Proto`) SHOULD be registered in the IANA _"Underscored and Globally Scoped DNS Node Names"_ registry defined by RFC 8552.
- **URI Specifications (Section 3.2, updating RFC 7553)**: Adds a normative reference to RFC 8552 and clarifies owner-name construction for `URI` queries -- for example, `("_C._B._A.example.com", "URI")` for reversed Enumservice parameters or `("_A._B.example.com", "URI")` for Service Name `A` and Transport Protocol `B` -- noting that leading underscores prevent collisions with natural DNS labels while reversed ordering enables zone delegation.
- **DNSSEC Signaling Specifications (Section 3.3)**: Aligns underscored DNSSEC trust-anchor/signaling owner names with the RFC 8552 registry model.

## 4. Operational and Registry Notes

RFC 8553 introduces no new IANA registries of its own (all registrations target the RFC 8552 registry) and raises no new security considerations beyond those of the underlying DNS specifications.
