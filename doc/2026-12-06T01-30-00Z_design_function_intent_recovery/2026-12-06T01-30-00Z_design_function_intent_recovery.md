# Function intent crash recovery (#5964, task 27324)

The private runtime checkpoint must not advance past a lost resolved intent.
The host stores the exact pending public intent payload alongside the advanced
mapper/resolver and a synced journal cursor before trying guest delivery. The
cursor consists of a byte offset and a hash of the preceding bounded tail; it
is not the world input sequence (system events have sequence zero).

On production open, validate the cursor against the locked, repaired journal.
A pending intent already present in the suffix is not delivered again. An
absent pending intent is added to candidate replay; only successful guest
restoration permits its stamped append and explicit journal sync. Then atomically
clear pending and refresh the cursor before spawning the actor. Delivery failure
keeps pending and fails the live writer closed. Sync both the source journal
before prepare and the result journal before clearing, including relaxed ack modes.

An unmatched time.tick after a clean checkpoint is an earlier, ambiguous crash
window: refuse open rather than claim exactly-once recovery. Legacy checkpoints
without a cursor are refused. Compaction refreshes the cursor after successful
trim; a crash between trim and cursor refresh refuses open if its anchor is lost.
This is conservative fail-closed recovery, not availability across every storage
failure. No private state is added to participant-visible journal entries.

Verified when: production-open regression fixtures at prepare, orphan append
stamp, delivered-but-not-cleared, and clean states contain one intent for one
source tick, preserve the advanced resolver, and a second open adds no intent.
Unprepared source ticks and conflicting suffixes must refuse open. Named oracle:
the write-ahead protocol state table, with exact journal payload/count and resolver
position checks. Existing actor restart and resolver round-trip tests remain.
