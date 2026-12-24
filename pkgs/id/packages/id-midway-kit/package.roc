## Pure save, replay and result plumbing for seeded Midway games: tape
## snapshots that restore by replaying their keys, completion records, and
## the stdio adapter with its `records` view, and command-log saves.
package [Tape, Record, Inspect, CommandLog] {
    json: "../id-json/package.roc",
    lib: "../../examples/roc-world/package.roc",
}
