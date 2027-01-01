# Private mail intake for ID

MXroute stays the first hop for both public domains. DNS chooses an MX
by domain. A second MX priority cannot select a local part. The only
address-level changes are a copy of each of the following two envelope
recipients, enabled separately after verifying the local mailbox.

| Public mailbox (keep original) | Additional MXroute destination   | Cloudflare Worker |
| ------------------------------ | -------------------------------- | ----------------- |
| `dmca@developing.today`        | `dmca-today@agents.security.cab` | `id-mail-intake`  |
| `dmca@developing-today.com`    | `dmca-com@agents.security.cab`   | `id-mail-intake`  |

Every other recipient keeps its existing delivery or rejection. Leave
both MXroute MX pairs, SPF, forwarding for other recipients, catch-alls,
domain pointers, and spam policies untouched. Do not enable Email Routing
on either public domain. The existing [agent mail domain](../../../pm-stack/agent-inbox/README.md)
already has Cloudflare MX. Only that transport is shared. The two new
literal rules have a dedicated Worker, journal and archives. No credentials
or messages go through the 2FA Worker.

An exact relay envelope **only wakes the corresponding mailbox**. Ignore
the forwarded headers, sender and bytes. Rate-limit wakeups durably per
mailbox. A direct message to the relay cannot add an item to the journal.
The two-minute poll catches originals that arrive after a wake and those
whose forward fails, including over-limit mail or sender-authentication
failures. Both paths use the same read-only IMAP discovery and retention
journal. The default [Worker configuration](cloudflare.config.ts) is off,
has no scheduled trigger or public URL and returns 404 to HTTP requests.

References include [SMTP resolution](https://www.rfc-editor.org/rfc/rfc5321#section-5.1),
[MXroute forwarders](https://docs.mxroute.com/docs/email-forwarders.html),
[Cloudflare inbound limits](https://developers.cloudflare.com/email-service/platform/limits/)
and [forwarded sender authentication](https://developers.cloudflare.com/email-service/reference/postmaster/).

## Provision the private bindings

Keep both exclusive local copies. The earlier coexistence design used
polling alone. Its isolation and retention requirements still apply.
Complete the [coexistence review](../../../doc/2026-12-28T03-09-49Z_design_platform_mail_review/2026-12-28T03-09-49Z_design_platform_mail_review.md)
on current evidence. Check aliases, case variants, subaddresses and
quarantine. Stop if either recipient shares deliveries, if removing any
existing delivery would be necessary or if a filter can deliver intake
to a folder the importer excludes. Never substitute a shared inbox.

| Binding     | Provisioning requirement                                                                                                                                                    |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MAILBOXES` | SQLite Durable Object class `Mailbox` on `id-mail-intake`. Create the SQLite namespace on initial deployment and retain it on every update.                                 |
| `CATALOG`   | Existing `PublicLaunchpad` Durable Object class on `id-launchpad` in the same account. Verify that the catalog version handles [private receipts](../src/mail/catalog.mjs). |
| `ORIGINALS` | Private R2 bucket `id-mail-intake-originals`. Lock all keys indefinitely before the first write.                                                                            |
| `RECOVERY`  | Separate private R2 bucket `id-mail-intake-recovery`. Apply its own indefinite lock and independent recovery controls.                                                      |

Verify the actual bucket identities and lock rules in the provider
configuration. Distinct binding names alone cannot prove isolation.
Disable public access and expiration policies on both buckets. Restrict
lock removal, ensure normal service credentials cannot delete retained
objects and restore an original and its documents from the recovery copy.
Record the verification, capacity plan and operator responsible for alerts.

## Supply Worker secrets

Set the following secret bindings through the protected release environment.
Keep values out of source, command arguments, artifacts and logs.

- `MAIL_TODAY` grants read access only to `dmca@developing.today`.
- `MAIL_COM` grants read access only to `dmca@developing-today.com`.
  Use a separate mailbox-specific password for each account.
- `MAIL_RECEIPT_TOKEN` authenticates receipt delivery. Install the same
  random secret on this Worker and on `id-launchpad`. Use 32 to 512
  printable non-space ASCII characters. This token grants no inbox access.
- `MAIL_REVIEW_ACTORS` is a JSON array of approved operator person IDs.
  Use the JSON text `[]` until the private host and current role checks have been
  reviewed. Each evidence read also requires the per-receipt grant in the
  [account host](../docs/account-notifications.md).
- `MAIL_POLICY` is a JSON **string** containing the reviewed configuration.
  The following example deliberately fails validation.

```json
{
  "expiresAt": 0,
  "routingReview": "replace",
  "dnsComparison": "replace",
  "primaryLock": "replace",
  "backupLock": "replace",
  "restoreDrill": "replace",
  "capacityReview": "replace",
  "sources": [
    {
      "address": "dmca@developing.today",
      "hostname": "replace.invalid",
      "mailbox": "replace-today",
      "folders": ["INBOX", "Junk"],
      "exclusive": true,
      "variants": false,
      "quarantineReviewed": true,
      "retainLocalCopy": true,
      "forwarderReviewed": true,
      "noCatchAllImpact": true,
      "unchangedDomainFiltering": true,
      "dualDeliveryReview": "replace"
    },
    {
      "address": "dmca@developing-today.com",
      "hostname": "replace.invalid",
      "mailbox": "replace-com",
      "folders": ["INBOX", "Junk"],
      "exclusive": true,
      "variants": false,
      "quarantineReviewed": true,
      "retainLocalCopy": true,
      "forwarderReviewed": true,
      "noCatchAllImpact": true,
      "unchangedDomainFiltering": true,
      "dualDeliveryReview": "replace"
    }
  ]
}
```

Use an expiry in Unix milliseconds and six restricted evidence identifiers
of 12 to 128 ASCII letters, digits, underscores or hyphens. Use a different
receipt for each lock. Each mailbox needs its own stable identifier of
1 to 128 characters in the same alphabet. Keep it stable across retries
and releases. Set each hostname to the panel-confirmed IMAP host under
`mxrouting.net` or `mxroute.com`. The importer uses TLS on port 993.
Supply the exact list of eligible IMAP wire folder names including
`INBOX` and every receiving spam or quarantine folder. Check the
[folder selection](../src/mail/imap.mjs) against provider routing.
A folder inventory mismatch blocks collection for that account.

A change to UIDVALIDITY starts a new folder generation. Retain the old
receipts. Compare the new deliveries to the earlier originals before
acting. Record the investigation separately and add an entry such as
`{"folder":"INBOX","validity":42,"review":"evidence-id-here"}` in that
source's `reconciled` array. The entry applies only after all discovered
mail for that generation has been retained. It never deletes the original
warning on a receipt or affects later resets.

## Release only through GitHub Actions

Use [ID private mail intake](../../../.github/workflows/id-mail-intake.yml)
on an exact commit. Writes require the current main SHA immediately
before execution. Only **provision-empty** can continue if main advances
during the build, and only across a verified descendant with a complete
comparison limited to [unrelated documentation and cartridge files](install-revision.mjs).
A change to any other path, a rename, an incomplete comparison, or
another merge during comparison stops the job before provider access.
A read-only plan stays pinned to the main revision
checked out at dispatch even if main advances while checks run.
Keep production environments restricted to protected main. Review the
[declared resources](infrastructure.mjs), [MXroute adapter](mxroute.mjs)
and [release operations](release.mjs) in the same PR. No local release,
dashboard edits, direct DNS writes or broad forwarding.

1. **check** runs the mail suites, PM type check, Chromium acceptance
   and both off and active `cf` dry runs. No provider credential is used.
   For a workflow new to the default branch, run these same commands by
   Fleet on the PR head before merging. The PM release also calls the
   credential-free check after changes to the shared panel or PM mail
   integration, then compares the public MX records. This post-deployment
   check runs separately from PM publication. It cannot select an
   infrastructure operation or activate mail. Both the check and the
   protected release use `prepare.sh` to make the parent application's
   manifest and Wrangler install visible in the private build directory.
2. **plan** reads the MX records, the security.cab rule inventory and both
   storage policies. Use the `id-mail-plan` environment. Set
   `CLOUDFLARE_ACCOUNT_ID` and prefer a read-only `ID_MAIL_CLOUDFLARE_TOKEN`.
   If the latter is absent, only the plan step may use the existing
   `CLOUDFLARE_API_TOKEN` used by the deployment census. The plan reports
   routing, storage, reader schemas and private Worker identity separately.
   Any failed check fails the plan. No write can inherit the plan's fallback.
   To include the MXroute readback, configure `MXROUTE_SERVER`,
   `MXROUTE_USERNAME` and `MXROUTE_API_KEY`. A skipped MXroute check
   leaves that part unverified. No production job changes a public MX.
3. **bootstrap** uses the separate `id-mail-production` environment.
   Supply the same account ID and a scoped deployment token under the
   same names. Only missing private buckets can be created and locked.
   An existing unsafe bucket or existing Worker blocks first installation.
   The initial Worker has disabled bindings and no trigger. Confirm both
   indefinite locks and complete the separate restore and capacity review.

   **provision-empty** is a separate, explicitly selected first-install
   operation in the same production environment. It uses the repository's
   existing Worker release identity and passes no mail or MXroute secrets.
   It can only run the disabled bootstrap on the verified main revision.
   It requires both relay rules, both buckets and the private Worker to be
   absent and both deployed readers to match. After a partial installation,
   run **plan** and review the inventory before continuing with the scoped
   **bootstrap** operation. The repository credential cannot be selected
   for activation, forwarding, upgrades or access changes.

4. Deploy the two reviewed readers through the existing ID Explorer and
   PM edge GitHub Actions releases. Verify the serving versions. Configure
   the five private Worker secrets above and the two reader secrets below
   on the production environment. A provider review needs both source
   accounts to be exclusive. Confirm a same-name forwarder can coexist
   with local delivery on the actual MXroute service and that it will
   leave domain filtering and catch-all behavior intact. Record a restricted
   evidence ID in each source's `dualDeliveryReview`. The provider may
   change domain-wide filtering for some forward destinations. If any
   result is uncertain, leave forwarding off and retain delivery locally.
5. **activate** validates storage, reviewed sources, grant shapes, both
   reader schemas, service binding and origins. It patches only the named
   reader/writer secrets, uploads the private version and verifies its tag,
   commit and bindings before promotion. It installs the registered
   schedule and the two literal Worker routes. It does not create MXroute
   forwarders. Verify actual polling, both archives, and operator access
   before requesting any external copies.
6. **forward-today** and **forward-com** are distinct operations. Supply
   the three MXroute settings in the production environment. Each checks
   the existing Cloudflare configuration, verifies the reviewed source,
   reads both mailbox and forwarder inventories, and only creates the
   selected missing exact copy. An existing identical rule is a no-op.
   A conflict blocks the operation. Never replace a shared mailbox or
   retry an uncertain write without reading the inventory again.
7. After the first address, prove real external delivery, local retention,
   the matching relay invocation and a single durable notice on each
   surface over at least two polls. Verify an unrelated address and
   previous rejection behavior, current filtering, and unchanged route
   inventories. Repeat for the second address after the first passes.
   Publish only counts or opaque evidence identifiers.
8. **pause** installs a disabled Worker and removes the polling schedule.
   The relay accepts and ignores wakeups during a pause. The mailbox
   original and both archives are preserved. If rollback of forwarding
   itself is needed, remove only the affected new copy in a separately
   reviewed IaC change after comparing the current rule with its original
   state. An existing unrelated alias must never be removed. To suspend
   readers separately, run **suspend-readers** to install an empty catalog grant list.

Monitor missing or failed polls, pending deliveries, extraction requiring
manual review, UID resets, policy expiry, lock changes and mailbox capacity.
Investigate unknown quota or 80% utilization before the spool fills.

## Recover a lost index or original

Keep a restricted recovery inventory of original manifest references and
the SHA-256 of each manifest's exact bytes, independently of the live
index. Include these in restore drills. To repair a missing primary
copy, lost mailbox journal or missing catalog entry, add up to two
objects to the affected source's `restore` array in `MAIL_POLICY`.

Each object supplies the original opaque `ref`, the independently
recorded 64-character lowercase manifest `digest` and an opaque
`review` ID in the same format as the lock reviews. The importer
validates the recovery copy and every original and extracted block,
refuses overwrites, then restores the original priority entry and
retries its notification. This also works during an IMAP outage.
A restore does not advance discovery or grant evidence access.

Check the restored count, both copies, the existing notice ID and any
prior read marks. Remove completed requests. Repeating the same review
does nothing after success. A later incident needs a fresh review ID.
If an existing copy conflicts, preserve both and investigate before
attempting further recovery.

## Show notifications in PM and ID

The two web shells use the same first-party script at
`/private/mail-panel.js`. The script has no secrets and installs **Mail
notifications** only after its own origin accepts an authenticated POST
to `/private/mail-notifications`. The panel lists retained email receipts
only. It shares explicit read marks with the account inbox. It has no
right to see evidence, change access or act on a case.

### Reader configuration

1. Use a verified direct Launchpad account with its own primary namespace.
   Verify the same person's PM owner identity against PM's configured
   sign-in issuer. Record its exact issuer **name** and verified subject
   in the restricted inventory. Never infer this mapping from email text
   or accept a browser-supplied account ID.
2. Set `MAIL_NOTIFICATION_GRANTS` on `id-launchpad` to a JSON array. Each
   row has exactly `actor` (the ID person ID), `issuer` (the PM issuer
   name), `subject` (the PM subject), and `expiresAt` (Unix milliseconds).
   No two rows may share an actor or an issuer and subject pair.
   Set `RUN_ISSUER_ORIGIN` to the exact deployed HTTPS Launchpad origin.
   Missing, ambiguous or expired grants fail closed. Replace the array
   with `[]` using **suspend-readers** to suspend every reader. The importer roster is separate.
3. Install an independent random `MAIL_PM_READER_TOKEN` on the PM edge
   and ID Launchpad through the protected release mechanism. Use 32 to
   512 printable non-space ASCII characters. Never reuse the receipt
   writer key. The console's regular deployment has the `ID_LAUNCHPAD`
   service binding. Both PM configurations declare the same target.
   Verify the binding on the deployed version. Neither mailbox credentials nor browser cookies
   travel between these services.
4. On Fleet run the parent mail tests, the standalone
   `node --experimental-transform-types test/mail-panel-browser.mjs`
   with `CHROME_BIN` set and the console's
   `bun test test/mail-notifications.test.ts`. Deploy ID before PM.
   Sign in separately on each origin. Verify an ordinary account sees
   no panel and cannot list or mark a notification.

### Prove delivery

Match the external test message's unique reference and Message-ID to
the actual retained original in the authorized evidence viewer.
Confirm the exact recipient on the retained manifest. Use the opaque
delivery reference to locate the notification in each authenticated
response and compare its ID with both visible panels. Reload both
panels after another collection cycle and confirm one notice per
delivery. Marking the test notice read on one surface should change the
other after refresh. Restore its previous read state. Do not publish
the message, headers, identity mapping or credentials in issue evidence.
A sent message, successful Worker upload, catalog insert or simulated
inbox alone does not establish this result.
