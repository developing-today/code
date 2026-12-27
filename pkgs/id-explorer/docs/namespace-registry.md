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
catalog's private `PublisherAccounts` instance. They have no HTTP entry
point or automatic startup hook. Both reuse the existing account signer.
A missing signer stops enrollment. Timestamps record the actual assignment
of the primary, without inferring when an older account was created.

* Call `backfillPrimaryNamespaces(accounts, limit)` until `done`. Each call
  reads up to 32 rows (16 by default) from one account source. A private
  checkpoint captures each source's last row number and upper bound. A
  replay after interruption reuses the original signed receipts. Evidence
  comes from registered passkeys, Google sign-ins, reciprocal ID links,
  directly issued publisher tokens and unexpired sessions. No account
  list or identity evidence leaves the catalog. A device key with no
  remaining record has no central inventory. Its next verified sign-in
  still enrolls it.
* Call `backfillLegacyPrimary(accounts, env)` on the initialized names shard
  until `done`. Pre-registry public name writes required the signed-in
  account's own public ID. Each call projects at most one such owner as
  unlisted and moves its existing bindings atomically, subject to the
  original per-owner limit. The remaining public-ID rows are the work
  queue. A failed batch leaves the old spelling readable and retryable.
  Other public objects, private records and invited publisher IDs never
  qualify an account for projection.
