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

expect JsonText.is_valid("{"ok":true,"n":1.50}") and !JsonText.is_valid("{"ok":}")

expect JsonText.member("{"alg":"HS256","exp":1893456000}", "alg") == Ok(""HS256"")
expect JsonText.member("{"alg":"HS256","exp":1893456000}", "exp") == Ok("1893456000")
expect JsonText.member("{"alg":"HS256"}", "missing") == Err(NotFound)
expect JsonText.member("[1,2,3]", "0") == Err(NotFound)

expect JsonText.member_plain("{"title":"caf\u00e9","count":3}", "title") == Ok("café")
expect JsonText.member_plain("{"title":"caf\u00e9","count":3}", "count") == Ok("3")
expect JsonText.member_plain("{"title":"caf\u00e9"}", "none") == Err(NotFound)
