# Reviewing two platform addresses without changing existing mail

**Proposed for review under [#32560](https://github.com/developing-today/code/issues/32560).** The [original design](../2026-12-27T09-04-00Z_design_platform_mail_coexistence/2026-12-27T09-04-00Z_design_platform_mail_coexistence.md) preserves MXroute delivery and proposes read-only import into a single Cloudflare-managed inbox. This record adds a reproducible review exercise. Neither record authorizes provisioning, implementation, provider access, DNS or routing changes, or delivery tests.

## Decision under review

Keep every MX record, priority, host, TTL and other DNS record as it is. Keep MXroute as the receiver for both domains. Leave outbound delivery alone. The proposed importer would recognize exactly two exclusive mailbox identities and retain the original recipient with each delivery. A message header cannot select the intake route.

| Envelope recipient                    | Current receiver                          | Proposed Cloudflare use                                    | Status                                               |
| ------------------------------------- | ----------------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------- |
| `dmca@developing.today`               | MXroute                                   | Read-only import into the shared inbox for priority review | Required by #32552, isolation unverified             |
| `dmca@developing-today.com`           | MXroute                                   | Same inbox, distinct source identity                       | Proposed counterpart, scope and isolation unverified |
| Every other recipient on both domains | Existing MXroute rules, including refusal | None                                                       | Preserve all existing outcomes                       |

The receiver column describes the required topology. No current mailbox, DNS record, provider rule or receipt has been inspected for this exercise. A single failed check blocks the two-address proposal. Partial success on one domain cannot establish coexistence for both.

## Evidence needed before implementation

1. Confirm the two exact recipients and the proposed mechanism in review. Keep the authoritative DNS baseline and the effective provider inventory in restricted storage. Record the capture times, the inventory scope, its completeness and the reviewer. Public evidence should contain only the outcome, counts and opaque evidence identifiers.
2. Derive the full set of recipient matches from provider rules, including implicit aliases, local-part case handling, subaddresses, redirects, domain pointers, filtering, catch-all selection and refusal. Compare effective destinations and policies, including mail rejected before delivery. Stop if the inventory is incomplete or a proposed mailbox would also receive a variant.
3. For each exact address, require an existing isolated mailbox dedicated to the same purpose or documented refusal of all matches. A shared destination, forwarding alias, list or catch-all is a conflict even if one recipient would still see a copy. Keep the current route and return for separate review. Do not read a shared mailbox to filter later.
4. Prove an empty DNS delta and no change to any protected delivery, routing rule, sender policy, filter, copy count or quota. Account for domain-wide mailbox limits and capacity. The design requires reserved headroom, monitoring and an operator response before spool exhaustion. No cleanup of retained evidence is available as a recovery mechanism.
5. Preserve both snapshots and a restricted diff. Recheck for drift immediately before any separately authorized operation. Controlled delivery and rejection checks on both domains, recovery drills, backup restore and access checks remain outstanding. If verification fails, leave existing receiving paths intact and suspend any proposed import.

## Retention and review obligations

The proposed acknowledgment for each delivery binds its mailbox, folder, UIDVALIDITY and UID to the exact retained original and document manifest. A permanent, independently recoverable copy and verified retention locks are prerequisites. Preserve malformed or oversized input as evidence. If extraction is incomplete, keep the delivery pending for intervention and preserve its priority review visibility. Never drop it, overwrite it or merge two deliveries by Message-ID.

Commit the index, priority review item and notification outbox together. The item covers every linked document. An interrupted write must replay against the same immutable identity and verify bytes before reuse. The outbox may retry independently after commit. A failed notification must never erase the priority item. Show only an opaque reference to authorized reviewers in the shared #32553 surface and recheck access on every evidence read. A #32561 email alert does not constitute a completed #32552 claim or authorize a content decision.

A cursor can advance only over a fully acknowledged prefix of a complete, ordered discovery result for the same mailbox, folder and UIDVALIDITY. For example, given UIDs 12, 15 and 20, receipts for 12 and 20 permit advancement only through 12. A missing integer within a stable, complete discovery result need not be a missing message. Incomplete discovery or a changed UIDVALIDITY requires reconciliation before advancing. Retain prior evidence and flag uncertain matches.

## Reproducible design exercise

Run from the repository root in an isolated test environment with Node.js 24.

```sh
node --test doc/2026-12-28T03-09-49Z_design_platform_mail_review/coexistence.test.mjs
```

The [design exercise](coexistence.test.mjs) enumerates seven hypothetical outcomes for each exact recipient. Only four of 49 pairs are candidates before the remaining checks. It mutates effects on 26 synthetic recipient rows, global controls, isolation and completeness, then checks all 256 subsets of eight retention obligations and all eight receipt combinations for the sparse UID example. The consistency check also verifies both design links in the documentation maps.

The exercise evaluates only this finite decision table. It cannot establish provider behavior, storage durability, legal sufficiency, capacity or live delivery. No provider input, mailbox adapter, DNS query, storage binding or runtime integration is included. The mechanism remains open until reviewed and the live evidence remains outstanding.
