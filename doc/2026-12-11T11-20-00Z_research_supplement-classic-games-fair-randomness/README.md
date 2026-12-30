# Supplement — Classic Games Conformance: Private State and Fair Randomness Across P2P and Hubs

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track F record, §2.4–2.5 — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F13`–`F15` (batch `21513-b14`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track F §2.4–2.5 surveys 32 classic conformance games (12 landed + 20 gaps) and highlights the core architectural challenge for local-first multiplayer games: **private player state** (cards in Poker or Hearts, board layouts in Battleship, target words in Wordle) and **fair, unbiasable randomness** (dice rolls, deck shuffles, map seeds) that operate consistently across both a 2–8 friend `iroh` P2P session and a 1,000-user hosted hub without allowing any participant or host to bias outcomes.

## 2. Three cryptographic primitives for fair randomness

### 1. Multi-party commit-reveal (source S4)

- **Mechanism:** Each participant $i$ samples a 256-bit random nonce $r_i$, publishes $c_i = \text{BLAKE3}(\text{round\_id} \| i \| r_i)$ in Phase 1, and reveals $r_i$ in Phase 2 once all commitments are recorded. The round seed is $S = \text{BLAKE3}(r_1 \| \dots \| r_n)$ (source S4).
- **Strengths:** Requires zero external infrastructure, runs offline on a LAN, and guarantees unbiasable output as long as at least one participant is honest.
- **Last-revealer abort caveat:** The final participant to reveal can compute $S$ locally before publishing $r_n$ and disconnect if the roll is unfavorable — addressed in turn-based games via deterministic forfeit-on-timeout rules.

### 2. Verifiable Random Functions — VRF (RFC 9381, source S1)

- **Mechanism:** Given a private signing key $sk$ and public input $\alpha$ (e.g., `world_id || round_id`), a VRF produces a pseudorandom output $\beta$ and a compact proof $\pi$ verifiable by anyone holding $pk$ (source S1).
- **Strengths:** Well suited for **hosted hubs** (Shape B) or **single-player solitaire/roguelikes** (`doc/2026-12-04_design_id-solitaire-witness.md`): the hub cannot re-roll outcomes for a given `round_id` because the VRF output is uniquely fixed by $(sk, \alpha)$ and publicly auditable.

### 3. Public threshold randomness beacons — `drand` (sources S2–S3)

- **Mechanism:** A distributed threshold-BLS network publishes an unbiasable, publicly verifiable random value every round (sources S2–S3).
- **Strengths:** Eliminates the last-revealer abort problem for online tournaments and public draws by committing to a future `drand` round number before the round begins.

## 3. Private board games vs. shared-deck card games (source S5)

- **Private-board games (Battleship, Minesweeper, Wordle):** Require only **commit-reveal** (source S4). Each player commits to a salted Merkle root of their board or word at match start, proves individual cell queries via Merkle inclusion paths during play, and discloses the full board at match end for deterministic audit.
- **Shared-deck games (Poker, Hearts, Bridge — Mental Poker, source S5):** Commutative-encryption card-shuffling protocols let peers shuffle and deal a deck with no trusted dealer, but incur $O(N \cdot 52)$ public-key operations per hand and stall if any peer disconnects mid-hand (source S5).
- **Dual-mode contract for ID:**
  - **Hosted hub mode:** Use a VRF-seeded dealer service with per-player encrypted hand views and post-hand full-deck disclosure for cryptographic auditability.
  - **Serverless P2P mode:** Use commit-reveal for private-board/dice games and optional commutative-shuffle mental poker for small 2–6 friend card tables where all peers remain online.

## 4. Game-Class Randomness & Privacy Matrix

| Game Class           | Examples                       | Local-First P2P Mechanism             | Hosted Hub Mechanism                  |
| -------------------- | ------------------------------ | ------------------------------------- | ------------------------------------- |
| Perfect-information  | Chess, Go, Checkers            | Pure deterministic journal (no RNG)   | Same                                  |
| Public RNG / dice    | Backgammon, Yahtzee, Catan     | Commit-reveal (S4)                    | VRF (S1) or `drand` (S2–S3)           |
| Private board / word | Battleship, Wordle, Mastermind | Salted Merkle commit-reveal (S4)      | Same (hub never needs plaintext)      |
| Shared private deck  | Poker, Hearts, Uno             | Commutative mental-poker shuffle (S5) | Audited VRF dealer + post-hand reveal |

## 5. Verified Primary Sources

- **S1:** IETF / IRTF, _RFC 9381: Verifiable Random Functions (VRFs)_ — <https://www.rfc-editor.org/info/rfc9381/>
- **S2:** League of Entropy / drand, _drand Cryptography Specification_ — <https://drand.love/docs/cryptography/>
- **S3:** drand, _Official Repository_ — <https://github.com/drand/drand>
- **S4:** Wikipedia, _Commitment Scheme_ — <https://en.wikipedia.org/wiki/Commitment_scheme>
- **S5:** Wikipedia, _Mental Poker_ — <https://en.wikipedia.org/wiki/Mental_poker>
  | Game Class | Examples | Local-First P2P Mechanism | Hosted Hub Mechanism |
  |---|---|---|---|
  | Perfect-information | Chess, Go, Checkers | Pure deterministic journal (no RNG) | Same |
  | Public RNG / dice | Backgammon, Yahtzee, Catan | Commit-reveal (S4) | VRF (S1) or `drand` (S2–S3) |
  | Private board / word | Battleship, Wordle, Mastermind | Salted Merkle commit-reveal (S4) | Same (hub never needs plaintext) |
  | Shared private deck | Poker, Hearts, Uno | Commutative mental-poker shuffle (S5) | Audited VRF dealer + post-hand reveal |
- **S1:** IETF / IRTF, _RFC 9381: Verifiable Random Functions (VRFs)_ — <https://www.rfc-editor.org/info/rfc9381/>
- **S2:** League of Entropy / drand, _drand Cryptography Specification_ — <https://drand.love/docs/cryptography/>
- **S3:** drand, _Official Repository_ — <https://github.com/drand/drand>
- **S4:** Wikipedia, _Commitment Scheme_ — <https://en.wikipedia.org/wiki/Commitment_scheme>
- **S5:** Wikipedia, _Mental Poker_ — <https://en.wikipedia.org/wiki/Mental_poker>
