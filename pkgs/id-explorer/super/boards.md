# Super • score evidence and personal records

Part of #27664. A record on this device is personal. A replay check can show that inputs produce a score. It cannot establish who played, when they played, or whether inputs were assisted.

## Acceptance checks

- Opt in before recording personal results. Clear local summaries separately from recordings. Do not create a pool board.
- Retain completed runs only, recompute scores via the SDK, separate rules, mode, build, offline, single-step and adjusted runs. Show simulation time and the evidence available. Verify that untrusted objects read from local storage never acquire a public rank.
- Support a signed read-only board from a trusted host. Verify the issuer key, freshness, game, build, mode, season and row ordering before displaying a single official result. Reject duplicate identities, malformed data, forged fields and stale signatures. Never accept a browser rank or a signature key supplied by the response.
- Test fake scores, early exits, modified transcripts, repeated runs, bounded top lists, signed data, and identity separation. Exercise the mobile layout, real account and hosted authorization separately.

## Integration and evidence

Open `boards(api)` from the hotel or `boards(api, game, transcript)` at a cabinet to offer the latest round. Call `record(api, game, transcript)` after the SDK run ends. Saving is off by default. Opting in applies to this Launchpad profile in this browser. Logged-out players share the guest profile on this device. Disabling recording preserves existing summaries. Clearing summaries leaves replay and private backup policy separate.

Rally modes use a 60 Hz simulation clock. Time measures ticks in the last round and excludes pauses. Single stepping, offline time and any restart or settings adjustment split runs into separate groups. Each local summary is personal even if a run could otherwise qualify for competitive evaluation. Anyone with browser storage access can change a local summary. New submissions replay the entire transcript using the supplied game's reducer. The local list retains ten high scores and a longest-play entry per group across 24 most recently updated groups. Local storage can fill and simultaneous tab writes can race. For a 10× increase use an IndexedDB transaction with compound profile, game, version, ruleset and score keys plus a per-run unique index. Preserve separate deletion and retention controls.

Games must implement the SDK's finished predicate and integer score. Set `game.tickHz` and provide a stable `game.boardMode(settings)` if custom rules affect comparability. A mode key must distinguish difficulty, speed and any setting that changes score. Otherwise the display uses the saved mode or standard. Supply short ASCII names, a versioned build, and a unique run ID up to 64 characters. Use the host's profile-scoped local and save adapters. Unfinished rounds, pool and games without scores have no entry. No transcript or personal score is sent to a server by this module.

## Authority boundary

An app can install a trusted `api.boardSource` with a pinned Ed25519 public CryptoKey, game, build, mode, season and `load(abortSignal)`. A read returns a body string and signature bytes. Sign the UTF-8 prefix `super-board/v1` followed by one LF byte and the exact body. JSON fields are game, build, mode, season, issued, expires and rows. Times are epoch milliseconds. Rows contain id, name and integer score in descending order. One entry per identity, up to 100 entries and at most five minutes of validity. Tie places are 1, 1, 3. A name is presentation only. A source can use short opaque IDs to avoid exposing account keys. Limit downloaded bytes before parsing. Keep signing keys and admission decisions on the trusted host. Never take the verification key, rules engine or transport URL from a cabinet payload. The signing service must independently validate game build, authoritative state, clock, user, seed, mode, order and single-use run nonce, reject replayed submissions atomically and re-evaluate moderation status before signing. A later server-issued version or revocation feed is needed to invalidate a signed page before expiry. A local clock is sufficient for this view only. Never grant rewards from displayed results.

The hotel has no pinned competition issuer in this change. Official standings remain unavailable until that service exists. The local result cannot become official by setting a flag. Tests cover genuine signatures, incorrect context, order, ties, expiry, edited scores, disabled storage, bounded results, replay and actual Rally simulation. Pending checks include real signatures from the deployment, adversarial concurrent admissions, opt-in across account changes and paired device play.
