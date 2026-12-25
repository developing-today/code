# Research Supplement: RFC 8509 -- A Root Key Trust Anchor Sentinel for DNSSEC

- **Batch / Cell**: `21513-b420` / Track E (`E556-E558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 8509: A Root Key Trust Anchor Sentinel for DNSSEC (G. Huston, J. Damas, W. Kumari, December 2018, Proposed Standard)](https://www.rfc-editor.org/info/rfc8509)
  - [RFC 8509 Publication Record (Google Research)](https://research.google/pubs/rfc-8509-a-root-key-trust-anchor-sentinel-for-dnssec/)

## 1. Purpose and Scope

RFC 8509 defines a signaling mechanism that allows end users and measurement operators to determine which Root Zone Key Signing Key (KSK) trust anchors are currently installed in the DNSSEC-validating recursive resolvers serving their queries. The mechanism is strictly scoped to root-zone trust anchor state (for example, measuring readiness ahead of a root KSK rollover) without requiring out-of-band access to resolver configurations.

## 2. Sentinel Labels and Resolver Preconditions

Supporting validating resolvers inspect queries whose leftmost label uses one of two reserved prefixes under any validly signed DNS zone:

- `root-key-sentinel-is-ta-<key-tag>`: Succeeds normally if `<key-tag>` is present in the resolver's root trust anchor store; otherwise the resolver returns `SERVFAIL`.
- `root-key-sentinel-not-ta-<key-tag>`: Succeeds normally if `<key-tag>` is NOT present in the resolver's root trust anchor store; otherwise the resolver returns `SERVFAIL`.

Note that the labels intentionally omit a leading underscore (`_`) because some resolvers (such as BIND for A/AAAA records) and browser/OS stacks reject address lookups on underscore-prefixed hostnames.

Special sentinel processing triggers only when all five preconditions hold:

1. The DNS response is DNSSEC validated.
2. The validation result is `Secure`.
3. The EDNS(0) Checking Disabled (`CD`) bit is not set in the query.
4. The `QTYPE` is `A` (1) or `AAAA` (28).
5. The `OPCODE` is `QUERY`.

## 3. Classification States

By combining a known-invalid DNSSEC test name (`bogus.*`) with the `is-ta` and `not-ta` sentinel queries for the current/new KSK key tags, a client classifies its upstream resolver into five states: `Vnew` (nominated key trusted), `Vold` (nominated key not yet trusted), `Vind` (validating resolver without sentinel support / indeterminate trust anchor state), `nonV` (does not perform DNSSEC validation), or `other`.

## 4. Relevance to `developing-today/code`

RFC 8509 provides a clean blueprint for in-band cryptographic rollover readiness probes -- using deterministic, precondition-gated sentinel queries to observe downstream trust-store state safely before cutting over root keys.

## 5. Verification Checklist for Integrator

- Verify the RFC Editor URL resolves and matches RFC 8509.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
