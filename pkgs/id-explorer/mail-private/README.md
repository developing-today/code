# Private mail intake for ID

The [Worker configuration](cloudflare.config.ts) uses the `cf` dependency
pinned in [ID Explorer](../package.json). It declares no public domain,
preview URL, workers.dev URL or trigger. `MAIL_ENABLED` is `off`.
The [scheduled handler](../src/mail/worker.mjs) imports only the two
dedicated MXroute accounts. Its HTTP handler always returns 404.

## Provision the private bindings

Keep MXroute receiving all mail for both domains. Leave DNS, forwarding,
catch-alls, filters, outbound mail and unrelated mailboxes unchanged.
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
      "quarantineReviewed": true
    },
    {
      "address": "dmca@developing-today.com",
      "hostname": "replace.invalid",
      "mailbox": "replace-com",
      "folders": ["INBOX", "Junk"],
      "exclusive": true,
      "variants": false,
      "quarantineReviewed": true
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

## Verify and activate

1. On Fleet, install the parent package dependencies without credentials.
   From `pkgs/id-explorer`, run `node --experimental-transform-types --test test/mail-*.test.mjs`.
   The offline configuration test uses the parser from the pinned
   `cf` package and bundles the real Worker without creating a version.
   Confirm that the private account host has a binding to `Mailbox` in
   `id-mail-intake` and its own session and evidence access checks.
2. Bootstrap the private Worker with its SQLite namespace, off and without
   triggers. Use the protected release process. For subsequent versions,
   use the pinned `cf workers versions create` flow with the five secrets
   supplied by a restricted temporary `--secrets-file`. Inspect the
   version and its bindings before promoting the exact version ID with
   `cf workers deployments create`. Keep the previous disabled version
   available. Check that the authenticated PM and ID operator sessions
   can read the same private priority inbox.
3. Recheck the provider and DNS inventory for drift. In the reviewed
   activation change, set `MAIL_ENABLED` to `read-only-v1`, add
   `triggers` to the import from `cf/config` and set the Worker
   `triggers` field to `[triggers.scheduled({ schedule: "*/2 * * * *" })]`.
   Register the two-minute UTC schedule on
   [Surface 7](../../../doc/fleet-schedule-registry.md) in that change.
   Promote the reviewed version first. Apply the schedule separately with
   `cf workers triggers deploy` and verify the installed trigger.
4. Verify controlled public deliveries to both addresses, including an
   attachment. Check both archives, one priority notification per delivery,
   shared read marks and denied access for ordinary users. Confirm that
   the next poll produces no duplicate. Recheck unaffected delivery and
   refusal controls. Report counts and opaque evidence IDs only.
5. Monitor failed or missing polls, retries, pending deliveries, manual
   extraction, UID resets, policy expiry, lock changes and mailbox capacity.
   Investigate unknown quota or 80% utilization before the spool fills.
   To pause, remove the trigger, restore the disabled version and update
   the registry. Preserve the spools, journal, evidence and pending receipts.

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
   with `[]` to suspend every reader. The importer roster is separate.
3. Install an independent random `MAIL_PM_READER_TOKEN` on the PM edge
   and ID Launchpad through the protected release mechanism. Use 32 to
   512 printable non-space ASCII characters. Never reuse the receipt
   writer key. The console's regular deployment has the `ID_LAUNCHPAD`
   service binding. For the alternative cf release, set
   `PM_MAIL_NOTICES=on` while building the version and provide the
   reader token through its secret bindings. Verify the binding on the
   deployed version. Neither mailbox credentials nor browser cookies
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
