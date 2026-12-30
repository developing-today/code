## Pure save, replay and result plumbing for seeded Midway games: tape,
## command-log and history saves that restore by replaying, completion
## records, and the stdio adapter with its `records` view.
package [Tape, Record, Inspect, CommandLog, HistorySave] {
    json: "../id-json/package.roc",
    lib: "../../examples/roc-world/package.roc",
}
