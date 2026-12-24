import json.JsonText

Consumer := {}.{}

expect JsonText.plain("\"x\\uD83D\\uDE00y\"") == "x😀y"

expect JsonText.plain("\"\\uD800\\uDC00\\uDBFF\\uDFFF\"") == "𐀀􏿿"

expect JsonText.plain("\"\\uD83D\\u0041\\uDE00\"") == "�A�"

expect JsonText.plain("\"\\uD83D\\n\\uDE00\"") == "�\n�"

expect JsonText.members("{\"\\uD83D\\uDE00\":1.50,\"😀\":2}") == [
    { key: "😀", value: "1.50" },
    { key: "😀", value: "2" },
]

expect JsonText.format("\"\\uD83D\\uDE00\"") == Ok(["\"\\uD83D\\uDE00\""])

expect JsonText.compact(" { \"\\uD83D\\uDE00\" : [ 1.50 , null ] } ") == Ok("{\"\\uD83D\\uDE00\":[1.50,null]}")

expect JsonText.is_valid("{\"\\uD83D\\uDE00\":1}") == Bool.True

expect JsonText.is_valid("{\"\\uD83D\\uDE00\":}") == Bool.False

expect JsonText.member("{\"\\uD83D\\uDE00\":1.50,\"other\":true}", "😀") == Ok("1.50")

expect JsonText.member("{\"\\uD83D\\uDE00\":1.50}", "absent") == Err(NotFound)

expect JsonText.member_count("{\"a\":1,\"b\":{\"c\":2}}") == Ok(2)

expect JsonText.element_count("[10, 20, 30]") == Ok(3)

expect JsonText.get_path("{\"\\uD83D\\uDE00\":{\"nested\":\"ok\\n!\"}}", ["😀", "nested"]) == Ok("\"ok\\n!\"")

expect JsonText.get_path_plain("{\"\\uD83D\\uDE00\":{\"nested\":\"ok\\n!\"}}", ["😀", "nested"]) == Ok("ok\n!")

expect JsonText.get_path_plain("{\"\\uD83D\\uDE00\":1.50}", ["😀", "missing"]) == Err(NotFound)
