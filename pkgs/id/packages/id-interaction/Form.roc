## Decode a stream of named fields without silently overwriting duplicates.
Form := {}.{
    Entry := { name : Str, value : [Text(Str), NonText] }.{}
    Failure := { field : Str, reason : [Missing, Duplicate, NotText] }.{}

    ## Match names exactly. Shape errors precede validation of the text.
    text : List(Entry), Str -> Try(Str, Failure)
    text = |entries, name| scan(entries, name, 0, Unseen)

    ## Report all shape failures in schema order, ignoring unrelated fields.
    failures : List(Entry), List(Str) -> List(Failure)
    failures = |entries, field_names| {
        List.fold(field_names, [], |problems, name|
            match Form.text(entries, name) {
                Ok(_) => problems
                Err(failure) => List.append(problems, failure)
            })
    }

    ## Decode an optional text field; duplicates and non-text entries still fail.
    optional_text : List(Entry), Str -> Try([Absent, Present(Str)], Failure)
    optional_text = |entries, name| match Form.text(entries, name) {
        Ok(value) => Ok(Present(value))
        Err(failure) => match failure.reason {
            Missing => Ok(Absent)
            Duplicate => Err(failure)
            NotText => Err(failure)
        }
    }

    ## Whether at least one entry in the stream matches `name` exactly.
    has_field : List(Entry), Str -> Bool
    has_field = |entries, name| List.fold(entries, Bool.False, |seen, entry|
        if seen { Bool.True } else { entry.name == name })

    ## Field names in stream order.
    names : List(Entry) -> List(Str)
    names = |entries| List.fold(entries, [], |acc, entry| List.append(acc, entry.name))

    ## Whether every required field decodes cleanly as a unique text entry.
    valid : List(Entry), List(Str) -> Bool
    valid = |entries, required| List.len(Form.failures(entries, required)) == 0
}

scan : List(Form.Entry), Str, U64, [Unseen, Seen(Str), Other] -> Try(Str, Form.Failure)
scan = |entries, name, index, found| match List.get(entries, index) {
    Err(_) => match found {
        Unseen => Err({ field: name, reason: Missing })
        Other => Err({ field: name, reason: NotText })
        Seen(value) => Ok(value)
    }
    Ok(entry) => {
        if entry.name != name {
            scan(entries, name, index + 1, found)
        } else {
            match found {
                Unseen => {
                    value = match entry.value {
                        Text(body) => Seen(body)
                        NonText => Other
                    }
                    scan(entries, name, index + 1, value)
                }
                _ => Err({ field: name, reason: Duplicate })
            }
        }
    }
}

expect Form.optional_text([{ name: "title", value: Text("hi") }], "note") == Ok(Absent)
expect Form.optional_text([{ name: "title", value: Text("hi") }], "title") == Ok(Present("hi"))
expect Form.optional_text([{ name: "file", value: NonText }], "file") == Err({ field: "file", reason: NotText })
expect Form.optional_text([{ name: "k", value: Text("a") }, { name: "k", value: Text("b") }], "k") == Err({ field: "k", reason: Duplicate })
expect Form.has_field([{ name: "title", value: Text("hi") }], "title") == Bool.True
expect Form.has_field([{ name: "title", value: Text("hi") }], "other") == Bool.False
expect Form.names([{ name: "a", value: Text("1") }, { name: "b", value: NonText }]) == ["a", "b"]
expect Form.valid([{ name: "a", value: Text("1") }], ["a"]) == Bool.True
expect Form.valid([{ name: "a", value: NonText }], ["a"]) == Bool.False
