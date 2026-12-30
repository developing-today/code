# RFC 9615: Automatic DNSSEC Bootstrapping Using Authenticated Signals from the Zone's Operator

## Document Metadata

| Field                | Value                                                                               |
| -------------------- | ----------------------------------------------------------------------------------- |
| RFC Number           | RFC 9615                                                                            |
| Title                | Automatic DNSSEC Bootstrapping Using Authenticated Signals from the Zone's Operator |
| Category             | Standards Track (Proposed Standard)                                                 |
| Published            | July 2024                                                                           |
| Updates              | RFC 7344, RFC 8078                                                                  |
| Authors              | P. Thomassen, N. Wisiol (deSEC)                                                     |
| Working Group / Area | DNSOP / Operations and Management (OPS)                                             |
| Stream               | IETF                                                                                |
| DOI                  | 10.17487/RFC9615                                                                    |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9615/                                            |

## 1. Overview and Scope

RFC 9615 specifies an in-band, DNSSEC-authenticated bootstrapping protocol that allows a child zone's DNS operator to signal initial Delegation Signer (DS) enrollment to the parent zone without out-of-band registrar UI steps or unauthenticated "leap of faith" timers.

The protocol updates RFC 7344 (removing the apex-only location restriction for `CDS`/`CDNSKEY` records in Section 4.1) and updates RFC 8078 (establishing authenticated signaling as preferred over weaker initial enrollment heuristics such as "Accept after Delay").

## 2. Signaling Domains and Signaling Names

Bootstrapping relies on the DNS operator's existing DNSSEC-signed nameserver hierarchy to authenticate `CDS` and `CDNSKEY` records for an unsigned child zone:

- **Signaling domain**: `_signal.<ns-hostname>`, defined for each out-of-domain authoritative nameserver target (`<ns-hostname>`) listed in the child's delegation NS RRset.
  - Each signaling zone MUST have a valid, publicly resolvable DNSSEC chain of trust.
  - Each signaling domain SHOULD be delegated as a standalone zone so operators can manage its signing lifecycle independently of the nameserver's parent zone.
- **Signaling name**: `_dsboot.<child-name>._signal.<ns-hostname>`, constructed by prepending `_dsboot` and the child domain's labels to the signaling domain (for example, `_dsboot.example.co.uk._signal.ns1.example.net`).
- **No zone cut**: There MUST NOT be a zone cut at a signaling name; signaling records live directly inside the signaling zone and are signed by that signaling zone's keys.

## 3. Child DNS Operator Publication Rules

When preparing an unsigned child zone for automatic DNSSEC bootstrapping:

1. The child DNS operator signs the child zone and publishes `CDS` and/or `CDNSKEY` RRsets at the child zone apex as specified in RFC 7344 and RFC 8078.
2. For every out-of-domain nameserver in the child's delegation NS RRset, the operator MUST copublish identical `CDS` and/or `CDNSKEY` RRsets at the corresponding signaling name `_dsboot.<child-name>._signal.<ns-hostname>`, signed with the signaling zone's DNSSEC keys.
3. Once the parent has published the corresponding DS record and bootstrapping completes, the operator SHOULD remove the signaling records to keep the signaling zone clean.

## 4. Parental Agent Validation Algorithm (Section 4.2)

A parental agent (registry or registrar acting on behalf of the parent zone) executes a four-step verification procedure before provisioning the child's DS RRset:

1. **Eligibility check**: Confirm that the child zone currently has no DS record at the parent and has at least one out-of-domain nameserver in its delegation NS RRset.
2. **Direct child apex query**: Query `CDS` and/or `CDNSKEY` at the child zone apex directly from every authoritative nameserver in the parent's delegation NS RRset, bypassing caches.
3. **DNSSEC-validated signaling query**: For every out-of-domain nameserver in the child's delegation NS RRset, query `CDS` and/or `CDNSKEY` at `_dsboot.<child-name>._signal.<ns-hostname>` through a trusted DNSSEC-validating resolver and require cryptographic validation (Authenticated Data / `AD` bit set).
4. **Exact consistency check**: Verify that the RRsets obtained in Step 2 (across all child nameservers) and Step 3 (across all out-of-domain signaling names) are identical per record type (`CDS` and/or `CDNSKEY`).

If any query fails, fails DNSSEC validation, yields an empty-vs-non-empty discrepancy, or shows any mismatch across nameservers or signaling names, the parental agent MUST abort DS provisioning for that run.

## 5. Discovery Triggers (Section 4.3)

Parental agents may initiate bootstrapping validation in response to any of the following triggers:

- **Child notification (preferred)**: An explicit out-of-band ping or API hint from the DNS operator requesting immediate check.
- **NS update**: A delegation NS change for an unsigned child zone.
- **Daily or periodic scan**: Scheduled polling of unsigned delegations.
- **NSEC walk or AXFR of signaling zones**: Bulk discovery of `_dsboot.*` signaling records published in known operator signaling zones; any candidate discovered this way MUST still be cross-verified against the child's authoritative delegation NS RRset in Step 1 through Step 4.

## 6. Limitations and Operational Workarounds

- **Fully in-domain nameservers**: If every nameserver in the child's delegation NS RRset is in-domain (a subordinate of the unsigned child itself), no out-of-domain DNSSEC-signed signaling domain exists. Workaround: temporarily add an out-of-domain NS to complete bootstrapping, then remove it once signed (for example, via CSYNC per RFC 7477).
- **Maximum domain name length**: Constructing `_dsboot.<child-name>._signal.<ns-hostname>` can exceed the 255-octet DNS wire-length limit (RFC 1035) for deeply nested or long child/nameserver names; such zones cannot use this mechanism directly.
- **Operator transfers**: When migrating a signed zone between DNS operators, use multi-signer DNSSEC procedures (RFC 8901) rather than reverting to unsigned bootstrapping.

## 7. Security Considerations

- **Resolver cache and QNAME minimization**: Parental agents SHOULD perform validation queries with an empty resolver cache and QNAME minimization (RFC 9156) to limit exposure to stale caches and reduce upstream signaling-parent forgery opportunities.
- **Nameserver TLD diversity**: Deploying out-of-domain nameservers across multiple TLDs strengthens bootstrapping against compromise of a single signaling parent zone, because Step 4 requires unanimity across all out-of-domain signaling names.
- **Removal of stale signals**: Removing signaling records after DS publication prevents lingering records from confusing audits or future re-bootstrapping checks.

## 8. IANA Considerations

RFC 9615 registers two entries in the IANA `Underscored and Globally Scoped DNS Node Names` registry (RFC 8552):

| RR Type   | `_NODE NAME` | Reference |
| --------- | ------------ | --------- |
| `CDS`     | `_signal`    | RFC 9615  |
| `CDNSKEY` | `_signal`    | RFC 9615  |
