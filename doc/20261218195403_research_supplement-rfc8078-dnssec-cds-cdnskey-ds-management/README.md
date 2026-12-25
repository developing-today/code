# Research Supplement: RFC 8078 -- Managing DS Records via `CDS`/`CDNSKEY`

- **Batch**: `21513-b361` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E478`-`E480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: O. Gudmundsson and P. Wouters, _Managing DS Records from the Parent via CDS/CDNSKEY_, RFC 8078 -- https://www.rfc-editor.org/rfc/rfc8078

## 1. Parent-Side Automated `DS` Polling (`CDS` / `CDNSKEY`) (E478)

RFC 8078 builds on RFC 7344 (`CDS` RRTYPE `59` and `CDNSKEY` RRTYPE `60` published at a child zone's apex) to specify how a **parent zone or registry/registrar** can safely automate the full `DS` lifecycle -- **initial enablement**, **KSK rollover updates**, and **DNSSEC removal (delete)** -- without manual out-of-band EPP portal entry:

- **Update Rule (Already-Signed Child)**:
  - For a child zone that already has a valid `DS` RRset in the parent, the parent queries the child's `CDS`/`CDNSKEY` RRset and validates it using the **existing DNSSEC chain of trust** (ensuring the `CDS`/`CDNSKEY` RRset is signed by a key matching the current parent `DS`).
  - Once validated and sanity-checked (confirming the proposed `DS` matches an active `DNSKEY` currently signing the child's `DNSKEY` RRset), the parent replaces the child's `DS` RRset with the new set derived from `CDS`/`CDNSKEY`.
- **Initial Enablement (Unsigned -> Signed Bootstrap)**:
  - Because an unsigned child has no prior `DS` chain of trust, RFC 8078 Section 3 defines parent acceptance policies such as **Accept after Delay** (polling all child authoritative nameservers from multiple vantage points over a hold-down period to detect spoofing/MITM) or **Accept with Challenge** (e.g., matching out-of-band token).

## 2. Explicit DNSSEC Removal Sentinel (`CDS 0 0 0 00` / `CDNSKEY 0 3 0 AA==`) (E479)

RFC 8078 Section 4 introduces an explicit, signed sentinel format allowing a child operator to instruct the parent to **delete all `DS` records** (transitioning cleanly from signed to unsigned without causing `SERVFAIL` validation outages):

- **`CDS` Delete Record**: `0 0 0 00` (Key Tag `0`, Algorithm `0`, Digest Type `0`, Digest `0x00`).
- **`CDNSKEY` Delete Record**: `0 3 0 AA==` (Flags `0`, Protocol `3`, Algorithm `0`, Public Key `0x00`).
- **Strict Exclusivity**: A delete sentinel MUST be the **only** record in its `CDS` (or `CDNSKEY`) RRset, and MUST be signed by the child's existing DNSSEC chain of trust; mixing a delete sentinel with non-delete `CDS` records is invalid and MUST be ignored by the parent.

## 3. Parent Sanity Checks and Spec-Gen Invariants (E480)

- **Anti-Breakage Invariant**: Before publishing a new `DS` RRset from `CDS`/`CDNSKEY`, the parent MUST verify that the resulting `DS` RRset validates the child's live `DNSKEY` RRset across authoritative nameservers; if it would break validation, the parent MUST abort the update.
- **DNSSEC Automation Test Targets**:
  1. Verify a valid `CDS` update signed by the current KSK replaces the parent `DS` RRset cleanly when the new key also signs `DNSKEY`.
  2. Verify a `CDS` RRset whose `RRSIG` fails validation against the existing parent `DS` is rejected without modifying parent `DS` records.
  3. Verify a lone signed `CDS 0 0 0 00` triggers deletion of all parent `DS` records, whereas `CDS 0 0 0 00` combined with a normal `CDS` record is rejected as malformed.
  4. Verify an initial bootstrap `CDS` poll requires consistent observation across all child authoritative nameservers before parent `DS` insertion.
- **Primary Source**: O. Gudmundsson and P. Wouters, *Managing DS Records from the Parent via CDS/CDNSKEY*, RFC 8078 -- https://www.rfc-editor.org/rfc/rfc8078
