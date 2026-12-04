import Presentation

## Pure boundary for already-decoded input from face-specific adapters.
Fields := {}.{
    Entry := { name : Str, value : [Text(Str), NonText] }.{}
    ShapeFailure := { field : Str, reason : [Missing, Duplicate, NotText] }.{}

    submit : List(Entry) -> Try(Presentation.Response, ShapeFailure)
    submit = |entries| {
        match collect(entries, "operation", 0, Unseen) {
            Err(failure) => Err(failure)
            Ok(operation) =>
                match collect(entries, "left", 0, Unseen) {
                    Err(failure) => Err(failure)
                    Ok(left) =>
                        match collect(entries, "right", 0, Unseen) {
                            Err(failure) => Err(failure)
                            Ok(right) => Ok(Presentation.submit(operation, left, right))
                        }
                }
        }
    }
}

## Unrelated fields do not participate. On each canonical field, a duplicate
## wins over value shape regardless of arrival order.
collect : List(Fields.Entry), Str, U64, [Unseen, SeenText(Str), SeenNonText] -> Try(Str, Fields.ShapeFailure)
collect = |entries, name, index, seen| match List.get(entries, index) {
    Err(_) => match seen {
        Unseen => Err({ field: name, reason: Missing })
        SeenNonText => Err({ field: name, reason: NotText })
        SeenText(value) => Ok(value)
    }
    Ok(entry) => {
        if entry.name != name {
            collect(entries, name, index + 1, seen)
        } else {
            match seen {
                Unseen => {
                    next = match entry.value {
                        Text(value) => SeenText(value)
                        NonText => SeenNonText
                    }
                    collect(entries, name, index + 1, next)
                }
                _ => Err({ field: name, reason: Duplicate })
            }
        }
    }
}

expect match Fields.submit([
    { name: "right", value: Text("3") },
    { name: "operation", value: Text("divide") },
    { name: "left", value: Text("-7") },
]) {
    Ok(response) => match response.outcome {
        Ok(value) => value == "-2" and response.summary == "Result: -2"
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

expect match Fields.submit([
    { name: "operation", value: Text("power") },
    { name: "left", value: Text("1") },
]) {
    Err(failure) => failure.field == "right" and failure.reason == Missing
    Ok(_) => Bool.False
}

expect match Fields.submit([
    { name: "operation", value: Text("add") },
    { name: "left", value: NonText },
    { name: "left", value: Text("1") },
    { name: "right", value: Text("2") },
]) {
    Err(failure) => failure.field == "left" and failure.reason == Duplicate
    Ok(_) => Bool.False
}

expect match Fields.submit([
    { name: "operation", value: Text("add") },
    { name: "left", value: Text("1") },
    { name: "right", value: NonText },
]) {
    Err(failure) => failure.field == "right" and failure.reason == NotText
    Ok(_) => Bool.False
}
