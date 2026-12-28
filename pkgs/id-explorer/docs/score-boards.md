# Private score competitions

The host can call the existing score verifier on a stored run with an operator-selected competition and input setup. This is a private API. There is no public route or automatic registration. It never sends evidence to a graph, writes a public score or confers permission to publish.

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

Competition runs require existing private-archive and public-graph consent with permanent replication off. The signed `id.score.board/v1` result is separate from legacy receipt rows. An ordinary score request cannot use unverified graph replies. This lane leaves public rollout and storage integration to the host.

Run `node --test test/score-boards.test.mjs` under Node 24.
