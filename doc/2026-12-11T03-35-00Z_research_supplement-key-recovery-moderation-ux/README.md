# Social Key Recovery, Composable Moderation & Local-First UX Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` — §3.4 (Cryptographic Key Loss, Rotation & Recovery), §4.4 (Moderation Tooling as Composable ID Apps), and §2.3 (Multi-Version P2P Coexistence & Local-First Continuity)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced standards and concrete ID design annotations (`I4`–`I6`).

## 1. Threshold Key Recovery (`SLIP-0039`)

Track I §3.4 highlights the existential risk of unrecoverable root key loss in self-sovereign local-first systems:

- **[SLIP-0039 — Shamir's Secret-Sharing for Mnemonic Codes](https://github.com/satoshilabs/slips/blob/master/slip-0039.md)**: Standardizes two-level threshold secret sharing (`m`-of-`n` groups, each with its own member threshold) encoded as human-transcribable, Reed-Solomon checksummed wordlists with passphrase-protected master secret derivation.
- **Implication for ID**: Splitting an offline root recovery key across heterogeneous guardians (e.g., 2-of-3: paper safe + trusted friend + secondary device) eliminates both single-point-of-failure key loss and single-guardian compromise, while keeping day-to-day device keys rotatable via signed delegation certificates rather than exposing the root key online.

## 2. Composable Moderation as Signed Labeler Apps (`ATProto Labeling` & `Ozone`)

Track I §4.4 proposes implementing moderation as composable ID apps rather than hardcoded platform censorship:

- **[ATProto Labels Specification](https://atproto.com/specs/label)** and **[Bluesky Ozone](https://github.com/bluesky-social/ozone)**: Decouple _content hosting_ from _moderation judgment_. Independent labeling services emit cryptographically signed, time-stamped, revocable assertions (`src`, `uri`, `cid`, `val`, `neg`, `cts`, `sig`) over content-addressed subjects. Users and community hosts subscribe to whichever labelers they trust and map each label value to local actions (`hide`, `warn`, `blur`, `ignore`).
- **Fit with ID**: Because ID already represents every object as a signed content-addressed graph node, moderation labelers become ordinary `L4` graph-reading/writing ID apps emitting signed label records—allowing a private friend world to run zero moderation overhead while a public community hub composes one or more moderation labeler packs without modifying app code!

## 3. Local-First Software Invariants (`Ink & Switch`)

Martin Kleppmann et al.'s [_Local-First Software: You Own Your Data, in spite of the Cloud_](https://www.inkandswitch.com/local-first/) defines seven ideals (fast local reads/writes, multi-device sync, offline work, seamless collaboration, long-term preservation, security/privacy by default, user ownership) that directly anchor Track I §2.3 and `#1240`:

- **Offline-first writes never block on a hub**: Edits commit immediately to local storage and merge asynchronously on reconnect.
- **Explicit conflict visibility over silent clobbering**: When two offline peers edit incompatible schema versions or non-commuting fields, the client must surface preserved branches/conflicts rather than silently dropping one peer's work.

## 4. Concrete ID Design Annotations (`I4`–`I6`)

- **I4 — Separate rotatable device subkeys from a `SLIP-0039`-split offline root recovery key**: Never bind long-lived world ownership directly to a single phone/laptop key; issue time-bounded/revocable device delegation certs from a root identity backed by optional `m`-of-`n` SLIP-0039 recovery shares.
- **I5 — Model ID moderation packs as signed, revocable label-stream apps (`ATProto` model)**: Emit signed `(subject_cid, label, negate, created_at, sig)` graph assertions so hubs and individual clients can compose multiple moderation policies and cleanly audit or revoke false positives.
- **I6 — Preserve unknown fields and surface version-skew banners during offline P2P merges**: Under Track I §2.3 (Friend A on v2, offline Friend B on v1), never strip unrecognized fields during v1 edits and always indicate local-only vs. synced state explicitly in the client chrome.

## 5. Verified Primary Sources

- SLIP-0039 — Shamir's Secret-Sharing for Mnemonic Codes: <https://github.com/satoshilabs/slips/blob/master/slip-0039.md>
- ATProto Labels Specification: <https://atproto.com/specs/label>
- Bluesky Ozone Moderation Tooling: <https://github.com/bluesky-social/ozone>
- Ink & Switch, _Local-First Software_: <https://www.inkandswitch.com/local-first/>
