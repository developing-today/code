# ID portable replay, scoring, and network specification

A user should be able to finish a game offline, submit an activity log later, click another person's result, replay it faster than real time, and independently compute the score with the original validator even after an upgrade. A connected host can witness a run live. The underlying protocol belongs to ID and its clients. Launchpad is one participant. Treat IRO as Iroh.

## Acceptance contract

1. **Deterministic applications and host effects.** Reuse the existing id.run/v1 recorder and pure Roc core. Define a small host API so a game can opt into scoring without implementing network code. Every outside input that affects play, including asynchronous reads, server messages, leaderboard, clock, RNG and chat, must either pass through an auditable boundary or make the run ineligible. Record normalized request, result or error, issue and delivery tick, stream, identity and within-tick order. Handle out-of-order responses, cancellation and pending calls. On playback consume the log at the same logical points, compare outgoing calls and return recorded responses only. Deny real writes, network, storage, publication, notifications, wall time and ambient randomness by construction. Unavailable or mismatched data fails verification, never falls through to a live service. Accelerated verification has no real-time sleeps. Visual playback supports ordinary speed and stepping.
2. **Immutable evidence.** Bind exact executable, validator, runtime ABI, scoring and ruleset, app, seed, initial state, ordered frames, effect log, settings, terminal state and issuer to stable object IDs with explicit encoding. Save the actual bytes and dependency closure before they disappear. Distinguish player timestamps from authenticated receipt time. Preserve old releases and aggregate across compatible changes only with an explicit cohort policy. Show app, build and validator IDs, date, mode, difficulty, control settings, score and elapsed simulation time.
3. **Validation modes.** At submission the validating host recomputes an eligible terminal result with pinned trusted code under resource limits. Derive points from the simulation, never a requested numeric score. Later submissions can earn replay validation. Live provenance additionally requires authenticated continuous server observation with monotonic ordering and server timing from start to finish. Disconnections can downgrade to a replay check. A peer's live receipt belongs to that issuer only. Verify receipts and trust anchors independently. Distinguish live, replay checked, locally checked, missing evidence, divergent, unsupported, ineligible practice and legacy self-report. Keep self-reports out of official default rankings. Store the best eligible result and its proof together. Make retries idempotent. An archived replay alone cannot establish live play or human input.
4. **User control.** Publish only public-safe evidence with affirmative consent, previewing its contents. Never upload private drafts, DMs, sessions, tokens, cookies, local files, private save data or personal contacts. Keep sensitive runs local or encrypted and unavailable for public verification when necessary. Every published result links to a replay and its provenance. Resolve the original code by ID from local cache, chosen server, accessible graph or peers. Allow another accessible validator or local file in isolation. Show differences without changing the original receipt. Unsupported or missing artifacts must be explicit.
5. **Networks and servers.** Integrate Iroh direct and relay connections, DHT discovery with expiring announcements, configured bootstrap and direct addressing. Advertise opt-in public services, discover rooms, player presence, peers, external hosts, boards and replay providers. Do not infer trust from discovery. Support a permanent ID server, user CLI peers, a standalone relay, and optional central mirrors. Separate relay from object storage. Prefer available official services for official boards, maintain offline operation and never redirect an explicit private or peer destination to a public endpoint.
6. **Replication and trust.** Connect and discover neighbors without unsolicited data pushes. Clients initiate deposits. Serve bounded, resumable pulls and accept opt-in replication of public data. Preserve immutable versions, predecessor references, signatures, signer rotation, provenance, and encrypted payloads as opaque objects. Validate official trust against pinned Launchpad keys published via Cloudflare or a chain starting from an explicitly trusted key. Retain malformed or unverifiable signatures as quarantined evidence indexed by actual content ID. Never let them overwrite trusted records, auto-execute, or count in official results. Hide by default with an explicit inspection setting and conspicuous warning. Apply resource limits, authorization, namespace checks, duplicate suppression and loop prevention. Do not mirror private graph namespaces.
7. **Operations.** Inventory current deployments, opt-in external announcements and replication scopes. Configure and exercise authorized public infrastructure where reachable. Document startup, rollback, bootstrap, relay separation, budgets, recovery, observability and what remains unconfigured. Prove two separately administered hosts and a client can discover, retrieve and validate a run without the central site. Provide positive and negative fixtures, mobile checks and deployment receipts.

## Interfaces and boundaries

This is a target specification. The delivery record is [#28052](https://github.com/developing-today/code/issues/28052). Check its evidence before relying on a capability.

### Run lifecycle

| Event           | Durable fact                                                               | Meaning                                |
| --------------- | -------------------------------------------------------------------------- | -------------------------------------- |
| Start           | Manifest hash, seed, initial state, policy, actor and random run ID        | Host can begin observing now           |
| Input or effect | Sequence, tick, order, stream, request or matching completion              | Playback can compare causal order      |
| Finish          | Terminal guest state, transcript hash, cohort and elapsed simulation ticks | A claimed result until verified        |
| Validate        | Recomputed score, immutable run and validator references, host and time    | A verdict for this exact replay        |
| Publish         | Consented public evidence and issuer receipt                               | Eligible for the issuer's named board  |
| Recheck         | Local verdict and chosen validator ID                                      | Does not overwrite the issuer's result |

Do not confer a live badge for connectivity alone. A trusted host has to observe the relevant sequence and independently validate the run. A future validator can disagree with a retained verdict. Keep both verdicts with their own code IDs. Only explicitly equivalent rule sets may share a competition.

### Hosting a score issuer

Set `vars.RUN_ISSUER_ORIGIN` in `wrangler.launchpad.jsonc` to the canonical HTTPS origin of your deployment, for example `https://games.example.org`. Include a non-default port if needed. Omit credentials, path, trailing slash, query and fragment. For local tests, HTTP works on `localhost`, `127.0.0.1` and `[::1]`.

Check `/.well-known/id-run-keys.json` on that origin. Its `issuer` must match the site origin exactly. Missing or invalid configuration and other host aliases get no signing or key service. The catalog keeps a separate signing key for each origin and retains the original production key. Moving a deployment to another origin starts a distinct issuer. Prior signatures remain attributable to their original host.

The browser loads keys only from the current origin, refuses redirects and requires both the signed issuer and the key registry to match that origin. A remote host can attest to its own scores. Its receipts grant no standing on another server.

### Public object transport

Use lowercase 64-digit SHA-256 identifiers. A release manifest at `/try/validators/v1/release/<git-revision>.json` maps each app to exact immutable WebAssembly bytes under `/try/validators/v1/sha256/<digest>.wasm`. Store supporting source as inert bytes. The release build imports trusted modules statically into the Worker. A successful local simulation of a supplied module never authorizes that module for official scoring.

Graph deposits use `/try/replay-objects/v1/<id>`. Hash the complete canonical UTF-8 JSON envelope, including the signature. Preserve field order as shown. No whitespace, unrecognized fields or duplicate keys. The signature covers the identical serialization without the final signature field. The payload is standard padded Base64.

```text
{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"e30=","signature":null}
```

The sample is intentionally unsigned. Kinds are run, artifact, receipt and encrypted. The issuer is the raw Ed25519 public key in lowercase hex, or null. A previous ID is an immutable history link, never a mutable alias or proof of authorization. A valid signature only means control of that key. Resolve pinned issuer keys at `/.well-known/id-run-keys.json` and retain trusted keys outside any untrusted peer response. Score receipts are separately domain-separated with `id.run.receipt/v1` followed by a newline and the canonical receipt. Trust in a remote live verdict remains scoped to the remote issuer.

### Operational checks

- A missing artifact, digest mismatch, missing effect, unsupported ABI or execution budget overrun must not result in a verified score.
- Keep local replays and private save replication separate from publication. Audit a disconnected retry for zero duplicate writes and no accidental disclosure.
- Test an old release against a newer client and compare two validators. Block graph-supplied scripts from running with browser or server authority.
- Test a valid, untrusted, invalid and unsigned object at two independent peers. Check for cycles, abuse limits, expiry, duplicate delivery and no unsolicited transfer.
- Monitor rollout using the exact revision, release catalog, service key IDs, independent receipt verification, and live and offline browser checks. Roll back the active release without deleting historical artifacts.

## Work packages

- #28053 Implement deterministic effect recording and side-effect-free accelerated playback
- #28054 Preserve executable and validator objects across releases and support independent replay
- #28055 Validate live and imported sessions server-side from simulated terminal results
- #28056 Put verified runs, provenance and replay links in the Launchpad scorebook
- #28057 Wire public Iroh room and provider discovery into permanent and CLI peers
- #28058 Replicate public replay objects on demand and retain quarantined evidence
- #28059 Integrate public verification services with versioned deployment, trust and interoperability checks

Related work includes #27664, #27951, #27962 and #28005.

## Implementation surface (`src/score-verifier.mjs` & `player/replays/evidence.mjs`)

- `src/score-verifier.mjs` re-exports `terminalPoints` from `player/club/app-services.mjs` and exports `scoreGame(id)` (`id === "pacifism" || hasSoloBoard(id)`), `inspectMockedEffects(frames)`, `beginWitness(now)`, `advanceWitness(previous, token, frames, now, start)`, and `verifyScore(bundle, env, context = null)`.
- `player/replays/evidence.mjs` exports `verifiedEnvelope({ id, bytes }, key, inspect)`, `openEvidence(selected, key, inspect, fetchById)`, and `openPeerFiles(files, publicKey, inspect)`.
