# Rally • server-scored turns

Issue #27664. A single official cooperative court has one active player and any number of spectators. Public best turns are separate from personal records and the cumulative match total.

| Check                   | Pass condition                                                                                                                                                        |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Serve                   | A successful compare-and-swap issues a socket-bound turn with server seed and deadline. A second tab or spectator cannot supply its inputs.                           |
| Simulation              | The browser and Worker use identical physics. Every input batch begins at the next tick. Skip, repeat, malformed, over-speed and expired batches cannot award points. |
| Cooperative handoff     | Compute points from legal inputs on the Worker, ignoring client totals. A manual step, pause or late stream remains playable without a public rank.                   |
| Offline and observation | Disconnected practice and spectator sessions cannot score. The server overrides the active player's displayed ball and points from its simulation.                    |
| Durability              | Retain a top ten of signed-in personal best turns with deterministic ties. Confirm restart, concurrent leases, duplicate releases and invalid identities.             |

Collect Fleet and deployed-browser evidence separately. Synthetic clocks and a local SQLite harness alone cannot establish production behavior.

## Integration

The shared simulation lives in `scores.mjs`. Rally imports the exact same serve, movement, hoop, paddle, physics and ending functions as the Worker. The synchronous Worker owns the score even if a browser proposes a different number on release. The normal SDK transcript remains useful for local and private playback. It cannot submit a public result.

1. The active socket acquires the existing turn revision. Its private attachment holds the deadline, round, server start time and live physics. The seed is 17 plus the zero-based pair number so the two players on each pair face the same court.
2. The cabinet sends at most 15 normalized controls per packet, with the next tick number and lease deadline. The codes −3, −2 and −1 move left, stay still and move right. Integers 0 through 480 specify a target. Pause transitions and final partial batches flush immediately. An interrupted stream never replays from an offline queue.
3. Every accepted packet advances the server simulation by exactly its count. A spectator sees the server's compact position and points in the normal presence feed. The event log contains accepted controls within the existing retention window. The server discards a missing or invalid stream for scoring. Guests still contribute legal points to the shared team total.
4. Shared play accepts a limited clock lead of 250 ms, the nominal batch interval. A gap or cumulative lag over 1,250 ms, pause or single step rules out a public result. A public best additionally requires a natural end, release within 1,250 ms of the last accepted controls, the same authenticated socket identity, and the player's sharing choice on every batch. Local records, private backups and public sharing are independent.
5. The turn revision and accepted result commit together in SQLite. The room broadcasts the board as a server-owned projection. One best turn per account is eligible. Higher points win, then earlier receipt, then stable actor key. Persist only the first ten rows. A repeat score retains the earlier name and date. The public list shows the name and six-character account suffix. Only signed-in visitors can opt in. Offline clients see a connection prompt.

## Evidence to collect

`scores.test.mjs` includes four Node cases covering neutral controls through shared physics, legal pointer play, eligibility boundaries, packet ordering, a real in-memory SQLite ranking, the Worker message path and a reconstructed object before and after a claimed score. Run together with `rally.test.mjs` and `world.test.mjs`. The workerd exercise in `websocket.mjs` includes spectator rejection, a real guest turn, a forged frame and team total, and a new process over the same storage. Confirm a separate authenticated phone and desktop can opt in, watch the same court, take turns, lose connectivity and see one persistent best. Results are pending Fleet and live checks.

## Limits and next work

- The result demonstrates legal server-simulated controls arriving within a time budget. It cannot prove a human held the controls. The controller can automate decisions or conceal a pause shorter than the timing tolerance. A prize-bearing competition would require unpredictable server challenges, explicit admission, moderation and anti-abuse review. This room-level projection is separate from the signed cross-instance board contract in boards.md.
- A full run emits up to 96 ordinary input packets over 24 seconds, plus transitions and normal presence. Four batches per second plus roughly seven pose updates leave about three tokens per second under the current steady limit of 14 before other activity. Compare p95 input delay and server CPU under time jitter, 10× more courts, 100× observers and a single hot court. Try 60–120 Hz local prediction and adaptive 8–15 tick batches with a dedicated channel before raising the global rate limit.
- The existing room window can evict input events, so the durable best may outlive its evidence. Preserve compact versioned receipts with content hashes in the graph, with consent and retention controls, before relying on long-term auditability. A dead connection loses an in-flight turn and reopens that side after expiry. A resumed socket attachment can survive object hibernation. Separate per-court storage and a regional aggregation tree can raise capacity without splitting social presence. Compare a covering SQLite index and 100, 1,000 and 100,000 retained personal bests against partitioned merges.
- Existing cooperative totals from a pre-upgrade court can persist until a new six-turn match. The public table starts empty. Previous client builds do not stream controls and can pass with zero points. Reload before validating. Add a protocol negotiation notice for stale clients. Do not infer deployment or throughput from these implementation checks.

## Display and withdrawal

Open the court list while signed in to withdraw your own best turn. This removes the public entry, clears a displayed trophy and prevents credit for an active turn. Existing event history keeps its normal private retention. Server checks use the full signed-in actor ID. The short public suffix is a display hint only. Showing the court trophy from the hotel menu requires a top-ten entry at the time the server accepts the gesture. A screenshot is not a lasting credential.
