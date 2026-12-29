# RFC 9874 (BCP 244): Best Practices for Deletion of Domain and Host Objects in the Extensible Provisioning Protocol (EPP)

- **RFC:** 9874
- **BCP:** 244
- **Title:** Best Practices for Deletion of Domain and Host Objects in the Extensible Provisioning Protocol (EPP)
- **Category:** Best Current Practice (IETF Stream, REGEXT Working Group / OPS Area)
- **Published:** September 2025
- **Authors:** S. Hollenbeck, W. Carroll, G. Akiwate
- **DOI:** `10.17487/RFC9874`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9874/>
- **Related Standards:** RFC 5730 (EPP Core), RFC 5731 (EPP Domain Mapping), RFC 5732 (EPP Host Mapping), RFC 3915 (Domain Registry Grace Period / `<restore>`), RFC 6761 (Special-Use Domain Names), RFC 8244, RFC 8590 (EPP Change Poll), RFC 9476 (`.alt`), RFC 9520 (Negative Caching of DNS Failures)

## 1. Problem Statement and Rationale (Sections 1, 3, 4)

Section 3.2.2 of RFC 5731 advises that a domain object **SHOULD NOT** be deleted while subordinate host objects exist, and Section 3.2.2 of RFC 5732 advises that a host object **SHOULD NOT** be deleted while associated with any other object. Section 3.2.5 of RFC 5732 further requires EPP error code `2305` when attempting to rename an external host associated with objects sponsored by another client.

This creates an operational dilemma: when `ClientX` wants to delete `domain1.example`, whose subordinate host `ns1.domain1.example` is also referenced by `domain2.example` (sponsored by `ClientY`), `ClientX` cannot modify `domain2.example`. The underlying rationales for the original guidance are:

1. **DNS Resolution Integrity (Section 3.1):** Deleting a superordinate domain or active host breaks delegation for dependent domains, creates orphan glue (SAC048), or allows re-registration hijacking.
2. **Client-Server Consistency (Section 3.2):** Implicitly deleting subordinate hosts causes client and server state to diverge.
3. **Relational Database Integrity (Section 3.3):** Hierarchical domain-host foreign keys require explicit handling prior to domain deletion.

To work around these constraints, some registrars rename `ns1.domain1.example` to an external "sacrificial" host (for example, `ns1.example.org`). Note that renaming an internal host to an external host is irreversible by the EPP client. If the sacrificial domain is unregistered or unclaimed at an authoritative DNS provider, an attacker can register or claim it and hijack DNS resolution for all dependent domains.

## 2. Normative Recommendations (Section 6)

EPP servers and clients **MUST** implement one of the following three approved practices:

1. **Client-Maintained Dedicated Sacrificial Name Server (Section 5.1.3.4):**
   - EPP clients **MAY** rename the host object to a client-maintained sacrificial name server host object.
   - The client **MUST** maintain registration of the sacrificial superordinate domain (using long registration terms and registrar/registry locks to prevent expiry hijacking).
   - The sacrificial name server **MUST** resolve to one or more IP addresses, and the client **MUST** operate an authoritative DNS server on those addresses returning valid responses (for example, NXDOMAIN or controlled-interruption IP addresses per RFC 8023).
2. **Explicit Deletion with Restore Capability and Notifications (Sections 5.2.2.3, 5.2.2.1, 5.2.2.2, 5.2.1.2):**
   - Allow explicit client-requested deletion of a domain and its subordinate host associations only when the server preserves them in `pendingDelete` status during the redemption grace period so they can be atomically restored via `<restore>` (RFC 3915).
   - Provide requesting clients additional deletion impact details (via EPP `msg`, `reason`, or `msgQ` poll responses).
   - Inform sponsoring clients of affected domains (for example, using EPP Change Poll per RFC 8590).
   - Servers may disable, restore, or purge large association sets asynchronously in smaller transactions.
3. **Special-Use Domain Sacrificial Host (Section 5.1.4.3):**
   - Rename host objects to a sacrificial host under a special-use domain avoiding RFC 8244 issues.
   - Using `sacrificial.invalid` as the parent domain is **RECOMMENDED** to convey intent clearly and avoid creating a new TLD through IETF or ICANN processes.

All other practices analyzed in Section 5 are **NOT RECOMMENDED**.

## 3. Explicitly Prohibited and Discouraged Practices (Section 5)

| Practice                                             | Section          | Status              | Key Risk / Reason                                                                                               |
| ---------------------------------------------------- | ---------------- | ------------------- | --------------------------------------------------------------------------------------------------------------- |
| Rename to external, presumed non-existent host       | 5.1.3.1          | **MUST NOT**        | Attackers register the parent domain and hijack dependent domains                                               |
| Rename to non-authoritative / public recursive host  | 5.1.3.3          | **MUST NOT**        | Produces `SERVFAIL` and triggers aggressive resolver requery storms (RFC 9520)                                  |
| Rename to non-DNS pseudo-TLD (e.g., `.alt`)          | 5.1.4.1          | **MUST NOT**        | Violates RFC 9476 (non-DNS namespace), risks collisions and non-DNS hijacking                                   |
| Rename to `AS112.ARPA` / `EMPTY.AS112.ARPA`          | 5.1.3.2          | **NOT RECOMMENDED** | Misuses AS112 reverse-lookup sinkhole (RFC 7535), triggers IDS/firewall alerts (RFC 6305), enables local hijack |
| Implicit deletion without restore / notice           | 5.2.1.1          | **NOT RECOMMENDED** | Unrecoverable delegation removal and registry load spikes                                                       |
| Community sacrificial service / generic reserved TLD | 5.1.4.2, 5.1.4.4 | **NOT RECOMMENDED** | Ambiguous semantics or unestablished shared infrastructure                                                      |

## 4. Security Considerations (Section 8)

- **DNSSEC Protection:** Dependent domains can reduce hijacking exposure by signing zones with DNSSEC and using redundant name servers across multiple superordinate domains.
- **Automated DS / CDS / CDNSKEY / CSYNC Risk:** If a victim domain does not use DNSSEC and an attacker takes over a single sacrificial name server, automated DS provisioning that fails to verify CDS/CDNSKEY consistency across _all_ authoritative name servers can allow the attacker to publish DS records and take complete control of the victim domain. With CSYNC, an attacker can also rewrite NS records to remove legitimate name servers.
- **Proactive Scanning:** EPP clients can periodically scan sponsored domains for associations with sacrificial name servers and alert registrants.
- **IANA Considerations (Section 7):** RFC 9874 has no IANA actions.
