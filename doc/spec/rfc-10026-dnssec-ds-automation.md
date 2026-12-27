# RFC 10026 (BCP 246): Operational Recommendations for DNSSEC Delegation Signer (DS) Automation

- **Source:** [RFC 10026](https://www.rfc-editor.org/info/rfc10026/)
- **DOI:** `10.17487/RFC10026`
- **Status:** Best Current Practice (BCP 246, IETF Stream, DNSOP WG / OPS Area)
- **Published:** July 2026
- **Authors:** S. Sheng, P. Thomassen (deSEC)
- **Normative Basis:** RFC 7344 (CDS/CDNSKEY), RFC 8078 (Parent DS Management), RFC 9615 (DNSSEC Bootstrapping), RFC 9859 (Generalized DNS Notifications), RFC 9975 (CDS/CDNSKEY and CSYNC Consistency), RFC 9567 (DNS Error Reporting), RFC 8590 (EPP Change Poll Extension), RFC 9364, RFC 9499
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Baseline Compliance

RFC 10026 (BCP 246) establishes uniform operational practices for Parental Agents (registries and registrars in the registrant-registrar-registry, or RRR, model) implementing automated DNSSEC Delegation Signer (DS) provisioning via Child DS (`CDS`) and Child DNSKEY (`CDNSKEY`) records. Compliance requires supporting both **DNSSEC bootstrapping** (RFC 9615) and **subsequent DS updates/removals** (RFC 7344, RFC 8078) under the acceptance, reporting, lock-handling, and multi-party rules below.

## 2. Acceptance Checks, TTLs, and Format Consistency (Section 4)

### 2.1 Mandatory Acceptance Verification

Before provisioning or updating a DS RRset, entities performing automated DS maintenance **MUST** verify both:

1. **Unambiguous Intent (RFC 9975):**
   - Consistency between any published `CDS` and `CDNSKEY` RRsets (referencing the same key set; `CDS` records only need consistency checks when their digest type is designated `MUST` in the IANA `"Implement for DNSSEC Delegation"` column; unsupported digest types may be ignored).
   - Consistency across **all authoritative nameservers** in the delegation.
2. **Continuity of Resolution:**
   - The resulting DS RRset must allow continued DNSSEC validation (RFC 7344 Section 4.1, RFC 6840 Section 5.11): the child's `DNSKEY` RRset has a valid `RRSIG` from a key referenced by at least one DS record using an IANA `RECOMMENDED` or `MUST` digest type and signing algorithm.

- If either check fails, the Parental Agent **MUST** cancel the update.

### 2.2 Discovery, Rollback TTL, and Child Publication

- **Timely Discovery:** Prefer RFC 9859 generalized DNS notifications sent by the Child DNS operator to a published, listening Parental Agent endpoint over periodic scanning (which introduces delay and scales poorly).
- **Temporary Low DS TTL for Rollback:** Parent-side entities (such as registries) **SHOULD** lower a newly published DS RRset's TTL to **5-15 minutes** (avoiding `< 5` minutes query load and `> 15` minutes slow recovery) for at least a couple of days and until the previous DS RRset has expired from caches, then restore the previous/default TTL. Registrars can query registry TTL policy via EPP `<info>` (RFC 9803 Section 2.1.1.2).
- **Child Dual Publication:** Child DNS operators **MUST** publish **both** `CDNSKEY` and `CDS` records (unless the parent's format preference is known) using best-practice hash digest types.

## 3. Reporting, Transparency, and Audit Records (Section 5)

| Condition                                                                                                                 | Recommended Recipients and Mechanism                                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Manual DS update, initial DS automation start, or DNSSEC deactivation (manual or automatic delete signal)                 | Notify domain technical contact (if applicable) and registrant in plain language (regular ongoing automated rollovers need not notify humans).                                                                                                                  |
| Error conditions (broken validation, inconsistent CDS/CDNSKEY, lock block, or existing DS incompatible with child DNSKEY) | Notify Child DNS operator first via RFC 9567 DNS Error Report query to the RFC 9859 agent domain (fallback: SOA `RNAME` email) and technical contact. **SHOULD NOT** notify the registrant unless the error persists for a prolonged period (e.g., **3 days**). |
| Registry-performed DS automation in RRR model                                                                             | **SHOULD** inform the registrar of every DS change via EPP Change Poll Extension (RFC 8590) or equivalent.                                                                                                                                                      |
| Notification throttling                                                                                                   | **SHOULD NOT** report the same condition excessively to the same recipient (e.g., max twice consecutively, then back off).                                                                                                                                      |
| Customer portal visibility                                                                                                | **SHOULD** display currently active DS configuration to the registrant; DS update history **MAY** be shown; DS TTL may be exposed via RDAP TTL extension.                                                                                                       |

Parental Agents should retain structured decision logs (timestamp, triggering `CDS`/`CDNSKEY` RRsets, notification channel, nameservers queried, verification results, outcome, applied DS RRset or cancellation reason) for troubleshooting and dispute resolution.

## 4. Interaction with Registration Locks (Section 6)

- **Registrar Update Locks (`clientUpdateProhibited`, RFC 5731):** Automated DS maintenance **MUST NOT** be suspended based on a registrar update lock alone. Registrar locks guard against unintended portal edits and are orthogonal to authenticated DNSSEC key maintenance.
- **Registry Update Locks (`serverUpdateProhibited`, RFC 5731):** Blocks registrar-initiated updates, so registrar-side automation cannot run; however, **registry-side** automated DS maintenance **MUST NOT** be suspended based on a registry update lock alone (the registry overrides client-blocked updates and notifies the registrar via EPP Change Poll).
- DS bootstrapping (RFC 9615) and DS rollovers should be treated identically with respect to update locks so domains with default update locks do not require manual unlock/relock cycles.

## 5. Multiple Submitting Parties and Suspension of Automation (Section 7)

1. **Out-of-Band Recovery Channel Required:** Registries and registrars **MUST** maintain a non-automatic (e.g., manual/EPP/portal) DS management channel to recover from lost signing keys or uncooperative multi-provider operators.
2. **Immediate Execution:** Authenticated DS bootstrapping and update requests **MUST** be executed at the next publication opportunity regardless of whether received in-band or out-of-band.
3. **Suspension Rules on DS Removal:**
   - **In-band `CDS`/`CDNSKEY` delete signal (RFC 8078 Section 4):** DS automation **MUST NOT** be suspended (allows subsequent automated re-bootstrapping).
   - **Out-of-band removal (EPP or web form):** DS automation **SHOULD** be suspended until a new non-empty DS RRset is provisioned, preventing accidental re-initialization when the registrant intentionally disables DNSSEC.
   - **Resumption:** Provisioning any non-empty DS RRset (through any channel) **SHOULD** lift suspension. Using Child SOA serial increments as a resumption trigger is **NOT RECOMMENDED**.
4. **RRR Collision Avoidance:**
   - A registry **MUST NOT** automatically initialize DS records if the registrar is known to provide no way for the registrant to disable DNSSEC.
   - If a registrar declares that it performs automated DS maintenance, the registry **SHOULD** publish the registrar's RFC 9859 notification endpoint instead of its own and refrain from registry-side automation.

## 6. Security and IANA Considerations (Sections 8, 10)

- **IANA:** No IANA actions.
- **Security Risks:** Ignoring `CDS`/`CDNSKEY` inconsistencies across nameservers enables expired-nameserver hijack chains (DS initialization followed by RFC 7477 `CSYNC` redelegation). Compromise of the child's SEP key allows full DS manipulation. Removing a DS RRset strips DNSSEC protection and can disrupt DANE-enforcing email delivery (RFC 7672); operators **MUST** account for DANE impact before DS removal.
