# Research Supplement: RFC 8552 (BCP 222) -- Scoped Interpretation of DNS Resource Records via Underscored Attribute Leaves

- **Batch**: `21513-b541` (`code-producer-seat`)
- **Track / Cells**: Track E (`E718-E720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8552 (BCP 222), _Scoped Interpretation of DNS Resource Records through "Underscored" Naming of Attribute Leaves_ (D. Crocker, March 2019): <https://www.rfc-editor.org/info/rfc8552/>
  - Companion specification RFC 8553, _DNS Attrleaf Changes_: <https://www.rfc-editor.org/info/rfc8553/>

## 1. Architectural Purpose: Underscore-Based Scoping

DNS hostnames governed by RFC 952 / RFC 1123 forbid leading underscores (`_`) in host labels. Over time, protocols leveraged this syntactic separation to attach service- or protocol-specific metadata (such as `_dmarc`, `_domainkey`, `_tcp`, `_udp`, `_tls`, `_openpgpkey`, `_smimecert`, `_ta-*`) as leaf or branch nodes without colliding with hostnames or overloading apex `TXT` RRSets.

RFC 8552 (BCP 222) formalizes this **AttrLeaf** pattern and establishes the IANA **"Underscored and Globally Scoped DNS Node Names"** registry so protocol designers do not collide on globally scoped `_<name>` labels.

## 2. Global Underscored Node Names and Registry Rules

- **Definition of global underscored node name**: In a DNS domain name, the **rightmost** (highest-level / closest-to-root) label beginning with `_` is the globally scoped underscored node name; any underscored labels to its left are scoped within the specification owning that rightmost underscored node.
- **Per-(RR Type, `_NODE NAME`) registration**: Every `(RR Type, _NODE NAME)` pair requires its own entry in the IANA registry, sorted by RR Type then `_NODE NAME`, with a stable specification reference controlled by the authoring organization.
- **Scaling benefit**: Placing protocol-specific `TXT` or structured RRs under a dedicated `_<label>` keeps apex `TXT` responses small, avoiding unnecessary UDP fragmentation, TCP fallback, and cache pollution when clients query unrelated records.

## 3. Special Reservations and Wildcard Interactions

- **`_example`**: Reserved across all RR types (`*`) exclusively for documentation and examples (Section 4.1.4).
- **`_ta-*` (`NULL` RR Type)**: Reserved for RFC 8145 DNSSEC trust-anchor signaling; the `*` denotes a label prefix pattern rather than a DNS wildcard synthesis rule (Section 4.1.3).
- **Wildcard caveat**: DNS wildcards (`*.example.com`) do **not** match across intermediate empty non-terminals cleanly when underscored subtrees exist, and deploying a wildcard under a domain can unintentionally synthesize answers for nonexistent `_<attr>` leaves unless explicitly guarded.

## 4. Operational Guidance for DNS Operators and Spec Authors

1. Never place new application verification or policy `TXT` records at the zone apex when an underscored attribute leaf (`_<protocol>.example.com`) can isolate the RRSet.
2. Check the IANA _Underscored and Globally Scoped DNS Node Names_ registry before inventing a new `_<name>` prefix to avoid cross-protocol collisions.
3. Audit wildcard records (`*`) in zones hosting `_dmarc`, `_dkim`, `_acme-challenge`, or `_openpgpkey` leaves to verify negative responses (`NXDOMAIN` / `NODATA`) behave as expected.

## 5. Primary References

- D. Crocker, _Scoped Interpretation of DNS Resource Records through "Underscored" Naming of Attribute Leaves_, BCP 222, RFC 8552, March 2019: <https://www.rfc-editor.org/info/rfc8552/>
