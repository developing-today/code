# Super · interaction authority

Issues #27659, #27661 and #27662. Review this change alongside the existing world acceptance ledger.

## Enforced rules

- The server checks each write against the socket's last accepted position and the current revision. During a tube trip shared changes are refused. A rejection returns the winning snapshot to the caller without a history entry or peer broadcast.
- Fridge, pool, chess and the shared card deck require a matching floor fixture within 150 logical pixels of its footprint. The cards can be used at any table marked for cards. Both chess chairs grant access. A jukebox selects a record, while the garden console edits the tune. They use different keys. The normal reach is 86–88 pixels. The extra allowance covers approximately 42 pixels of movement in a 150 ms pose interval at running speed, plus scheduling jitter.
- Sample the segment toward the fixture center at intervals of at most 8 pixels to reject interactions through room walls, shutters and locked areas. The unplugged computer remains a local visual interaction. There is no writable CRT key and no keyboard contents are transmitted. Rally retains its separate cooperative turn policy.
- Each soccer ball starts on its own pitch. The server reconstructs its last committed flight using the same 120 Hz trajectory function as the client. A player must be within 96 pixels, including a pose allowance. The contact must match a real low frame within 2 pixels horizontally and vertically, with no wall between player and ball. At most 300 ms of rewind is allowed for delivery. Only normal and lofted impulse magnitudes pass. The accepted position, kick time and rail mask come from the server. The previous flight is cached by snapshot identity. No physics loop runs while the room is idle.

## Verification and remaining risks

The SQLite test uses a controlled clock. The workerd scenario waits two real seconds while both visitors travel from reception to the nearest card table in 12 samples. It checks remote denial, one accepted card draw, a stale revision, departure and persisted state after restart. The simulated path travels about 509 pixels at roughly 255 pixels per second. It fits the shipped movement and token budgets. Run both scenarios in Fleet and retain their revision and result.

No test here establishes full game legality. Direction, chess move history, manual pool edits and shuffling remain client-driven. A sampled position is not proof of every input or furniture collision. Long-latency kicks can be rejected, especially under clock skew. Compare rejections at 50, 150, 300 and 600 ms round trips before changing the window. Evaluate signed input sequences, history-indexed room geometry, server-managed ball time synchronization and authoritative game reducers before using outcomes for competitive rankings.
