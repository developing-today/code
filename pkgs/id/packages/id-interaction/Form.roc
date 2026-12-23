## Decode a stream of named fields without silently overwriting duplicates.
Form := {}.{
    Entry := { name : Str, value : [Text(Str), NonText] }.{}
    Failure := { field : Str, reason : [Missing, Duplicate, NotText] }.{}

    ## Match names exactly. Shape errors precede validation of the text.
    text : List(Entry), Str -> Try(Str, Failure)
    text = |entries, name| scan(entries, name, 0, Unseen)

    ## Report all shape failures in schema order, ignoring unrelated fields.
    failures : List(Entry), List(Str) -> List(Failure)
    failures = |entries, names| {
        List.fold(names, [], |problems, name|
            match Form.text(entries, name) {
                Ok(_) => problems
                Err(failure) => List.append(problems, failure)
            })
    }

    ## Decode an optional text field: return Ok(Absent) when missing while
    ## preserving Duplicate and NotText shape failures.
    optional_text : List(Entry), Str -> Try([Present(Str), Absent], Failure)
    optional_text = |entries, name| match Form.text(entries, name) {
        Ok(value) => Ok(Present(value))
        Err(failure) => match failure.reason {
            Missing => Ok(Absent)
            _ => Err(failure)
        }
    }

    ## Return Bool.True when every required field in schema order decodes cleanly.
    is_valid : List(Entry), List(Str) -> Bool
    is_valid = |entries, names| all_valid(entries, names, 0)

    ## Count how many entries carry the exact given field name.
    present_count : List(Entry), Str -> U64
    present_count = |entries, name| {
        List.fold(entries, 0, |acc, entry| if entry.name == name { acc + 1 } else { acc })
    }

    ## Return Bool.True when at least one entry matches the exact field name.
    has_field : List(Entry), Str -> Bool
    has_field = |entries, name| Form.present_count(entries, name) > 0

    ## Return Bool.True when the field is present once with a text payload.
    has_text : List(Entry), Str -> Bool
    has_text = |entries, name| match Form.text(entries, name) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Decode an optional text field with a default fallback when Missing.
    ## Still fails on Duplicate or NotText shape errors.
    text_or : List(Entry), Str, Str -> Try(Str, Failure)
    text_or = |entries, name, fallback| match Form.optional_text(entries, name) {
        Ok(Present(value)) => Ok(value)
        Ok(Absent) => Ok(fallback)
        Err(failure) => Err(failure)
    }

    ## Collect all text payloads for a repeatable field in input order.
    ## Returns Ok([]) when absent; fails with NotText if any matching entry is NonText.
    all_texts : List(Entry), Str -> Try(List(Str), Failure)
    all_texts = |entries, name| collect_texts(entries, name, 0, [])

    ## Return distinct field names present in entries in first-seen order.
    field_names : List(Entry) -> List(Str)
    field_names = |entries| List.fold(entries, [], |seen, entry|
        if List.contains(seen, entry.name) { seen } else { List.append(seen, entry.name) })

    ## Return distinct field names present in entries that are not in allowed, in first-seen order.
    unexpected_fields : List(Entry), List(Str) -> List(Str)
    unexpected_fields = |entries, allowed| List.fold(Form.field_names(entries), [], |extra, name|
        if List.contains(allowed, name) { extra } else { List.append(extra, name) })

    ## Count schema-order shape failures for the requested required field names.
    failure_count : List(Entry), List(Str) -> U64
    failure_count = |entries, names| List.len(Form.failures(entries, names))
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

collect_texts : List(Form.Entry), Str, U64, List(Str) -> Try(List(Str), Form.Failure)
collect_texts = |entries, name, index, values| match List.get(entries, index) {
    Err(_) => Ok(values)
    Ok(entry) => {
        if entry.name != name {
            collect_texts(entries, name, index + 1, values)
        } else {
            match entry.value {
                Text(body) => collect_texts(entries, name, index + 1, List.append(values, body))
                NonText => Err({ field: name, reason: NotText })
            }
        }
    }
}

all_valid : List(Form.Entry), List(Str), U64 -> Bool
all_valid = |entries, names, index| match List.get(names, index) {
    Err(_) => Bool.True
    Ok(name) => match Form.text(entries, name) {
        Ok(_) => all_valid(entries, names, index + 1)
        Err(_) => Bool.False
    }
}

expect {
    entries = [
        { name: "title", value: Text("hello") },
        { name: "file", value: NonText },
        { name: "tag", value: Text("a") },
        { name: "tag", value: Text("b") },
    ]
    Form.has_field(entries, "title") == Bool.True
        and Form.has_field(entries, "missing") == Bool.False
        and Form.present_count(entries, "tag") == 2
        and Form.has_text(entries, "title") == Bool.True
        and Form.has_text(entries, "file") == Bool.False
        and Form.has_text(entries, "tag") == Bool.False
        and Form.is_valid(entries, ["title"]) == Bool.True
        and Form.is_valid(entries, ["title", "missing"]) == Bool.False
}

expect {
    entries = [{ name: "title", value: Text("hello") }]
    match Form.optional_text(entries, "note") {
        Ok(Absent) => Bool.True
        _ => Bool.False
    }
}

expect {
    entries = [{ name: "title", value: Text("hello") }]
    match Form.optional_text(entries, "title") {
        Ok(Present(v)) => v == "hello"
        _ => Bool.False
    }
}

expect {
    entries = [{ name: "file", value: NonText }]
    match Form.optional_text(entries, "file") {
        Err(f) => f.reason == NotText
        _ => Bool.False
    }
}

expect {
    entries = [
        { name: "title", value: Text("hello") },
        { name: "tag", value: Text("a") },
        { name: "tag", value: Text("b") },
        { name: "file", value: NonText },
    ]
    Form.text_or(entries, "title", "default") == Ok("hello")
        and Form.text_or(entries, "missing", "default") == Ok("default")
        and Form.text_or(entries, "tag", "default") == Err({ field: "tag", reason: Duplicate })
        and Form.text_or(entries, "file", "default") == Err({ field: "file", reason: NotText })
        and Form.all_texts(entries, "tag") == Ok(["a", "b"])
        and Form.all_texts(entries, "missing") == Ok([])
        and Form.all_texts(entries, "file") == Err({ field: "file", reason: NotText })
        and Form.field_names(entries) == ["title", "tag", "file"]
        and Form.unexpected_fields(entries, ["title"]) == ["tag", "file"]
        and Form.failure_count(entries, ["title", "missing", "file"]) == 2
}
