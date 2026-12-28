# Private score competitions

The host can call the existing score verifier on a stored run with an operator-selected competition and input setup. An operator may also register it on a private catalog. It never sends evidence to a graph, writes a public score or confers permission to publish.

```js
const competition = scoreBoards({ profiles, current, read, strengthen });
const { result } = await verifyScore(stored, env, {
  owner,
  witness,
  receivedAt,
  competition,
  inputSetup: "keyboard/v1",
});
const defaults = await competition.standings(env, receipts, "trio-drop");
const variant = await competition.standings(env, receipts, "trio-drop", boardId);
```

Only the trusted host supplies the context, installed validators, issuer and callbacks. Never take a player-supplied run as the stored run or a client hint as its witnessed input setup. The host supplies the complete authorized receipt set for the requested scope, including any applicable visibility and moderation filters. This implementation accepts at most 512 candidates and 64 registered profiles. Oversized sets fail instead of producing a partial rank.

## Release and comparison policy

Each profile names an approved `release` by app ID, version, build and validator SHA-256, revision and ABI. It supplies a versioned `rules` ID, `mode`, exact default settings in `defaults`, versioned default `input` ID, `graph` requirements and `protection`. Match the validator's exact `scoringPolicy` if present. Set `publishedDefault` only for approved defaults. At most one profile per game selects the default display using `primary`.

Release identity stays in the competition key unless an approved published default explicitly opts in to `compatibility: { adapter: "equal-points/v1", id: "blocks/v1" }`. That identity adapter compares points directly. Versions can share the key only with identical comparison IDs, rules, mode, scoring policy, non-version settings, input setup and sorted dependency roles and byte hashes. Never declare equal points across incompatible scoring systems. Changed dependencies, settings or controls select a separate release-specific board, retrievable only by its ID. Individual inputs, seeds and alias binding IDs stay out of the board key.

## Evidence and revocation

Each graph requirement is `{ role, args, ref }`. The role names one required read. The arguments are the exact guest query and the ref is the default raw BLAKE3 digest. Up to 16 unique scalar reads are supported. Repeated roles, missing replies, other effects and unrecognized requests are ineligible.

The host's `read` retrieves the recorded object from verified server-controlled storage using release, owner, run, role, query and frame positions. It receives no uploaded result bytes. Supply `bytes` and the recorded `encoding`, plus the canonical `file` for a descriptor and the immutable `binding`, `version` and `via` for a name. Never resolve a current name. The verifier reconstructs the answer, checks the transcript and signs the observed object IDs, bindings and content hashes. Rebinding to equivalent bytes preserves a board. Changed named content selects a different one.

The synchronous `current` policy must explicitly authorize the release, input setup, dependencies and any attestation for that owner and run. Check retractions on every call. A false verdict prevents use. Eligibility is checked before reads, at issuance and after asynchronous work, including at each ranking. Missing proof or a failed signature cannot be rescued by an old cached result.

Set the four `protection` booleans explicitly. Operator designation (`designated`) and an approved publisher request (`publisherRequested` with `approved`) cover the game. A `featured` official board covers all eligible versions in its class. Each trigger requires both a valid live witness and a further server check. The host's `strengthen` must verify game-specific evidence, such as a server-dealt seed, and return its 64-character lowercase SHA-256 receipt ID. Absent evidence fails closed. Live timing alone cannot establish human play.

Competition runs require existing private-archive and public-graph consent with permanent replication off. The signed `id.score.board/v1` result is separate from legacy receipt rows. An ordinary score request cannot use unverified graph replies. No live deployment or automatic registration is included.

## Private catalog integration

The catalog operator can opt a private issuer into the public standings API of that host. No bindings are enabled by default. Construct one binding per catalog actor with that actor's SQLite storage and the same issuer as its signing service. Keep it across requests so deletion and verification share an epoch.

```js
env.PRIVATE_SCORE_HOST = privateScoreHost({ competition, issuer, storage, inputSetup });
```

Every registered app needs one primary board. The synchronous `inputSetup({ owner, runId, appId, buildSha256 })` callback looks up the server-observed configuration. A missing or unrecognized token cannot authorize replay. Requests to start an enrolled game must explicitly set both consent flags. All submissions still pass through the stored owner bundle, generation check and normal replay engine. The verifier does not accept a board, graph response authority, input configuration or result from the request. With archived validators, both approval and continued availability of the pinned descriptor are required. The board only admits graph effects independently checked against the recorded server objects.

Read `/try/league/api?scope=trio-drop` for the primary competition. Supply `&board=<64 lowercase hex digits>` to select a different one. Even `cohort=all` selects only the chosen board. Verified and audited filters, release and time windows, viewer rank, pagination, follows, moderation and withdrawals use that same selection. A public row contains no transcript, graph bindings, settings or receipt. Private results do not enter D1, graph actions, permanent replication or legacy aggregate caches. If a signature or dependency is withdrawn, the next read re-evaluates it. The owner may still inspect the original historical run.

The catalog holds a private SQL projection keyed by issuer, owner and run. Verification retries are idempotent. Deletion and quota eviction retire the projection. A read checks at most 512 receipts totaling up to 4 MiB, with a 64 KiB per-receipt limit. Exceeding the read bound fails the query. Any change to the selected rows or visibility during verification requires a new read.

Run `node --experimental-transform-types --test test/score-host.test.mjs test/score-boards.test.mjs` under Node 24. Set `ID_ARCHIVED_BOARD=1` to require the historical registry integration test explicitly. With the classic and combo scoring adapters present, point `ID_EARLIER_BRICKS_WASM` and `ID_BRICKS_WASM` at the first-party Bricks guests built from `7c22207c7d58` and `bc149e7c4a89` respectively to exercise both run and league routes. These are private test descriptors assembled for this check.

## Signed scorebook pages

The online scorebook sends a fresh random challenge on each standings read. An enrolled catalog signs the requested path and filters, the challenge and the canonical digest of the public page. It checks the page again after signing. A changed selection, rank, viewer window, page or signature fails verification. The browser uses the active issuer's existing public keys. Private competition receipts, legacy replay receipts and standings pages have distinct signed formats.

The scorebook displays server ranks across compatible releases. The optional Board ID field selects altered or non-primary settings explicitly. Navigation replaces a signed page so a previously withdrawn result does not survive in appended rows. Eligible offline runs use the same verified tier with an offline replay label. They cannot receive live trust. The public display offers no link to private replay evidence.

Set `ID_BOARD_BROWSER=1` with Playwright Chromium available and run `node --experimental-transform-types --test test/score-host.test.mjs` for the mobile-width scorebook integration.

## Retaining the evidence behind a signed board

A competition using the graph archive sets `profile.custody` to the operator's
pinned `{ app, manifest, binding, scope, policy }`. The app is the catalog
UUID of the exact named release. These pins are part of the signed scoring
policy. Use `custody: rankCustody(resolve)` from `src/rank-custody.mjs` in
the trusted `scoreBoards` configuration. A profile with pins requires the
adapter. A competition without pins stays private and supplies no proof of
durable graph storage.

The operator supplies `resolve({ owner, runId, release, ledger, effects, closure })`.
Return `{ id, publication, host }` for an approved named release and its
existing rank-purpose archive. Resolve the exact owner and run on the
server. Only the first call, with no closure ID, may stage a new record.
Check consent and eligibility for every object before retaining it. Use
the ledger descriptor and bytes supplied by the adapter for the signed
upload. They commit to the claims before signing, including the transcript
digest, result, release, policy, attestation and effect positions. Keep the
original transcript in its separate authorized store. No raw input is
included in the 64-byte commitment.

Use the public closure verifier's existing `rank` plan, with the approved
validator digest and every consumed effect descriptor. The server resolves
the recorded binding independently. An unrelated object with a different
descriptor cannot replace a requested file. A supplied closure ID requires
read-only lookup. Never rebuild missing evidence from a player or peer on
that path. Both signature completion and each standings read reopen
the exact retained record. The host must invalidate the policy revision on
access or availability changes, including during an asynchronous operation.
An unverified result cannot suppress another eligible score.
