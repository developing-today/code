import json.JsonText

JsonBoundary1629z := {}.{}

# Surrogate pair decoding and lone-surrogate replacement with U+FFFD.
expect JsonText.plain("\"a\\uD83D\\uDE00b\"") == "a😀b"
expect JsonText.plain("\"\\uD83D\"") == "�"
expect JsonText.plain("\"\\uDE00\"") == "�"
expect JsonText.plain("\"line1\\nline2\\t\\\\\\\"\"") == "line1\nline2\t\\\""

# Validation across empty containers, nested objects, and malformed inputs.
expect JsonText.is_valid("{}") == Bool.True
    and JsonText.is_valid("[]") == Bool.True
    and JsonText.is_valid("{\"k\":[1,true,false,null,\"s\"]}") == Bool.True
    and JsonText.is_valid("") == Bool.False
    and JsonText.is_valid("{\"a\":1,}") == Bool.False
    and JsonText.is_valid("[1,2,]") == Bool.False
    and JsonText.is_valid("{\"unterminated\":1") == Bool.False

# Compaction, formatting, and container counts.
expect JsonText.compact(" { \"a\" : [ 1 , 2 , 3 ] , \"b\" : true } ") == Ok("{\"a\":[1,2,3],\"b\":true}")
expect JsonText.format("{}") == Ok(["{}"])
expect JsonText.member_count("{}") == Ok(0)
expect JsonText.member_count("{\"a\":1,\"b\":2,\"c\":3}") == Ok(3)
expect JsonText.element_count("[]") == Ok(0)
expect JsonText.element_count("[1,{\"x\":2},[3,4],null]") == Ok(4)

# Member lookup and nested path traversal (raw JSON and plain string).
doc : Str
doc = "{\"meta\":{\"title\":\"Hello\\nWorld\",\"ver\":2},\"tags\":[\"roc\",\"id\"]}"

expect JsonText.member(doc, "tags") == Ok("[\"roc\",\"id\"]")
    and JsonText.member(doc, "missing") == Err(NotFound)
    and JsonText.get_path(doc, ["meta", "ver"]) == Ok("2")
    and JsonText.get_path_plain(doc, ["meta", "title"]) == Ok("Hello\nWorld")
    and JsonText.get_path_plain(doc, ["meta", "absent"]) == Err(NotFound)
