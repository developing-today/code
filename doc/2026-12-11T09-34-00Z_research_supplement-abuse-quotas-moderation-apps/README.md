# Supplement — Abuse, Economics, Quotas as Capabilities, and Composable Moderation-as-Apps

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track I record, §4 ("Abuse & Economics") — [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)
- **Cells covered:** `I10`–`I12` (batch `21513-b10`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track I §4 frames ID's anti-abuse architecture around two strong primitives: **quotas as attenuated capabilities** (`quota` appears 56 times) and **moderation as composable apps** inspired by Bluesky/ATProto's **Ozone** labelers (`Ozone` appears 13 times, `labeler` 12 times). However, a term census of the frozen Track I record (`2026-12-11`) shows three operational gaps: `token bucket` appears **0** times, `Hashcash` appears **0** times, and `Sybil` appears only **2** times. Without a formal rate-limit attenuation algebra and an explicit Sybil-admission strategy for open worlds, capability quotas cannot survive cheap keypair farming.

## 2. Quotas as attenuated capabilities — token-bucket algebra

### Mechanism and attenuation invariant

In a **Token Bucket** rate limiter (source S1), a budget is fully described by `(rate_r, burst_b)` — steady-state refill rate and maximum burst capacity. When expressed as a capability attenuation rule:

- A parent holding quota `(r, b)` may delegate sub-capabilities `(r_i, b_i)` to child apps or guests ONLY if `sum(r_i) <= r` and `b_i <= b` (or shared-parent accounting where all children draw from the parent's live bucket).
- **Failure mode of naive independent buckets:** If a user mints 100 child capabilities each carrying `(r/10, b/10)` without parent-bucket conservation, they amplify their effective rate 10x. ID's `id-grants` / `id-caps` quota attenuation MUST enforce either **conservative splitting** (parent's remaining budget decreases by each child's allocation) or **hierarchical shared-bucket accounting** at the hub admission gate.

## 3. Composable moderation-as-apps — ATProto Labels & Bluesky Ozone

### Deployed prior art

- **ATProto Labels Specification (source S2)** decouples _content hosting_ from _moderation judgment_: independent **labeler services** publish signed, content-addressed `label` records (`src`, `uri`, `cid`, `val`, `neg`, `cts`) that clients subscribe to and evaluate locally according to each user's chosen filter policy (`hide`, `warn`, `ignore`).
- **Bluesky Ozone (source S3)** is the deployed open-source moderation workbench implementing this stack — supporting multi-moderator queues, appeals, and auditable label-negation (`neg: true`) trails.

### Learnings and failure modes for ID

- **Signed negation (`neg: true`) is mandatory for appeals and false positives.** Without an immutable, signed retraction primitive, an erroneous spam label permanently scars a user or world across cached peers.
- **Labeler-spam and dogpiling.** In an open labeler ecosystem, malicious actors can run "harassment labelers" or flood legitimate labelers with bogus reports. ID's moderation-as-apps model must scope report submission itself behind a **rate-limited reporting capability** and treat third-party labelers as strictly opt-in subscriptions with explicit provenance.

## 4. Sybil resistance — Hashcash/PoW vs. social vouching

### Deployed failure modes

Because generating Ed25519 keypairs is free, any open-join world faces **Sybil attacks** (source S4): an attacker spins up thousands of fresh identities to bypass per-identity quotas.

- **Hashcash / client puzzles (source S5)** impose a per-action CPU cost on unvouched newcomers, raising the cost of naive script spam without requiring identity verification. However, pure PoW hurts low-power mobile/embedded ID shells (ESP32 / phones) far more than GPU-equipped botnets.
- **Practical hybrid for ID:** Combine (1) **zero-friction read-only guest access**; (2) **progressive trust via social vouching / capability delegation** (a world member stakes a slice of their own quota to vouch for a newcomer, creating natural accountability); and (3) **optional adaptive Hashcash / proof-of-work** strictly as a backstop on _unvouched_ anonymous write endpoints during active spam surges.

## 5. Annotations on the frozen Track I record

- **Annotation I10 (Track I §4 — Missing token-bucket conservation algebra):** `token bucket` appears **0** times in Track I despite 56 mentions of `quota`. Specify conservative splitting or hierarchical shared-bucket accounting in `id-grants` so delegated sub-capabilities can never amplify total rate/burst budgets.
- **Annotation I11 (Track I §4 — Signed label negation and report-queue rate limits):** Track I cites Ozone 13 times; explicitly adopt ATProto's signed `neg: true` retraction semantics for appeals and capability-rate-limit report submissions to prevent moderator-queue flooding.
- **Annotation I12 (Track I §4 — Explicit Sybil-resistance posture for open worlds):** `Hashcash` appears **0** times and `Sybil` only **2** times in Track I. Document the hybrid posture — social-vouching quota delegation as the primary Sybil defense, with adaptive PoW only as an optional surge backstop so low-power hardware shells are not penalized.

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** Token bucket rate-limiting algorithm overview: <https://en.wikipedia.org/wiki/Token_bucket>
- **S2.** ATProto Labels specification (signed `label` records and `neg` retractions): <https://atproto.com/specs/label>
- **S3.** Bluesky Ozone open-source composable moderation service: <https://github.com/bluesky-social/ozone>
- **S4.** Sybil attack overview (identity-farming threat model in P2P networks): <https://en.wikipedia.org/wiki/Sybil_attack>
- **S5.** Hashcash proof-of-work anti-spam mechanism: <https://en.wikipedia.org/wiki/Hashcash>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§4).
- **ATProto Labels Specification (source S2)** decouples *content hosting* from *moderation judgment*: independent **labeler services** publish signed, content-addressed `label` records (`src`, `uri`, `cid`, `val`, `neg`, `cts`) that clients subscribe to and evaluate locally according to each user's chosen filter policy (`hide`, `warn`, `ignore`).
- **Practical hybrid for ID:** Combine (1) **zero-friction read-only guest access**; (2) **progressive trust via social vouching / capability delegation** (a world member stakes a slice of their own quota to vouch for a newcomer, creating natural accountability); and (3) **optional adaptive Hashcash / proof-of-work** strictly as a backstop on *unvouched* anonymous write endpoints during active spam surges.
