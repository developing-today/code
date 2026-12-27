# Platform mail alongside MXroute

Proposal for review under [#32560](https://github.com/developing-today/code/issues/32560). No implementation, DNS edit, mailbox provisioning, deployment or mail test is authorized by this record. Activation requires review of the mechanism and a separate change.

## Route both addresses into one inbox

Keep SMTP delivery for both domains entirely on MXroute. A Cloudflare Worker would import mail from dedicated recipient mailboxes into one Cloudflare-managed inbox. Cloudflare would own retention, indexing, assignment, review status and notification state. MXroute would remain the transport and recovery spool. No new public mail domain or forwarding hop is needed.

| Envelope recipient                                                                                   | Proposed delivery after review                                 | Cloudflare inbox                                    |
| ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------- |
| `dmca@developing.today`                                                                              | MXroute dedicated DMCA mailbox                                 | DMCA by email, priority review                      |
| `dmca@developing-today.com`                                                                          | MXroute dedicated DMCA mailbox for the second domain           | Same intake and queue, original recipient preserved |
| Every other address on either domain, including aliases, lists, plus addresses and catch-all matches | Existing MXroute handling, including existing refusal behavior | Never read or imported                              |

The first address is required by #32552. The second is a proposed counterpart for the second domain. This two-row allowlist is exhaustive. Each mailbox must be exclusive to this intake. Deduce the intake route from the authenticated mailbox and its verified delivery rules. Never use an arbitrary To or Cc header for routing.

The [December 24 DNS inventory](../2026-12-24T13-11-36Z_plan_cloudflare-cutover-developing-today/2026-12-24T13-11-36Z_plan_cloudflare-cutover-developing-today.md) lists priority 10 monday.mxrouting.net and 20 monday-relay.mxrouting.net on both domains, TTL 600. Refresh the authoritative baseline before a later change. Preserve the entire current MX set, priorities, TTL, nameservers, DNSSEC, SPF, DKIM, DMARC, wildcard records and mail service hosts. The proposed DNS delta is empty. No root Cloudflare Email Routing, alternate-priority MX, parent rewrite, new catch-all, or change to outbound mail.

## Preserve current delivery

Before provisioning, export provider routing for each domain into restricted evidence. Include existing accounts, aliases and destinations, domain pointers, forwarding, autoresponders, filtering, catch-alls, disabled addresses, case and subaddress handling. Compare effective routes before and after in an isolated fixture. Use synthetic recipients covering every class and both domains. Treat the set of recipients matched by a new mailbox as including its aliases and any provider-generated variants.

- If the exact dedicated mailbox already exists for this purpose, use it read-only after review.
- If the address and all its effective variants are unused and rejected today, propose creation of only that mailbox. Verify that no other recipient changes delivery, filtering, sender policy or quota availability.
- If any match currently delivers to a shared mailbox, alias, list or catch-all, stop provisioning that address. A mailbox can silently shadow these paths. Preserve every existing destination. Return a provider-supported additive copy plan for separate review only if it preserves all previous deliveries, has no domain-wide side effect and isolates non-platform mail. Never ingest a whole shared mailbox and filter it later.
- If MXroute cannot isolate a recipient, keep the old route intact and record that intake as blocked. Neither provider inventories nor live routing were tested in this design pass.

An additional MX host cannot select a recipient within a domain. Forwarding to a Cloudflare-only subdomain would need new DNS, loop protection and a second delivery path. MXroute also documents possible spam-policy changes when forwarding. Pulling from the two dedicated mailboxes avoids that risk and retains a recovery copy during an ingestion outage.

## Durable intake and operator access

1. A scheduled Worker would open authenticated TLS connections to the provider's panel-listed server on TCP 993. Constrain outbound destinations to that configured hostname and port. Verify certificates. Use separate mailbox-scoped secrets, read-only IMAP EXAMINE and UID FETCH with BODY.PEEK. No marking read, moving, forwarding, deletion or expunge. Discover delivery folders including spam and review quarantine behavior. A per-mailbox Durable Object would serialize scans, including bounded retries and backoff.
2. Index an immutable delivery by mailbox ID, folder, UIDVALIDITY and UID. Stream the raw MIME message into private R2, retain the exact bytes and compute an integrity digest. A second immutable record links the digest to recipient, observed time and folder. Store extracted documents and later processing revisions permanently without overwrites. Preserve malformed MIME and unsupported attachments as raw evidence. Never render active content or fetch remote resources.
3. Use indefinite bucket locks on original mail, documents and evidence, no expiry, separate restricted administrative access, independently backed-up copies and restore drills. Monitor lock removal, access drift and spool headroom. Recovery of an existing key must verify the stored bytes before accepting a duplicate. A mailbox quota must trigger intervention before delivery fails. Read-only ingestion requires funded spool capacity and a reviewed capacity policy.
4. Commit the searchable mailbox index, processing state and outbox in one transaction after durable object verification. Advance only the contiguous acknowledged UID watermark. Replay after a crash at any boundary. Rescan on UIDVALIDITY change, reconcile with retained evidence and flag ambiguous duplicates. Keep separate delivery records for identical submissions. Never deduplicate by Message-ID alone. Reconcile the index against storage even if a notification fails.
5. Queue every retained mail item and document for priority review on the shared PM and ID admin surface (#32553). Emit one idempotent #32561 DMCA-email notification per delivery. Preserve the distinction between an email, a regular copyright report and a completed official #32552 claim. A reviewer can link related evidence, request missing information and record a case decision. Email alone cannot suspend content. Use internal access controls and audited evidence reads. Notifications carry opaque case links, with sender details visible only in the authorized operator view.

## Verification and rollback for a later change

**Verified when** all of the following evidence is attached to #32560 after review.

- The before/after DNS RRset diff is empty. The provider routing diff affects only approved unused intake recipients. Controlled delivery checks against existing destinations and a rejection control on both domains produce the original outcomes. Record counts and anonymized receipt identifiers, excluding addresses and content from public evidence.
- Each new address delivers a distinct fixture to the same inbox. Confirm the Worker can reach the provider over TLS, and verify exact MIME bytes, attachments, priority routing, the shared read state, independent notifications and denied access for non-admins.
- Exercise a stalled importer, an oversized attachment, UID reset, duplicate polling, interrupted writes, queue outage and a restore from backup. Verify no missing source message, premature cursor advance, overwritten object, duplicate notification or silent drop. Demonstrate that normal service credentials cannot delete retained material.
- Stop the importer to roll back ingestion. Leave receiving mailboxes and retained evidence intact and alert operators to use the dedicated spools until recovery. There is no DNS rollback. Any later mailbox change requires its own reviewed plan with pending mail preserved.

## Provider references

- [MXroute server configuration and mailbox quotas](https://docs.mxroute.com/docs/quick-setup.html)
- [MXroute address-level forwarding and filtering](https://docs.mxroute.com/docs/email-forwarders.html)
- [Cloudflare DNS and mail provider conflicts](https://developers.cloudflare.com/dns/troubleshooting/email-issues/)
- [Workers outbound TCP sockets](https://developers.cloudflare.com/workers/runtime-apis/tcp-sockets/)
- [R2 bucket locks and administrative removal](https://developers.cloudflare.com/r2/buckets/bucket-locks/)
