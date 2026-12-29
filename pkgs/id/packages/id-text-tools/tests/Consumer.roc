# ABI.md drift audit (2026-12-26): pure Roc package consumer `expect` test module
# (`text.EditSpan`, `text.AsciiWords`); declares no `platform` header, host FFI
# bindings, or `program` record and does not drift from `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.
import text.LineWrap
import text.EditSpan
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

edit_is : Str, Str, (U64, U64, U64) -> Bool
edit_is = |a, b, expected| match EditSpan.between(a, b) {
    Ok(span) => (span.start, span.old_end, span.new_end) == expected
    Err(_) => Bool.False
}

expect edit_is("alpha", "alpXha", (3, 3, 4)) and
    edit_is("alpXha", "alpha", (3, 4, 3)) and
    edit_is("identical", "identical", (9, 9, 9)) and
    edit_is("", "🌱", (0, 0, 4))

expect edit_is("xéz", "xêz", (1, 3, 3)) and
    edit_is("é!", "Ω!", (0, 2, 2)) and
    edit_is("a🙂🌱", "ab🌱", (1, 5, 2)) and
    edit_is("aa", "aaa", (2, 2, 3))

expect {
    exact = Str.join_with(List.repeat("x", 4096), "")
    wide = Str.join_with(List.repeat("x", 4097), "")
    match (EditSpan.between(exact, ""), EditSpan.between(exact, wide), EditSpan.between(wide, exact)) {
        (Ok(span), Err(EditSpan.Failure.TooManyBytes), Err(EditSpan.Failure.TooManyBytes)) =>
            span.start == 0 and span.old_end == 4096 and span.new_end == 0
        _ => Bool.False
    }
}

expect {
    ascii = Str.join_with(List.repeat("x", 4093), "")
    tail = Str.join_with([ascii, "é"], "")
    left = Str.join_with(["A", tail], "")
    right = Str.join_with(["B", tail], "")
    edit_is(left, right, (0, 1, 1))
    and edit_is(right, tail, (0, 1, 0))
}

expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Snake) == Ok("http_server2_mode")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Dot) == Ok("http.server2.mode")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Camel) == Ok("httpServer2Mode")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Pascal) == Ok("HttpServer2Mode")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Title) == Ok("Http Server2 Mode")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Constant) == Ok("HTTP_SERVER2_MODE")
expect AsciiWords.convert("HTTPServer2Mode", 15, AsciiWords.Style.Kebab) == AsciiWords.slug("HTTPServer2Mode", 15)
expect AsciiWords.convert("  --  ", 6, AsciiWords.Style.Camel) == Ok("")
    and AsciiWords.convert("  --  ", 6, AsciiWords.Style.Constant) == Ok("")
expect AsciiWords.convert("12Volt DC", 9, AsciiWords.Style.Pascal) == Ok("12VoltDc")
expect match (AsciiWords.convert("café✓URL", 11, AsciiWords.Style.Title),
    AsciiWords.convert("café✓URL", 10, AsciiWords.Style.Title)) {
    (Ok("Caf Url"), Err(OverByteBudget)) => Bool.True
    _ => Bool.False
}

expect {
    text = "Aé猫🙂Z"
    ends = [0.U64, 1, 1, 3, 3, 3, 6, 6, 6, 6, 10, 11]
    List.all(List.map_with_index(ends, |expected, budget| match EditSpan.prefix_boundary(text, budget) {
        Ok(actual) => actual == expected
        _ => Bool.False
    }), |covered| covered)
}

expect match (EditSpan.prefix_boundary("", 0),
    EditSpan.prefix_boundary("猫", 18446744073709551615),
    EditSpan.prefix_boundary("猫", 0)) {
    (Ok(0), Ok(3), Ok(0)) => Bool.True
    _ => Bool.False
}

expect {
    maxed = Str.repeat("é", 2048)
    oversized = Str.repeat("é", 2049)
    match (EditSpan.prefix_boundary(maxed, 4095), EditSpan.prefix_boundary(maxed, 4096),
        EditSpan.prefix_boundary(oversized, 0)) {
        (Ok(4094), Ok(4096), Err(EditSpan.Failure.TooManyBytes)) => Bool.True
        _ => Bool.False
    }
}

expect {
    text = "Aé猫🙂Z"
    starts = [11.U64, 10, 10, 10, 10, 6, 6, 6, 3, 3, 1, 0]
    List.all(List.map_with_index(starts, |expected, budget| match EditSpan.suffix_boundary(text, budget) {
        Ok(actual) => actual == expected
        _ => Bool.False
    }), |covered| covered)
}

expect match (EditSpan.suffix_boundary("", 0),
    EditSpan.suffix_boundary("猫", 18446744073709551615),
    EditSpan.suffix_boundary("猫", 0)) {
    (Ok(0), Ok(0), Ok(3)) => Bool.True
    _ => Bool.False
}

expect {
    maxed = Str.repeat("é", 2048)
    oversized = Str.repeat("é", 2049)
    match (EditSpan.suffix_boundary(maxed, 4095), EditSpan.suffix_boundary(maxed, 4096),
        EditSpan.suffix_boundary(oversized, 0)) {
        (Ok(2), Ok(0), Err(EditSpan.Failure.TooManyBytes)) => Bool.True
        _ => Bool.False
    }
}

expect {
    edges = [0.U64, 1, 3, 7, 10, 11]
    offsets = List.map_with_index(List.repeat(Bool.True, 12), |_, i| i)
    List.all(offsets, |lo| List.all(offsets, |hi| {
        first = List.fold(edges, 11.U64, |best, edge| if edge >= lo and edge < best { edge } else { best })
        stop = List.fold(edges, 0.U64, |best, edge| if edge <= hi and edge > best { edge } else { best })
        match EditSpan.contained_window("aé🙂中z", lo, hi) {
            Ok(EditSpan.Window.Bytes(selected)) => lo <= hi and first < stop and selected.start == first and selected.stop == stop
            Ok(EditSpan.Window.Empty) => lo <= hi and first >= stop
            Err(EditSpan.WindowFailure.InvalidRange) => lo > hi
            _ => Bool.False
        }
    }))
}

expect match (EditSpan.contained_window("", 0, 0), EditSpan.contained_window("a", 0, 2),
    EditSpan.contained_window(Str.join_with(List.repeat("x", 4097), ""), 0, 1),
    EditSpan.contained_window(Str.join_with(List.repeat("x", 4096), ""), 4095, 4096)) {
    (Ok(EditSpan.Window.Empty), Err(EditSpan.WindowFailure.InvalidRange), Err(EditSpan.WindowFailure.TooManyBytes),
        Ok(EditSpan.Window.Bytes(selected))) => selected.start == 4095 and selected.stop == 4096
    _ => Bool.False
}

expect match (
    EditSpan.replace_range("aé🙂z", 1, 7, "Ω"),
    EditSpan.replace_range("aé🙂z", 3, 3, "!"),
    EditSpan.replace_range("aé🙂z", 3, 7, ""),
    EditSpan.replace_range("aé🙂z", 2, 2, "x"),
    EditSpan.replace_range("aé🙂z", 4, 1, ""),
    EditSpan.replace_range("aé🙂z", 0, 9, ""),
) {
    (Ok("aΩz"), Ok("aé!🙂z"), Ok("aéz"), Err(EditSpan.ReplaceFailure.SplitScalar),
        Err(EditSpan.ReplaceFailure.InvalidRange), Err(EditSpan.ReplaceFailure.InvalidRange)) => Bool.True
    _ => Bool.False
}

expect {
    full_replace_fixture = Str.from_utf8_lossy(List.repeat(65, 4096))
    match (EditSpan.replace_range(full_replace_fixture, 4096, 4096, "B"),
        EditSpan.replace_range(full_replace_fixture, 0, 4096, "🙂")) {
        (Err(EditSpan.ReplaceFailure.TooManyBytes), Ok("🙂")) => Bool.True
        _ => Bool.False
    }
}

span_round_trip : Str, Str -> Bool
span_round_trip = |before_text, after_text| match EditSpan.between(before_text, after_text) {
    Err(_) => Bool.False
    Ok(delta) => {
        old_bytes = Str.to_utf8(before_text)
        new_bytes = Str.to_utf8(after_text)
        if delta.start > delta.old_end or delta.start > delta.new_end
            or delta.old_end > List.len(old_bytes) or delta.new_end > List.len(new_bytes) { Bool.False }
        else {
            old_middle = List.take_first(List.drop_first(old_bytes, delta.start), delta.old_end - delta.start)
            new_middle = List.take_first(List.drop_first(new_bytes, delta.start), delta.new_end - delta.start)
            match (
                EditSpan.replace_range(before_text, delta.start, delta.old_end, Str.from_utf8_lossy(new_middle)),
                EditSpan.replace_range(after_text, delta.start, delta.new_end, Str.from_utf8_lossy(old_middle)),
            ) {
                (Ok(forward_text), Ok(reverse_text)) => forward_text == after_text and reverse_text == before_text
                _ => Bool.False
            }
        }
    }
}

expect {
    span_fixtures = ["", "a", "é", "ê", "中", "🙂", "🙃", "aé🙂z", "aê🙃z", "éaé", "中é中", "e\u(0301)"]
    List.all(span_fixtures, |left| List.all(span_fixtures, |right| span_round_trip(left, right)))
}

expect {
    cap_start = Str.repeat("a", 4092)
    span_round_trip(Str.join_with([cap_start, "🙂"], ""), Str.join_with([cap_start, "🙃"], ""))
}

expect match (
    EditSpan.slice_exact("aé🙂中z", 1, 10),
    EditSpan.slice_exact("aé🙂中z", 3, 7),
    EditSpan.slice_exact("aé🙂中z", 11, 11),
    EditSpan.slice_exact("aé🙂中z", 2, 2),
    EditSpan.slice_exact("aé🙂中z", 3, 6),
    EditSpan.slice_exact("aé🙂中z", 8, 12),
    EditSpan.slice_exact(Str.repeat("a", 4097), 0, 0),
) {
    (Ok("é🙂中"), Ok("🙂"), Ok(""), Err(EditSpan.ReplaceFailure.SplitScalar),
        Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.InvalidRange),
        Err(EditSpan.ReplaceFailure.TooManyBytes)) => Bool.True
    _ => Bool.False
}

expect {
    slice_glyphs = ["a", "é", "🙂", "中", "z"]
    slice_edges = [0.U64, 1, 3, 7, 10, 11]
    slice_offsets = List.map_with_index(List.repeat(Bool.True, 13), |_, i| i)
    slice_index_at = |offset| List.fold(slice_edges, 0.U64, |count, edge|
        if edge < offset { count + 1 } else { count })
    List.all(slice_offsets, |lo| List.all(slice_offsets, |hi| {
        in_range = lo <= hi and hi <= 11
        scalar_aligned = List.any(slice_edges, |edge| edge == lo) and List.any(slice_edges, |edge| edge == hi)
        match EditSpan.slice_exact("aé🙂中z", lo, hi) {
            Err(EditSpan.ReplaceFailure.InvalidRange) => !in_range
            Err(EditSpan.ReplaceFailure.SplitScalar) => in_range and !scalar_aligned
            Ok(actual_slice) => if in_range and scalar_aligned {
                first = slice_index_at(lo)
                last = slice_index_at(hi)
                actual_slice == Str.join_with(List.take_first(List.drop_first(slice_glyphs, first), last - first), "")
            } else { Bool.False }
            _ => Bool.False
        }
    }))
}

expect match (
    AsciiWords.slug_preview("HTTPServer2Mode", 15, 12),
    AsciiWords.slug_preview("HTTPServer2Mode", 15, 11),
    AsciiWords.slug_preview("big tiny x", 10, 1),
    AsciiWords.slug_preview(" -- ", 4, 0),
    AsciiWords.slug_preview("a", 1, 0),
    AsciiWords.slug_preview("ab", 1, 0),
    AsciiWords.slug_preview("a—b", 5, 18446744073709551615),
) {
    (Ok(at_boundary), Ok(below_boundary), Ok(no_skip), Ok(empty_slug), Ok(zero_output), Err(OverByteBudget), Ok(uncapped)) =>
        at_boundary.slug == "http-server2" and at_boundary.omitted_words == 1
        and below_boundary.slug == "http" and below_boundary.omitted_words == 2
        and no_skip.slug == "" and no_skip.omitted_words == 3
        and empty_slug.slug == "" and empty_slug.omitted_words == 0
        and zero_output.slug == "" and zero_output.omitted_words == 1
        and uncapped.slug == "a-b" and uncapped.omitted_words == 0
    _ => Bool.False
}

expect {
    fixture_texts = ["", "---", "blue", "short verylong x", "HTTPServer2Mode", "a—b_2", "A_B-C.D", "room42Next"]
    budgets = List.map_with_index(List.repeat(Bool.True, 31), |_, i| i)
    List.all(fixture_texts, |source_text| match AsciiWords.split(source_text, 64) {
        Ok(words) => {
            lengths = List.map_with_index(List.repeat(Bool.True, List.len(words) + 1), |_, i| i)
            List.all(budgets, |byte_cap| {
                whole_prefix = List.fold(lengths, 0.U64, |best_count, candidate_count| {
                    candidate_slug = Str.join_with(List.take_first(words, candidate_count), "-")
                    if Str.count_utf8_bytes(candidate_slug) <= byte_cap { candidate_count } else { best_count }
                })
                match AsciiWords.slug_preview(source_text, 64, byte_cap) {
                    Ok(preview) => preview.slug == Str.join_with(List.take_first(words, whole_prefix), "-")
                        and preview.omitted_words == List.len(words) - whole_prefix
                    _ => Bool.False
                }
            })
        }
        _ => Bool.False
    })
}

expect {
    browser_text = "aé🙂z"
    boundaries = [(0.U64, 0.U64), (1, 1), (3, 2), (7, 4), (8, 5)]
    List.all(boundaries, |(bytes_at, units_at)|
        match (EditSpan.byte_to_utf16(browser_text, bytes_at), EditSpan.utf16_to_byte(browser_text, units_at)) {
            (Ok(actual_units), Ok(actual_bytes)) => actual_units == units_at and actual_bytes == bytes_at
            _ => Bool.False
        })
        and match (
            EditSpan.byte_to_utf16(browser_text, 2),
            EditSpan.byte_to_utf16(browser_text, 9),
            EditSpan.utf16_to_byte(browser_text, 3),
            EditSpan.utf16_to_byte(browser_text, 6),
            EditSpan.utf16_to_byte("", 0),
            EditSpan.utf16_to_byte("€", 1),
        ) {
            (Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.InvalidRange),
                Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.InvalidRange), Ok(0), Ok(3)) => Bool.True
            _ => Bool.False
        }
}

expect {
    # ASCII, two-byte combining mark, three-byte symbol, then a ZWJ emoji.
    mixed_text = "é€👩‍💻!"
    boundaries = [(0.U64, 0.U64), (1, 1), (3, 2), (6, 3), (10, 5), (13, 6), (17, 8), (18, 9)]
    byte_offsets = List.map_with_index(List.repeat(Bool.True, 19), |_, offset| offset)
    unit_offsets = List.map_with_index(List.repeat(Bool.True, 10), |_, offset| offset)
    List.all(byte_offsets, |offset| {
        matches = List.keep_if(boundaries, |(bytes_at, _)| bytes_at == offset)
        match (List.first(matches), EditSpan.byte_to_utf16(mixed_text, offset)) {
            (Ok((_, expected_units)), Ok(actual_units)) => expected_units == actual_units
            (Err(_), Err(EditSpan.ReplaceFailure.SplitScalar)) => Bool.True
            _ => Bool.False
        }
    }) and List.all(unit_offsets, |offset| {
        matches = List.keep_if(boundaries, |(_, units_at)| units_at == offset)
        match (List.first(matches), EditSpan.utf16_to_byte(mixed_text, offset)) {
            (Ok((expected_bytes, _)), Ok(actual_bytes)) => expected_bytes == actual_bytes
            (Err(_), Err(EditSpan.ReplaceFailure.SplitScalar)) => Bool.True
            _ => Bool.False
        }
    })
}

expect {
    exactly_max = Str.join_with(List.repeat("🙂", 1024), "")
    oversized = Str.concat(exactly_max, "z")
    match (
        EditSpan.utf16_to_byte(exactly_max, 2048),
        EditSpan.byte_to_utf16(exactly_max, 4096),
        EditSpan.utf16_to_byte(exactly_max, 2047),
        EditSpan.byte_to_utf16(exactly_max, 4095),
        EditSpan.utf16_to_byte(oversized, 0),
        EditSpan.byte_to_utf16(oversized, 0),
    ) {
        (Ok(4096), Ok(2048), Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.SplitScalar),
            Err(EditSpan.ReplaceFailure.TooManyBytes), Err(EditSpan.ReplaceFailure.TooManyBytes)) => Bool.True
        _ => Bool.False
    }
}

expect {
    selection_text = "aé🙂z"
    match (
        EditSpan.utf16_range_to_bytes(selection_text, 2, 4),
        EditSpan.utf16_range_to_bytes(selection_text, 4, 4),
        EditSpan.utf16_range_to_bytes(selection_text, 0, 5),
        EditSpan.utf16_range_to_bytes(selection_text, 4, 2),
        EditSpan.utf16_range_to_bytes(selection_text, 3, 4),
        EditSpan.utf16_range_to_bytes(selection_text, 2, 3),
        EditSpan.utf16_range_to_bytes(selection_text, 4, 6),
    ) {
        (Ok(emoji_range), Ok(cursor), Ok(full_range), Err(EditSpan.ReplaceFailure.InvalidRange),
            Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.SplitScalar),
            Err(EditSpan.ReplaceFailure.InvalidRange)) =>
                emoji_range.start == 3 and emoji_range.stop == 7
                    and cursor.start == 7 and cursor.stop == 7
                    and full_range.start == 0 and full_range.stop == 8
                    and match EditSpan.slice_exact(selection_text, emoji_range.start, emoji_range.stop) {
                        Ok(piece) => piece == "🙂"
                        _ => Bool.False
                    }
        _ => Bool.False
    }
}

expect {
    browser_fixture = "aé🙂€z"
    conversion_table = [0.U64, 1, 3, 99, 7, 10, 11]
    browser_points = [0.U64, 1, 2, 3, 4, 5, 6, 7]
    List.all(browser_points, |lo| List.all(browser_points, |hi| {
        expected_start = List.get(conversion_table, lo) ?? 100
        expected_stop = List.get(conversion_table, hi) ?? 100
        match EditSpan.utf16_range_to_bytes(browser_fixture, lo, hi) {
            Ok(range) => lo <= hi and expected_start < 99 and expected_stop < 99
                and range.start == expected_start and range.stop == expected_stop
            Err(EditSpan.ReplaceFailure.InvalidRange) => lo > hi or expected_start == 100
                or (expected_start < 99 and expected_stop == 100)
            Err(EditSpan.ReplaceFailure.SplitScalar) => lo <= hi and expected_start < 100
                and (expected_start == 99 or expected_stop == 99)
            _ => Bool.False
        }
    }))
}

expect LineWrap.next_column_after_word(3, 2, 6) == Ok({ wrapped: Bool.False, column: 6 })
    and LineWrap.next_column_after_word(3, 2, 5) == Ok({ wrapped: Bool.True, column: 2 })
expect LineWrap.line_count_for_len(5, 0) == Err(ZeroWidth)
