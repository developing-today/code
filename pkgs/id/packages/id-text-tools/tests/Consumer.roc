import text.AsciiWords

Consumer := {}.{}

expect AsciiWords.split("HTTPServer2Mode", 15) == Ok(["http", "server2", "mode"])
    and AsciiWords.slug("userID HTTP", 11) == Ok("user-id-http")

expect AsciiWords.slug("Hello, World_App!", 17) == Ok("hello-world-app")
    and AsciiWords.slug("  --  ", 6) == Ok("")
    and AsciiWords.split("", 0) == Ok([])

expect match (AsciiWords.slug("café✓URL", 11), AsciiWords.slug("café✓URL", 10)) {
    (Ok("caf-url"), Err(OverByteBudget)) => Bool.True
    _ => Bool.False
}

expect {
    exact = Str.from_utf8_lossy(List.repeat(65, 4096))
    too_long = Str.concat(exact, "A")
    match (AsciiWords.slug(exact, 4096), AsciiWords.slug(too_long, 5000), AsciiWords.slug("one", 0)) {
        (Ok(result), Err(OverByteBudget), Err(OverByteBudget)) =>
            Str.count_utf8_bytes(result) == 4096 and result == Str.from_utf8_lossy(List.repeat(97, 4096))
        _ => Bool.False
    }
}
