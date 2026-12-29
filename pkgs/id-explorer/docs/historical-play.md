# Playing a retained first-party release in private

`historicalPlayer` accepts an offline first-party archive from the host. Each entry pairs a precompiled, import-free WebAssembly module with its verified release evidence. This is the same shape as the entries produced by `prepareScoreHistory`. The host must check the module digest, runtime compatibility and approval when assembling the inventory. A transcript cannot supply an entry. Neither method loads code or falls back to a newer build.

For file object IDs the optional `descriptors` array supplies retained file descriptors from authenticated local inventory. The player computes each graph ID, then checks both the answer’s raw byte hash and its length against the matching descriptor. Reading this array never resolves a name or fetches missing evidence. The host must check eligibility for the requested object and its content digest.

Call `exact(text)` on an `exportRunJson` string to check a completed run. The player verifies the envelope, selects the exact app, version and build, validates recorded graph replies, then applies the frames with strict effect and clock checks. It never calls a graph reader. Missing evidence produces `incomplete`. Quarantine produces `inspection-only` and the original transcript remains available without executing the guest.

Call `play(text, seed)` to start another session from the same build and initial settings. The seed is an unsigned 64-bit bigint and defaults to zero. The first screen is available as `initial`. Await one `input(text)` or `tick(milliseconds)` at a time. Display `viewText` as inert text and show the returned `decisions` alongside it. Each result includes a retraction flag. Await `end()` to receive a new verified private transcript. The player never stores it, publishes it, or submits a score. Any retention requires separate consent.

## Host responsibilities

The host supplies the following trusted functions outside the transcript.

- `local({ release, source, read })` synchronously checks the viewer's eligibility and the safety and availability of locally held evidence. The source identifies the run and its export SHA-256. A null read asks about the release. For each read, check the original request and content digest against authenticated local inventory, including the recorded name association. Never look up a current name here. Return `active`, `local-retracted` for a retracted object explicitly safe for local use, or `quarantined` for inspection only. Other responses deny use.
- `allow({ release, source, runId, request, tier, reader })` checks the current user's permission for this new run, request, tier and reader ID. Only literal true permits a read. This check runs before reads, after asynchronous work and before returning results. A session using locally permitted retracted content can use only recorded answers.
- `adapter` and `current` are optional trusted readers with a versioned `id` such as `wardrobe/v1` and an async `read(args, release)` method. The adapter must explicitly support the release and requested data format. Each reader must restrict access to the authorized scope, bound its work and return an authenticated `{ answer, binding }`. For names, the binding is the immutable graph ID for that decision. For a content or file request it equals the requested graph ID, even when the returned byte hash differs. Current readers cannot relabel cached offline answers as current.

New historical sessions support the player's scalar `graph.get` by name, raw content hash or file descriptor ID. Each matching recorded answer is consumed once, in issue order. A new request or recorded `not_found` or `unavailable` result can use a compatible reader. Only an absent adapter or an explicit null result allows a current reader. Denials, changed immutable hashes, bad bindings, unsupported capabilities and missing effect frames halt the session. The new start frame identifies the source transcript and release. Each result frame carries the complete answer and its provenance, including the fallback reason and reader or original completion. These records describe local playback and confer no score authority.

## Exact replay of retained pages

A private host can opt `exact(text)` into checking recorded page queries.
Supply a synchronous `retainedPages({ release, source })` lookup keyed by
the authenticated release, run ID and export digest. Return null for a run
without a page journal. Otherwise return the original `createPageSession`
options with fresh authorization, the retained `replay` events and their
independent `replayRef`. Use only locally held snapshots in `resolve`.
The host must check current classification and membership in `visible`.
See [verified graph reads](large-read.md) for the binding and budget rules.

The checker validates ordered IDs and continuation cursors against the
journal before running the archived module. Missing evidence, a changed
build, a revoked grant or an extra answer prevents verification. Page
queries remain unavailable to new sessions and score submission. Set
`ID_GRAPH_PAGES_WEB` to the compiled web fixture to exercise three pages
in both the standalone and authenticated owner tests.

## Verification

Run `node --test test/historical-play.test.mjs` with Node 24. For the signed boot pack and offline Chromium check, stage an owned Checklist player with its catalog and run `ID_HISTORICAL_BROWSER=1 ID_OWNED_PLAYER=/path/to/player node --test test/boot-checklist-proof.mjs` with the package dependencies and Playwright Chromium available.

## Opening an owner's stored run

The private catalog can install an actor-local binding once with `privateHistoryHost` from `src/history-routes.mjs`. Supply the configured `issuer`, that catalog's `PublisherAccounts`, synchronous `authorize`, `recorded` and `allow` callbacks, and any server-controlled descriptors or versioned adapter and current reader. Use the resulting token as `env.PRIVATE_HISTORY`. The issuer must match `RUN_ISSUER` and the request origin. Install the frozen archive prepared by the first-party builder as `RUN_VALIDATOR_HISTORY`. No release configuration enables this automatically.

- `authorize({ owner, sourceId, release, read, source })` returns `active`, `quarantined` or `retracted`. Other results deny use. The initial and generation checks pass a null read before opening any transcript. Require current authorization to the complete retained closure at this point. A restricted release returns inspection-only status without opening its stored batches. Server playback has no local retraction exception.
- `recorded({ owner, source, release, request, issue, completion })` retrieves an independently held observation for the original positions, including the original name binding. It must be a local lookup by the complete immutable association. Return `{ bytes, encoding, binding, version, via }` for a name, `{ bytes, encoding, binding }` for an object, or `{ miss }` for a recorded unavailable or absent result. For objects the binding equals the original requested ID. A failed lookup withholds the run. A recorded miss can drive a fresh selection. No service is called to repair an old transcript.
- `allow` receives the normal historical player request with the authenticated owner and source ID. Reader methods take `{ owner, sourceId, args, release }`. They must scope every authorized read independently.

To support **Verify archived run** for page queries, install an optional
synchronous `retainedPages({ pin, release })` on `privateHistoryHost`.
The server derives `pin` from the signed-in `owner`, stored `generation`,
`runId`, export `sha256` (header and frames only) and `releaseSha256`.
Use these to select a local record. Return null when none exists. Return
the page options described above with the independently stored `pin` and
a synchronous `stillAuthorized()` check otherwise. Never construct the
stored pin from the lookup parameters. A replacement upload needs its
own evidence even if its run ID and content are identical.

Only literal true from `stillAuthorized()` permits use. Check the journal
and grant are still current for this owner, including policy, visibility
and membership for the whole retained projection. The route rechecks
after snapshot resolution and before returning success. Page replay uses
zero transfer bandwidth, at most 128 effects and 2 MiB of output, subject
to any lower host limits. It never repairs a missing journal with a fresh
query. Scalars still use `recorded`. No client request supplies the pin,
journal, snapshot or authorization callbacks.

Use same-origin JSON POST to `/try/runs/<runId>/history` with the signed-in session and matching `x-id-viewer`. The server obtains the ended run from that owner's store, requiring private archive consent. It takes no transcript or validator from the request.

1. Send `{"action":"exact"}` for replay status, or `{"action":"start"}` to create a new private session. Start returns `playId`, `next`, inert `viewText` and selection `decisions`.
2. Include the returned `playId` and use `next` as the next command's `step`. Send `input` with `text`, `tick` with `interval`, `end`, or `cancel` as the action. A stale or concurrent step fails.
3. End returns a new private export with its decisions. The original is unchanged. Nothing is automatically retained, published, replicated or submitted for ranking.

The session requires the same active account and login throughout, including after asynchronous reads. Generation changes, authorization loss and unavailable evidence invalidate playback. The actor keeps at most four sessions, one per owner, for up to five minutes. An actor restart requires a fresh start. Both source and new runs are limited to 2 MiB, source transcripts to 4096 frames and commands to 16 KiB.

Run `node --experimental-transform-types --test test/history-routes.test.mjs` in the package with Node 24. For the first-party archive integration use `ID_ARCHIVED_BOARD=1` with the archive builder installed and set `ID_EARLIER_BRICKS_WASM` to the guest built from `7c22207c7d58`.

## Owner controls in the player

On an authenticated private catalog, open **Replays & Verification** and
choose a completed, privately archived run. The player offers the controls
only when the server recognizes a retained release for that account.
The selected archive generation travels with both opening actions. A
deleted and replaced run requires refreshing the selection.

**Verify archived run** checks the original answers. **Play this version**
starts a separate private session. Use the rendered controls, send a text
input or step through a requested clock interval. The panel identifies
recorded, compatible and current answers and shows why a fallback was
needed. **Finish private run** verifies the new transcript and offers a
local download. Switching selections, leaving or locking the session
clears the panel. No upload or leaderboard submission follows.

To check both paths with mobile Chromium, set the earlier Bricks and
archive variables above plus `ID_HISTORY_BROWSER=1` and `CHROME_BIN`,
then run the history route tests. Public, peer and file-only selections
cannot activate an archived session.
