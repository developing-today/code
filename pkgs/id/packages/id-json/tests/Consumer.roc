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
