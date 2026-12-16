import sketch.App
import world.RocJson

SketchFixture := {}.{}

field : RocJson, Str -> RocJson
field = |value, key| RocJson.get(value, key) ?? RocJson.Null

string : RocJson, Str -> Str
string = |value, key| RocJson.as_string(field(value, key)) ?? ""

items : RocJson, Str -> List(RocJson)
items = |doc, name| RocJson.as_array(field(doc, name)) ?? []

record : App.State -> RocJson
record = |model| RocJson.decode((App.program.records)(model)) ?? RocJson.Null

visible : App.State -> List(Str)
visible = |model| List.map(items(record(model), "visible_strokes"), |row| string(row, "id"))

tombstones : App.State -> List(Str)
tombstones = |model| List.map(items(record(model), "tombstones"), |row| RocJson.as_string(row) ?? "")

outcome : App.State -> Str
outcome = |model| string(record(model), "outcome")

with_two : App.State
with_two = {
    a = (App.program.update)((App.program.init)(0), 7, "{\"kind\":\"AddShape\",\"shape\":\"line\",\"id\":\"a\",\"x\":3,\"y\":9,\"x2\":8,\"y2\":11,\"event\":\"add-a\"}")
    (App.program.update)(a, 9, "{\"kind\":\"AddShape\",\"shape\":\"rect\",\"id\":\"b\",\"x\":20,\"y\":5,\"event\":\"add-b\"}")
}

owner_undo : Str
owner_undo = "{\"kind\":\"UndoOwnStroke\",\"id\":\"a\",\"event\":\"undo-a\"}"

owner_redo : Str
owner_redo = "{\"kind\":\"CopyOwnStroke\",\"id\":\"a-redo\",\"copy_of\":\"a\",\"event\":\"redo-a\"}"

reopen : App.State -> App.State
reopen = |model| (App.program.restore)((App.program.snapshot)(model))

expect {
    refused = (App.program.update)(with_two, 9, owner_undo)
    undone = (App.program.update)(with_two, 7, owner_undo)
    restored = reopen(undone)
    outcome(refused) == "refused-author" and visible(refused) == ["a", "b"] and tombstones(refused) == []
        and visible(restored) == ["b"] and tombstones(restored) == ["a"]
        and (App.program.snapshot)(restored) == (App.program.snapshot)(undone)
}

expect {
    saved = reopen((App.program.update)(with_two, 7, owner_undo))
    refused = (App.program.update)(saved, 9, owner_redo)
    direct = (App.program.update)(saved, 7, owner_redo)
    replayed = (App.program.update)(refused, 7, owner_redo)
    info = List.get(items(record(replayed), "visible_strokes"), 1) ?? RocJson.Null
    outcome(refused) == "refused-author" and visible(refused) == ["b"]
        and outcome(replayed) == "copied" and visible(replayed) == ["b", "a-redo"]
        and tombstones(replayed) == ["a"] and string(info, "id") == "a-redo"
        and string(info, "shape") == "line" and string(info, "copy_of") == "a"
        and RocJson.as_number(field(info, "author")) == Ok("7")
        and (App.program.snapshot)(replayed) == (App.program.snapshot)(direct)
}

expect {
    undone = (App.program.update)(with_two, 7, owner_undo)
    saved = reopen(undone)
    repeat_undo = (App.program.update)(saved, 7, owner_undo)
    copied = (App.program.update)(repeat_undo, 7, owner_redo)
    repeat_copy = (App.program.update)(reopen(copied), 7, owner_redo)
    outcome(repeat_undo) == "already-folded" and visible(repeat_undo) == ["b"]
        and outcome(repeat_copy) == "already-folded" and visible(repeat_copy) == ["b", "a-redo"]
        and tombstones(repeat_copy) == ["a"]
}
