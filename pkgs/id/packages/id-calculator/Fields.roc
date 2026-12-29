import Presentation

## Pure boundary for already-decoded input from face-specific adapters.
Fields := {}.{
    Entry := { name : Str, value : [Text(Str), NonText] }.{}
    ShapeFailure := { field : Str, reason : [Missing, Duplicate, NotText] }.{}
    Extracted := { operation : Str, left : Str, right : Str }.{}

    operation_field : Str
    operation_field = "operation"

    left_field : Str
    left_field = "left"

    right_field : Str
    right_field = "right"

    ## Canonical required field names in validation order.
    required_fields : List(Str)
    required_fields = [operation_field, left_field, right_field]

    ## Construct a text-valued field entry for face-specific adapters.
    text_entry : Str, Str -> Entry
    text_entry = |name, text| { name, value: Text(text) }

    ## Extract and validate the three canonical fields without running evaluation.
    extract : List(Entry) -> Try(Extracted, ShapeFailure)
    extract = |entries| {
        match collect(entries, operation_field, 0, Unseen) {
            Err(failure) => Err(failure)
            Ok(operation) =>
                match collect(entries, left_field, 0, Unseen) {
                    Err(failure) => Err(failure)
                    Ok(left) =>
                        match collect(entries, right_field, 0, Unseen) {
                            Err(failure) => Err(failure)
                            Ok(right) => Ok({ operation, left, right })
                        }
                }
        }
    }

    submit : List(Entry) -> Try(Presentation.Response, ShapeFailure)
    submit = |entries| match extract(entries) {
        Err(failure) => Err(failure)
        Ok(extracted) => Ok(Presentation.submit(extracted.operation, extracted.left, extracted.right))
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

expect {
    entries = [
        Fields.text_entry("ignored", "extra"),
        Fields.text_entry(Fields.right_field, "9"),
        Fields.text_entry(Fields.operation_field, "multiply"),
        Fields.text_entry(Fields.left_field, "4"),
    ]
    match Fields.extract(entries) {
        Ok(extracted) => Fields.required_fields == ["operation", "left", "right"]
            and extracted.operation == "multiply"
            and extracted.left == "4"
            and extracted.right == "9"
        Err(_) => Bool.False
    }
}
