# Design: hosted ID Explorer as a multi-tenant service

Fixes #20766. Parent programme: #2056. Phase 1: PR #20765 (`pkgs/id-explorer`).

## Request and intent

Phase 1 runs the stock `id --features web` interface single-tenant in one
Cloudflare Container behind the `id-explorer` Worker, gated by Cloudflare
Access (owner email only) and a bearer token the Worker presents to the
container. Its `/data` is ephemeral. Drew's product spec (2026-12-07) sets the
target:

- all data partitioned by user ID;
- a new browser gets a random identity held in a cookie (anonymous-first);
- anyone can read all PUBLIC id items;
- each user gets PRIVATE storage up to 20 GB;
- accounts can be merged (anonymous cookie account into a signed-in one);
- SSO attaches to accounts, Google first, other providers later.

This record picks a direction for each point #20766 lists, with its
trade-offs, and names the migration from phase 1 at the same URL. It is a
design gate only: no code lands with it.

## Inputs this design builds on (not re-decided here)

- Hosted tenancy architecture: `doc/2026-11-17T16-55-00Z_design_hosted-tenancy-architecture/`.
  Three planes; the central tenancy DB holds account, binding
  (`binding_id`, `iroh_id`), tenant DB, role grants, peer policy, publish
  records and credentials; content, keys and tokens are never central.
- The hosted backstop worker, `pkgs/id/hosted-worker/`: per-tenant `UserDO`
  with R2 blobs and an enforced `USER_CEILING_BYTES` (fails closed when
  misconfigured); the signed-object bridge (`/v1/bridge/*`) whose native
  client is `crates/id-sync/src/bridge.rs` + `bridge_http.rs`; export,
  migration fence and tenant transfer; the public plane
  (`public-plane-do.ts`, `publish-index.ts`, `publication.ts`); front-door
  caller authentication (`front-door-auth.ts`), which resolves the binding
  from the caller credential and never from client headers.
- SSO relying party: `doc/2026-11-24T04-50-00Z_design_sso-relying-party-9086/`
  (identity_link table, linking needs a session on the account plus proof of
  the new door, last-door guard, first-link gated by an allowlist).
- IdP linking policy and merge audit:
  `doc/2026-11-24T01-28-40Z_design_idp-linking-policy/`,
  `doc/2026-11-24T09-10-00Z_design_account-merge-uniqueness-13975/`
  (merge leaves a `merged_into` shell; identity links repoint; history is
  never rewritten; no data lost; user picks the primary).
- Store visibility: `crates/id-store/src/read_authority.rs` (object, then
  user default, then server config, then public) and writer sets
  (`crates/id-store/src/idset`).

## 1. Tenancy model

**Options.**

1. One shared `id` node, per-user partitions inside it.
2. One `id` node identity per user, each with its own store.
3. A service layer in front of per-user stores.

**Chosen: one id identity per account, durable store in the existing tenant
plane, containers as stateless caches.**

- Each Explorer account maps 1:1 to a hosted-plane binding (`binding_id`,
  `iroh_id`). The account's id identity is that binding's key, so every
  item a user writes is signed by and addressed under their own identity,
  exactly as on a self-hosted node. Nothing in item addressing changes.
- The durable copy lives in the binding's `UserDO` + R2, written through the
  signed-object bridge. This reuses the quota, export, transfer and fence
  machinery that already exists and is tested, instead of building storage
  into the container.
- The Worker routes an authenticated request to a container instance keyed
  by `binding_id` (`getContainer(env, binding_id)`), running stock `id`
  with that account's identity. On start it hydrates from the bridge; on
  write it pushes through the bridge. The container disk stays ephemeral
  and may be evicted at any time (`sleepAfter`), because the bridge copy is
  authoritative.
- iroh: the hosted node for an account dials out as that account's
  `iroh_id`, so a user's own devices can sync with it as one more peer
  (the peer principle). Inbound iroh to a sleeping container is not
  promised; devices sync through the bridge when the container is asleep.

**Trade-offs.** Per-account containers cost a cold start (seconds) on the
first request after sleep, and many idle accounts cost nothing. A shared
node (option 1) would start warm but would put every tenant's keys and
data in one process and need a partition layer id does not have; that is
the isolation failure the tenancy architecture rules out. A thin service
layer (option 3) is what the Worker already is; making it larger would
re-implement `id`'s web UI. If cold starts prove too slow, the fallback is
a small warm pool keyed by recently active accounts, not a shared node.

## 2. Anonymous-first identity

**Chosen: a server-minted anonymous account with a custodial key, held by
an opaque cookie session.**

- A browser with no session that does anything beyond reading public items
  gets a new account of kind `anonymous`: the Worker mints a binding and an
  identity key, wraps the key under a server KEK, and stores the wrapped key
  with the binding's credentials (never in the central DB, per the
  never-central list). Reading public items needs no account at all, so
  crawlers and drive-by visitors do not mint accounts.
- The cookie holds only a random session id (`HttpOnly`, `Secure`,
  `SameSite=Lax`, host-only). It is not the key and not the account id.
  Sessions rotate on privilege change (SSO attach, merge).
- Anonymous accounts get a small quota (proposed 100 MB, a config value)
  and are garbage-collected after a period with no session use and no SSO
  attached (proposed 30 days). The UI says so plainly.
- Losing the cookie loses an anonymous account. The UI offers two ways to
  keep it: attach SSO (section 5), or download a passphrase-wrapped key
  backup (the existing `backup.rs` format; the server never sees the
  passphrase) that can be re-imported later.

**Trade-offs.** A client-held key (WebCrypto, non-extractable) would mean
the server never holds anonymous keys, but the stock `id` node signs
server-side, and a browser-only key would need a signing round-trip
protocol id does not have. Custodial keys for anonymous accounts are an
explicit, documented exception scoped to the hosted Explorer; accounts
that attach SSO can later move to user-held keys through the existing
export and transfer path. GC means anonymous data is not forever; that is
the intended cost of anonymity.

## 3. Public and private items, quota, durable bytes

**Chosen: reuse id's read authority unchanged, with the hosted server
config defaulting to private.**

- Private: items readable only by their owner identity (and writer sets
  the owner grants). Stored in the owner's `UserDO`/R2.
- Public: items whose read authority resolves to public. Publishing goes
  through the existing public plane (`publication.ts`, `public-plane-do.ts`,
  `publish-index.ts`), which serves them to anyone, with no account.
  "Anyone can access all PUBLIC id items" is then a property of the public
  plane, not of any tenant container.
- Server-config default for the hosted Explorer is private, so an item
  with no explicit setting never leaks. This default is Drew's call; the
  record proposes private.
- Groups: id's writer sets already express shared access between
  identities; they are kept as is. Shared-with-a-group items count against
  the owner's quota.
- Quota: 20 GB is the `USER_CEILING_BYTES` of a signed-in account's
  `UserDO`, enforced at write time by the DO (already fails closed).
  Published bytes count against the publisher while they are owned, so
  publishing is not a quota escape. The container's local disk is a cache
  and is not quota.

**Trade-offs.** Enforcing at the DO means a write can be refused after the
user has typed it in the UI; the UI must surface the refusal and current
usage (the DO already reports it). Counting published bytes against the
publisher is stricter than a separate public pool but keeps one meter.

## 4. Account merge

**Chosen: merge by trust, not by re-signing.** Direction: the user signs
in to the target (normally SSO) account while the anonymous session is
still live; both sessions together authorise the merge (the two-session
rule of #13975). The user picks the primary.

- Identity: the secondary's id identity is added to the primary's writer
  set, so every item it signed stays valid and attributable, and nothing
  is re-signed. The secondary account becomes a `merged_into` shell, as in
  the #13975 audit, and its old session ids resolve through the pointer.
- Private items: moved from the secondary's tenant to the primary's with
  the existing verified tenant transfer (export, import, fence). If the
  move would put the primary over quota, the merge is refused before any
  byte moves and the UI shows how much to free.
- Conflicts: when both accounts hold items under the same name, both are
  kept and the secondary's is suffixed; nothing is dropped (Drew's
  "no data is lost"). Per-attribute profile choices (picture, summary)
  follow the #13975 per-attribute rule.
- Public items of the secondary stay published and stay attributed to its
  identity, which the primary now controls through the writer set. The
  publish records are repointed to the primary account so they count
  against its quota and it can unpublish them.
- The secondary's custodial key is destroyed after the transfer commits,
  unless the user exported a backup; future writes come from the primary.

**Trade-offs.** Keeping the old identity in a writer set means the merged
account permanently shows two signing identities. Re-signing would hide
that but would break every reference and signature others hold. Refusing
over-quota merges is blunt but keeps the ceiling an invariant.

## 5. SSO attach and the browser session

**Chosen: the hosted Explorer is a relying party of the SSO design in
`doc/2026-11-24T04-50-00Z_design_sso-relying-party-9086/`.**

- Google OIDC first, through the same relying-party flow; other providers
  plug in behind the same identity_link table.
- Attaching SSO to an anonymous account is that account's first
  identity_link. It needs the live session plus a fresh OIDC proof, and it
  must pass the provider's enrollment gate. In phase 2 that gate is the
  existing Drew-controlled allowlist; opening sign-up to the public is a
  separate decision for Drew, recorded here as an open gate, not decided.
- Signing in with an SSO identity already linked to another account does
  not silently merge: it offers the merge flow of section 4.
- Session model: the same opaque cookie session as anonymous accounts,
  upgraded on attach (rotated id). The Worker resolves session to binding
  server-side and routes; no client header names a binding (the
  front-door-auth rule). CSRF protection on state-changing routes by
  `SameSite` plus a per-session token on forms.
- The last-door guard applies: an account cannot unlink its only SSO door
  while it holds more than the anonymous quota.

**Trade-offs.** Gating enrollment on an allowlist means "anyone can sign
in" is not true at launch; anonymous use and public reads still are. A
separate Explorer-only login would launch sooner but would fork the
identity model the rest of the programme depends on.

## 6. Exposure

- Phase 1 stays behind Cloudflare Access plus the container bearer token
  until phase 2 passes its verification below. No partial opening.
- Phase 2 removes Access from the Explorer hostname and replaces it with
  the account system: public reads open; everything else needs a session;
  per-session request caps reuse `USER_REQUEST_CEILING`; anonymous account
  minting is rate-limited per client address.
- Per-account containers receive the account identity only through the
  Worker; the bearer-token gate between Worker and container stays, now
  minted per container.

## 7. Migration from phase 1 at the same URL

Phase 1 holds no durable state (verified: `/data` does not survive a
restart), so there is nothing to migrate.

1. Build phase 2 as a new deployment of the same Worker name `id-explorer`,
   with the per-binding container class and the bridge and public-plane
   bindings, behind the same Access policy.
2. Verify it under Access (below).
3. Swap: one `wrangler deploy` replaces the Worker version; the single
   `main` container instance is no longer routed and sleeps out. The URL
   does not change.
4. Remove the Access application from the hostname as a separate,
   reversible step after the swap is healthy.
5. Rollback: redeploy the phase-1 Worker version and restore the Access
   policy; no data to reconcile, because phase-2 data lives in the tenant
   plane, not in the Worker.

## Build slices this gates

1. Worker routing by session to per-binding containers, Access still on.
2. Container hydrate and write-through over the bridge.
3. Anonymous account minting, custodial key wrap, cookie session, GC.
4. Public reads through the public plane, private default.
5. Google SSO attach through the #9086 relying party.
6. Merge flow over tenant transfer and writer sets.
7. Exposure swap (section 7).

## Decisions left to Drew

- Server-config default visibility (proposed private).
- Anonymous quota and GC window (proposed 100 MB, 30 days).
- When public SSO enrollment opens, beyond the allowlist.

## Verified when

- Two browsers with separate cookies each write a private item; neither
  can read the other's, and both can read an item either published.
- A container is killed between a write and a read; the item is still
  there (bridge copy is authoritative).
- A write that would cross the account's ceiling is refused by the DO and
  the UI shows the refusal.
- An anonymous account with items is merged into an SSO account; every
  item is present on the primary, old signatures still verify, and the
  anonymous session resolves to the primary.
- After the phase-2 deploy the same URL serves the new Worker, and a
  rollback deploy restores phase 1.
