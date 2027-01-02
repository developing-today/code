# RFC 9774: Deprecation of AS_SET and AS_CONFED_SET in BGP

- **Batch**: `21513-b691` (Track I, cells `I913-I915`)
- **Primary Source**: [RFC 9774](https://www.rfc-editor.org/info/rfc9774/) -- _Deprecation of AS_SET and AS_CONFED_SET in BGP_, W. Kumari, K. Sriram, L. Hannachi, J. Haas, IDR WG, Standards Track (Proposed Standard), May 2025.
- **Updates / Obsoletes**: Updates RFC 4271 (Type 1 `AS_SET`), updates RFC 5065 (Type 4 `AS_CONFED_SET`), obsoletes RFC 6472 (BCP 172).
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Core Protocol Prohibition (Sections 1 & 3)

RFC 9774 elevates BCP 172 (RFC 6472) from an operational recommendation to a BGP standards-track requirement. Unordered `AS_SET` and `AS_CONFED_SET` segments blur route-origin semantics and break origin validation in RPKI-based routing security.

Unless explicitly configured otherwise by a network operator (e.g., during a transition phase), BGP speakers:

1. **MUST NOT** advertise BGP `UPDATE` messages containing `AS_SET` (Type 1) or `AS_CONFED_SET` (Type 4) path segments.
2. **MUST** apply **treat-as-withdraw** error handling per RFC 7606 upon receiving any BGP `UPDATE` containing `AS_SET` or `AS_CONFED_SET` in `AS_PATH` or `AS4_PATH` (RFC 6793).

## 2. RPKI Security Interaction (Section 4)

All three RPKI-based BGP security mechanisms reject `AS_SET` routes:

- **RPKI-ROV** (RFC 6811, RFC 6907, RFC 9319): never permits a route with `AS_SET` to evaluate as `Valid`.
- **BGPsec** (RFC 8205): does not support `AS_SET`.
- **ASPA Verification**: unconditionally marks any route with `AS_SET` as `Invalid` and ineligible for route selection.

## 3. Brief vs. Consistent Brief Aggregation (Sections 5 & 6.1)

Standard "brief" aggregation (dropping `AS_SET` after RFC 4271 Section 9.2.2.2 longest-leading-sequence computation and attaching `ATOMIC_AGGREGATE`) still fails RPKI-ROV because the resulting origin AS shifts unpredictably as contributing routes come and go (Appendix B Scenarios 1-3: disjoint paths, overlapping origin AS, overlapping neighbor AS).

**Consistent Brief Aggregation (Section 5.2 & Section 6.1)**:

- Network operators performing prefix aggregation **MUST** use consistent brief aggregation.
- Implementations **MUST** be configured to truncate `AS_PATH` immediately after the right-most instance of the desired origin AS for the aggregate (commonly the aggregating AS itself, or a stable common neighbor AS in proxy aggregation).
- A matching ROA (RFC 9582) is registered for the aggregate prefix and that deterministic origin AS (with separate ROAs for multihomed contributing prefixes).
- Both `AGGREGATOR` and `ATOMIC_AGGREGATE` (SHOULD per RFC 4271 Section 5.1.6 when ASes are dropped/truncated) are attached, with zero `AS_SET` or `AS_CONFED_SET` segments.

## 4. Forwarding Loop Prevention Rules (Sections 6.2, 6.3 & Appendices A, C)

Because dropping `AS_SET` removes BGP's automatic `AS_PATH` loop rejection at contributing ASes, consistent brief aggregation relies on two mandatory operational defenses:

1. **Do Not Announce Aggregates Back to Contributors (Section 6.2)**: An aggregate prefix SHOULD NOT be advertised to contributing ASes; instead, advertise the other more-specific prefixes (excluding routes learned from that contributor).
2. **Null / Discard Route Rule (Section 6.3, RFC 4632 Section 5.1 Rule #2)**: A router generating an aggregate MUST install a discard (null) route for the aggregate so packets matching the aggregate but no more-specific route are dropped rather than looped.

## 5. Security & IANA Considerations (Sections 7 & 8)

- Removing `AS_SET` / `AS_CONFED_SET` generation and parsing reduces BGP attack surface and eliminates RPKI validation ambiguity.
- **IANA Considerations (Section 8)**: RFC 9774 defines no IANA actions.

## 6. Conformance Checklist for `developing-today/code`

1. **Path/Origin Validation Invariants**: Any routing, federation, or authority-chain validator in `developing-today/code` that models ordered origin paths SHOULD reject unordered/ambiguous set-origin aggregates cleanly (treat-as-withdraw / deterministic invalidation) rather than falling back to heuristic origin guessing.
2. **Aggregate Origin Determinism**: Any prefix or namespace aggregation rule MUST bind a deterministic origin identifier with explicit loop-discard rules for uncovered sub-ranges.
3. **Transition Override Isolation**: Any backward-compatibility override for deprecated segment types MUST be opt-in, scoped, and off by default.

## 7. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 1 Muse cron L332–L485 verified 3/3 in-repo script pointers present; Surface 4 GitHub Actions schedules L768–L887 matching 105/106 top-level `on.schedule` workflows across 201 `.github/workflows/*.yml` files at `9198632c1d2f`; `.github/workflows/tofu-cloudflare.yml` unregistered).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`) and [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
