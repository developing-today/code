# Primary namespace registry

The Launchpad account authority creates an immutable genesis and a signed
claim for each authenticated account before issuing its first session.
Returning sign-ins reuse both records. Active pre-registry sessions provision
on their first authenticated lookup or bind. A switched session retains a
separate private primary for each proven ID. Save-only credentials and
guests cannot claim a namespace.

The stable namespace ID is the graph descriptor ID of a canonical
`id.namespace.genesis/v1` record file. Its compact UTF-8 JSON contains the
schema, the home account authority's Ed25519 public key, the founding public
account ID and the primary discriminator. This includes the home and creator
in the commitment. A spelling, current owner and lifecycle state are mutable
facts outside the genesis. Primary spellings are the full public ID and are
permanent. ID rows cannot be recycled. Claims, delegation, transfers,
disputes and federation have separate policy slices.

The `id.namespace.claim/v1` record commits to the genesis ID, actor,
authority, raw and normalized spelling, class and timestamp. The account
authority signs this event after authentication using the dedicated,
persistent key held inside the account Durable Object. Its domain-separated
Ed25519 receipt attests automatic primary assignment by the server. It
makes no assertion of a separate signature by the account holder. Passkeys
and Google accounts do not supply a common user signing key. A verifier must
pin the trusted home key independently. A caller-provided key or an imported
graph file cannot authorize a claim. Restoring an existing registry requires
its original signing material. Missing or mismatched material blocks new
enrollment before an immutable claim can be written under a different home.

The private account registry retains the graph records until public use.
An authenticated public bind projects only its unlisted genesis and public
receipt to the names shard. No email, session, credential, device proof or
account link is copied. The public graph has no registry enumeration route.
Existing public-ID rows are moved into the stable root in the projection
transaction. The public API accepts `u-<hex>/path` or
`content/raw-blake3-256.<hex>/path` and returns the current display name
alongside the stable ID and claim graph ID. A name target still must exist
on the public graph. Private surfaces require their own authority checks.

Operator checkpoint writers use the same persistent catalog identity
through the private `STORE` binding. The catalog issues the operator's
primary receipt only for the configured ledger unit, operator and authority.
The checkpoint adapter only accepts the unit's exact ledger path. The
account receipt attests namespace assignment. Verification of the signed
checkpoint and operator policy belongs to the ledger before binding.

## Pre-registry accounts and names

The two maintenance functions in `src/namespace-backfill.mjs` take the
catalog's private `PublisherAccounts` instance. They have no public HTTP
entry point or automatic startup hook. Both reuse the existing account signer.
A missing signer stops enrollment. Timestamps record the actual assignment
of the primary, without inferring when an older account was created.

- Call `backfillPrimaryNamespaces(accounts, limit)` until `done`. Each call
  reads up to 32 rows (16 by default) from one account source. A private
  checkpoint captures each source's last row number and upper bound. A
  replay after interruption reuses the original signed receipts. Evidence
  comes from registered passkeys, Google sign-ins, reciprocal ID links,
  directly issued publisher tokens and unexpired sessions. No account
  list or identity evidence leaves the catalog. A device key with no
  remaining record has no central inventory. Its next verified sign-in
  still enrolls it.
- Call `backfillLegacyPrimary(accounts, env)` on the initialized names shard
  until `done`. Pre-registry public name writes required the signed-in
  account's own public ID. Each call projects at most one such owner as
  unlisted and moves its existing bindings atomically, subject to the
  original per-owner limit. The remaining public-ID rows are the work
  queue. A failed batch leaves the old spelling readable and retryable.
  Other public objects, private records and invited publisher IDs never
  qualify an account for projection.

### Checking retained enrollment

Before and after a window, call `await inventoryPrimaryNamespaces(accounts, limit)`
inside the private catalog. The helper reads the first 16 rows of each retained
source by default (limit 1–32), with one extra row to detect truncation. When
`complete` is false, all counts describe only the sampled prefixes. Even a
complete scan excludes accounts without retained evidence and owners known
only from public names.

Compare `scanned` and `eligibleRows` with `uniqueAccounts` to distinguish
duplicate evidence from distinct principals. Each principal contributes once
to `verified`, `missing`, `invalid` or `unverified`. A missing or malformed
public verification key sets `homeAvailable` to false and leaves existing
receipts unverified. A public key alone cannot confirm signing readiness.
The check never opens the signing key, creates accounts
or advances migration progress. Retry from the beginning after an interruption
or a change to the verification key. Keep these aggregate counts private.

When the prefix is truncated, use `for await (const counts of
scanPrimaryEvidence(accounts, limit))` inside the private catalog. Each
step checks at most 32 rows from one source and returns cumulative counts.
The final step sets `complete` when all captured source ranges have been
read. These totals count evidence rows. Multiple retained credentials can
reference the same account. Never add page totals or interpret them as a
count of distinct accounts. A missing home, missing or invalid evidence,
or an interrupted walk cannot establish verified enrollment.

Run the walk on a quiescent catalog or an authorized consistent copy.
It freezes expiry evaluation and upper row numbers at the start. It does
not hold a database snapshot between steps, so repeat the walk after
changes or interruption. It never advances the enrollment checkpoint,
returns an actor list, or authorizes a migration.

### Scheduled migration window

The Launchpad release exports the Worker scheduled handler. The checked-in
deployment has no migration schedule or activation variable. For an authorized
migration window, verify the existing catalog signer and initialized names
shard first. Set `PRIMARY_NAMESPACE_MIGRATION=primary-v1` and add the Cron
Trigger `*/5 * * * *` to the target Worker. Disabling either stops new work.
Retain the normal release bindings. This does not consume the shared cleanup
alarm or install a polling loop in an app session.

Each tick addresses only the catalog through the private STORE binding.
It advances one page of at most 16 retained account records or one existing
public spelling. A repeated or older completed tick cannot advance the next
page. Failed work resumes from the durable checkpoint. The names phase can
also resume after a committed projection whose acknowledgment was lost.
If the signer is missing or a binding fails validation, restore the original
authority or reconcile the affected evidence before retrying. Never clear a
checkpoint as a substitute for repairing the underlying record.

A successful tick reports only the task and completion bit. When `done` is
true remove the trigger and activation variable. Further deliveries leave the
terminal checkpoint in place and perform no D1 query. Private enrollment
evidence stays inside the account catalog.

### Verify before reporting completion

New maintenance windows finish with a separate verification pass. The
catalog fixes the public home, observation time and last row of each
retained source after the last legacy name move. Each tick then checks
up to 16 rows from one source. It also walks the primary receipts so a
legacy owner with no remaining sign-in is still checked. The checkpoint
holds source names, numeric ranges, time and the public home key. It
contains no list of accounts.

An absent receipt, an invalid signature or a changed home pauses the
window. Restore the original authority or reconcile the affected account
through its approved enrollment path. The same page is retried, including
after restart. A retry never signs for an account as part of verification.
No D1 access is needed once verification starts. The check does not reopen
an already completed migration or activate the schedule. Keep the inventory
quiescent during the pass. Each observation uses the captured bounds and
expiry time, with no database snapshot held across scheduled ticks.
