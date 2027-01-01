import mind.App
import world.RocJson

MindTreeFixture := {}.{}

Edge : { id : Str, name : Str, parent : Str }

step : App.State, Str -> App.State
step = |state, command| (App.program.update)(state, 1, command)

field : RocJson, Str -> RocJson
field = |record_doc, key| match RocJson.get(record_doc, key) {
    Ok(v) => v
    Err(_) => crash "missing Mind Map field"
}

doc : App.State -> RocJson
doc = |state| match RocJson.decode((App.program.records)(state)) {
    Ok(v) => v
    Err(_) => crash "invalid Mind Map records"
}

raw_text : RocJson -> Str
raw_text = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => crash "expected Mind Map text"
}

edges : App.State -> List(Edge)
edges = |state| match RocJson.as_array(field(doc(state), "nodes")) {
    Err(_) => crash "expected a Mind Map node list"
    Ok(nodes) => List.map(nodes, |node| {
        parent = match field(node, "parent") {
            RocJson.Null => ""
            other => raw_text(other)
        }
        { id: raw_text(field(node, "id")), name: raw_text(field(node, "name")), parent }
    })
}

find_parent : List(Edge), Str -> Str
find_parent = |rows, id| match List.get(List.keep_if(rows, |row| row.id == id), 0) {
    Ok(row) => row.parent
    Err(_) => ""
}

## Independent bounded parent walk over public records. Cross links are not
## tree edges. Only distinct nonconflicting edits are expected to commute.
joins_root : List(Edge), Str, Str, U64 -> Bool
joins_root = |rows, root, current, fuel| {
    if current == root { Bool.True }
    else if current == "" or fuel == 0 { Bool.False }
    else { joins_root(rows, root, find_parent(rows, current), fuel - 1) }
}

rooted : App.State -> Bool
rooted = |state| {
    root = raw_text(field(doc(state), "root"))
    rows = edges(state)
    root != "" and List.any(rows, |row| row.id == root and row.parent == "") and
        List.all(rows, |row| {
            unique = List.len(List.keep_if(rows, |x| x.id == row.id)) == 1
            unique and row.id != "" and joins_root(rows, root, row.id, List.len(rows))
        })
}

reopen : App.State -> App.State
reopen = |state| (App.program.restore)((App.program.snapshot)(state))

initial = (App.program.init)(1)
u_q = "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"Q\"}"
v_q = "{\"kind\":\"Reparent\",\"id\":\"V\",\"new_parent\":\"Q\"}"
q_u = "{\"kind\":\"Reparent\",\"id\":\"Q\",\"new_parent\":\"U\"}"
rename = "{\"kind\":\"Rename\",\"id\":\"Q\",\"name\":\"Planting\"}"

expect {
    permutations = [[u_q, v_q, rename], [u_q, rename, v_q], [v_q, u_q, rename],
                    [v_q, rename, u_q], [rename, u_q, v_q], [rename, v_q, u_q]]
    reference = step(step(step(initial, u_q), v_q), rename)
    expected = edges(reference)
    List.any(expected, |row| row.id == "Q" and row.name == "Planting") and
    find_parent(expected, "U") == "Q" and find_parent(expected, "V") == "Q" and
    List.all(permutations, |commands| {
        final = List.fold(commands, { state: initial, valid: Bool.True }, |acc, command| {
            applied = step(acc.state, command)
            opened = reopen(applied)
            { state: opened, valid: acc.valid and rooted(applied) and
                rooted(opened) and edges(opened) == edges(applied) }
        })
        final.valid and edges(final.state) == expected
    })
}

expect {
    u_first = step(step(initial, u_q), q_u)
    q_first = step(step(initial, q_u), u_q)
    rooted(u_first) and rooted(q_first) and
        raw_text(field(doc(u_first), "outcome")) == "refused-cycle" and
        raw_text(field(doc(q_first), "outcome")) == "refused-cycle" and
        find_parent(edges(u_first), "U") == "Q" and
        find_parent(edges(q_first), "Q") == "U" and edges(u_first) != edges(q_first)
}

expect {
    bad = "{\"root\":\"R\",\"nodes\":[{\"id\":\"R\",\"name\":\"Root\",\"parent\":null,\"position\":[0,0]},{\"id\":\"a\",\"name\":\"a\",\"parent\":\"b\",\"position\":[1,0]},{\"id\":\"b\",\"name\":\"b\",\"parent\":\"a\",\"position\":[2,0]}]}"
    repaired = (App.program.restore)(bad)
    rooted(repaired) and (App.program.snapshot)(repaired) == (App.program.snapshot)(initial)
}
