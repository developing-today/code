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
