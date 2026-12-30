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

    ## Decode a single text field or return `fallback` on any shape failure.
    text_or : List(Entry), Str, Str -> Str
    text_or = |entries, name, fallback| match Form.text(entries, name) {
        Ok(value) => value
        Err(_) => fallback
    }

    ## Collect every text payload matching `name` in arrival order, skipping NonText entries.
    all_texts : List(Entry), Str -> List(Str)
    all_texts = |entries, name| {
        List.fold(entries, [], |acc, entry| {
            if entry.name != name {
                acc
            } else {
                match entry.value {
                    Text(body) => List.append(acc, body)
                    NonText => acc
                }
            }
        })
    }

    ## Return every entry name in arrival order, preserving duplicates for diagnostics.
    field_names : List(Entry) -> List(Str)
    field_names = |entries| List.fold(entries, [], |acc, entry| List.append(acc, entry.name))

    ## Distinct entry names that `allowed` does not list, in first-seen order.
    unexpected_fields : List(Entry), List(Str) -> List(Str)
    unexpected_fields = |entries, allowed| List.fold(entries, [], |extra, entry|
        if List.contains(allowed, entry.name) or List.contains(extra, entry.name) { extra } else { List.append(extra, entry.name) })

    ## How many of the required `names` fail their shape check.
    failure_count : List(Entry), List(Str) -> U64
    failure_count = |entries, names| List.len(Form.failures(entries, names))

    ## Return Bool.True when the failure reason is Missing.
    is_missing : Failure -> Bool
    is_missing = |failure| failure.reason == Missing

    ## Return Bool.True when the failure reason is Duplicate.
    is_duplicate : Failure -> Bool
    is_duplicate = |failure| failure.reason == Duplicate

    ## Return Bool.True when the failure reason is NotText.
    is_not_text : Failure -> Bool
    is_not_text = |failure| failure.reason == NotText

    ## Distinct entry names in first-seen arrival order.
    distinct_field_names : List(Entry) -> List(Str)
    distinct_field_names = |entries| List.fold(entries, [], |seen, entry|
        if List.contains(seen, entry.name) { seen } else { List.append(seen, entry.name) })

    ## Distinct entry names that appear more than once, in first-seen order.
    duplicate_fields : List(Entry) -> List(Str)
    duplicate_fields = |entries| List.keep_if(
        Form.distinct_field_names(entries),
        |name| Form.present_count(entries, name) > 1,
    )

    ## Distinct entry names that carry at least one NonText payload, in first-seen order.
    non_text_fields : List(Entry) -> List(Str)
    non_text_fields = |entries| List.fold(entries, [], |acc, entry|
        match entry.value {
            NonText => if List.contains(acc, entry.name) { acc } else { List.append(acc, entry.name) }
            Text(_) => acc
        })

    ## Return Bool.True when any entry carries a name absent from `allowed`.
    has_unexpected_fields : List(Entry), List(Str) -> Bool
    has_unexpected_fields = |entries, allowed| !List.is_empty(Form.unexpected_fields(entries, allowed))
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
        { name: "file", value: NonText },
        { name: "tag", value: Text("a") },
        { name: "tag", value: NonText },
        { name: "tag", value: Text("b") },
    ]
    Form.text_or(entries, "title", "default") == "hello"
        and Form.text_or(entries, "missing", "default") == "default"
        and Form.text_or(entries, "tag", "default") == "default"
        and Form.text_or(entries, "file", "default") == "default"
        and Form.all_texts(entries, "tag") == ["a", "b"]
        and Form.all_texts(entries, "missing") == []
        and Form.field_names(entries) == ["title", "file", "tag", "tag", "tag"]
}

expect {
    Form.is_missing({ field: "a", reason: Missing }) == Bool.True
        and Form.is_missing({ field: "a", reason: Duplicate }) == Bool.False
        and Form.is_duplicate({ field: "b", reason: Duplicate }) == Bool.True
        and Form.is_not_text({ field: "c", reason: NotText }) == Bool.True
}

expect {
    entries = [
        { name: "title", value: Text("hello") },
        { name: "file", value: NonText },
        { name: "tag", value: Text("a") },
        { name: "file", value: NonText },
        { name: "tag", value: Text("b") },
    ]
    Form.distinct_field_names(entries) == ["title", "file", "tag"]
        and Form.duplicate_fields(entries) == ["file", "tag"]
        and Form.non_text_fields(entries) == ["file"]
        and Form.has_unexpected_fields(entries, ["title", "file"]) == Bool.True
        and Form.has_unexpected_fields(entries, ["title", "file", "tag"]) == Bool.False
        and Form.distinct_field_names([]) == []
        and Form.duplicate_fields([]) == []
        and Form.non_text_fields([]) == []
}
