import ship.App

BattleshipFixture := {}.{}

salt_one = "salt-one-11"
salt_two = "salt-two-22"
layout_one = "C:0,1,2,3,4;B:20,21,22,23;R:40,41,42;S:60,61,62;D:80,81"
layout_two = "C:0,10,20,30,40;B:2,12,22,32;R:4,14,24;S:6,16,26;D:8,18"
digest_one = "a09a3f41fcec6f974ddf68eaf84fe6772849e7f4880cdcdf03bc3a8ffc98db7f"
digest_two = "5c81fbf1d46402f59bfba2a16657c5e67300fa5945ae25673ef8858e8b1f8f5b"

setup = [
    "as p1", "place carrier A1 h", "place battleship C1 h", "place cruiser E1 h",
    "place submarine G1 h", "place destroyer I1 h", "ready salt-one-11",
    "as p2", "place carrier A1 v", "place battleship A3 v", "place cruiser A5 v",
    "place submarine A7 v", "place destroyer A9 v", "ready salt-two-22",
]

hits = ["A1", "B1", "C1", "D1", "E1", "A3", "B3", "C3", "D3",
        "A5", "B5", "C5", "A7", "B7", "C7", "A9", "B9"]
misses = ["B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B9", "B10",
          "D1", "D2", "D3", "D4", "D5", "D6"]

run : App.State, List(Str) -> App.State
run = |state, commands| List.fold(commands, state, |acc, command| (App.program.update)(acc, 1, command))

turns = List.fold(List.map_with_index(hits, |cell, i| {cell, i}), [], |acc, row| {
    p1 = ["as p1", Str.concat("fire ", row.cell)]
    p2 = match List.get(misses, row.i) {
        Ok(cell) => ["as p2", Str.concat("fire ", cell)]
        Err(_) => []
    }
    List.concat(acc, List.concat(p1, p2))
})

ready = run((App.program.init)(1), setup)

## Observe only the public record. Private checkpoint bytes are not a wire view.
hidden : Str -> Bool
hidden = |public_record|
    !Str.contains(public_record, salt_one) and !Str.contains(public_record, salt_two) and
    !Str.contains(public_record, layout_one) and !Str.contains(public_record, layout_two)

expect {
    live = (App.program.records)(ready)
    reopened = (App.program.restore)((App.program.snapshot)(ready))
    back = (App.program.records)(reopened)
    early = (App.program.records)(run(reopened, ["reveal"]))
    Str.contains(live, digest_one) and Str.contains(live, digest_two) and
        hidden(live) and back == live and hidden(early) and Str.contains(early, "ERROR: not_over")
}

expect {
    prefix = List.take_first(turns, 12)
    suffix = List.drop_first(turns, 12)
    paused = run(ready, prefix)
    resumed = (App.program.restore)((App.program.snapshot)(paused))
    finished = run(resumed, suffix)
    ordinary = run(ready, turns)
    before = (App.program.records)(finished)
    after = (App.program.records)(run(finished, ["reveal"]))
    hidden(before) and before == (App.program.records)(ordinary) and
        Str.contains(after, "REVEAL p1=ok p2=ok") and
        Str.contains(after, salt_one) and Str.contains(after, salt_two) and
        Str.contains(after, layout_one) and Str.contains(after, layout_two) and
        Str.contains(after, digest_one) and Str.contains(after, digest_two)
}
