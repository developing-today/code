# RFC 9975: Clarifications on CDS/CDNSKEY and CSYNC Consistency

- **Document:** [RFC 9975](https://www.rfc-editor.org/info/rfc9975/)
- **Status:** Proposed Standard (IETF Standards Track; Updates RFC 7344 and RFC 7477)
- **Working Group / Area:** DNSOP / Operations and Management (OPS)
- **Published:** May 2026
- **DOI:** `10.17487/RFC9975`
- **Author:** P. Thomassen (SSE)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9975 updates RFC 7344 (Section 4.1 acceptance rules) and replaces the
single-nameserver query logic of RFC 7477 (Sections 3.1 and 4.2) for automated
parent-side DNSSEC (`CDS`/`CDNSKEY`) and delegation (`CSYNC`) synchronization.
In multi-signer or multi-provider DNS deployments, querying only a single child
authoritative nameserver can observe inconsistent replication state or a
hijacked lame nameserver, resulting in broken delegations or DNSSEC validation
failures. RFC 9975 mandates full-NS-set consistency checks before a Parental
Agent applies any parent-zone change.

## 2. Core Parental Agent Processing Rules (Sections 2-3)

1. **Exhaustive Authoritative Querying:** Before acting on `CDS`, `CDNSKEY`, or
   `CSYNC` records, the Parental Agent MUST resolve all IP addresses (`A` and
   `AAAA`) for every child `NS` hostname listed in the parent delegation
   (including glue) using a validating resolver, and MUST query **all** resolved
   addresses.
2. **Strict Consistency Across Responses:** All received responses (including
   `NODATA`) MUST be consistent before any parent-zone mutation is performed.
3. **Unreachable Nameservers:** If one or more child nameserver addresses are
   unreachable, the Parental Agent SHOULD retry with configurable exponential
   back-off (e.g., 5, 10, 20, and 40 minutes) and MAY probe from an additional
   vantage point before excluding an unreachable server.
4. **Abort on Inconsistency:** On detecting any inconsistency across responses,
   the Parental Agent MUST abort and MUST NOT create, alter, or delete any
   parent-zone RRsets. It MAY retry the entire consistency check later using
   exponential back-off.
5. **Status-Quo Short-Circuit:** Pending queries for a domain may be dequeued
   immediately as soon as any authoritative response confirms the status quo
   (`NODATA` or a record set matching the current parent-zone state).
6. **DNSSEC Validation & Bootstrapping:** DNSSEC signatures MUST be requested
   and validated for all queried records. For initial `DS` provisioning on
   previously unsigned delegations, Parental Agents use authenticated
   bootstrapping per RFC 9615.

## 3. Record-Specific Consistency Rules

### 3.1 `CDS` and `CDNSKEY` Consistency (Section 3.1)

- Every key referenced in any received eligible `CDS` or `CDNSKEY` answer MUST
  appear in all other received answers, and `CDS` and `CDNSKEY` sets MUST agree
  with one another; **or** all received responses MUST consistently signal `DS`
  removal per RFC 8078 Section 6.
- **Digest Type Filtering:** Only `CDS` records whose digest type is marked
  `"MUST"` in the IANA `Digest Algorithms` (`ds-rr-types`) registry are checked
  for consistency; `CDS` records using other digest types may be ignored during
  the consistency comparison.

### 3.2 `CSYNC` Consistency (Section 3.2)

- **Identical Control Fields:** The `immediate` flag and the `type bitmap` MUST
  be equal across all received `CSYNC` responses.
- **Per-Nameserver SOA Evaluation:** Because `SOA serial` values and the
  `soaminimum` flag MAY legitimately differ across nameservers in multi-provider
  setups, each `CSYNC` record is evaluated against the `SOA` record retrieved
  from the **same** nameserver. The resulting per-nameserver permissibility
  verdicts MUST all agree.
- **Consistent Subsequent Data Queries:** Subsequent queries for updated
  delegation data (`NS` and in-bailiwick `A`/`AAAA` glue) MUST be sent to all
  nameservers that returned `CSYNC` and MUST yield identical rdata sets.
- **Pre-Commit Sanity Check:** Parental Agents SHOULD verify that applying the
  proposed update will not break delegation reachability or DNSSEC validation.

## 4. Security, Out-of-Band Recovery, and Failure Scenarios (Sections 4-5, Appendix A)

- **Out-of-Band Recovery:** Parental Agents SHOULD retain an authenticated
  out-of-band channel (such as EPP, RFC 5730) to recover delegations when child
  operators disagree or signing keys are lost.
- **IANA Considerations:** RFC 9975 requests no IANA actions.
- **Documented Failure Scenarios (Appendix A):**
  - **A.1:** `DS` breakage caused by secondary zone replication lag.
  - **A.2:** Lame delegation takeover escalating into a full DNSSEC + `CSYNC`
    domain hijack.
  - **A.3:** Permanent multi-signer `DS`/`NS` breakage when providers publish
    divergent records.
  - **A.4:** Temporary multi-signer breakage during a DNS provider transition.

## 5. Verification Checklist for Parental Agents

- Resolve all `A`/`AAAA` addresses for all parent-delegated child `NS` names
  through a validating resolver and query every address.
- Abort without mutating `DS`, `NS`, or glue RRsets whenever any two received
  responses disagree (including `NODATA` vs. present).
- Filter `CDS` consistency checks to IANA `"MUST"` digest types and accept
  unanimous RFC 8078 Section 6 removal signals.
- Evaluate `CSYNC` `SOA serial` / `soaminimum` per nameserver against that same
  nameserver's `SOA`, require unanimous permissibility verdicts, and verify
  identical `NS` / in-bailiwick glue rdata sets across all `CSYNC`-answering
  nameservers.
