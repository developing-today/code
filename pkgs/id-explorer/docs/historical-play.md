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

The supported effect is the player's scalar `graph.get` by name, raw content hash or file descriptor ID. Each matching recorded answer is consumed once, in issue order. A new request or recorded `not_found` or `unavailable` result can use a compatible reader. Only an absent adapter or an explicit null result allows a current reader. Denials, changed immutable hashes, bad bindings, unsupported capabilities and missing effect frames halt the session. The new start frame identifies the source transcript and release. Each result frame carries the complete answer and its provenance, including the fallback reason and reader or original completion. These records describe local playback and confer no score authority.

## Verification

Run `node --test test/historical-play.test.mjs` with Node 24. For the signed boot pack and offline Chromium check, stage an owned Checklist player with its catalog and run `ID_HISTORICAL_BROWSER=1 ID_OWNED_PLAYER=/path/to/player node --test test/boot-checklist-proof.mjs` with the package dependencies and Playwright Chromium available.
