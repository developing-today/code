import pdf.Pdf

Consumer := {}.{}

Line : { text : Str, byte : U64, index : U64 }

document = Pdf.doc("", [
    Pdf.paragraph("First sheet"),
    Pdf.page_break,
    Pdf.paragraph("Second sheet"),
    Pdf.page_break,
    Pdf.paragraph("Third sheet"),
])

## Derive offsets from scanning the public output line by line rather
## than calling Pdf's padding or offset helpers.
index_lines : Str -> List(Line)
index_lines = |source| {
    result = List.fold_with_index(Str.split_on(source, "\n"), { next: 0.U64, lines: [] }, |acc, text, index| {
        row : Line
        row = { text, byte: acc.next, index }
        { next: acc.next + Str.count_utf8_bytes(text) + 1, lines: List.append(acc.lines, row) }
    })
    result.lines
}

at : List(Line), U64 -> Str
at = |lines, i| (List.get(lines, i) ?? { text: "", byte: 0, index: 0 }).text

xref_consistent : Str -> Bool
xref_consistent = |source| {
    lines = index_lines(source)
    objects = List.keep_if(lines, |row| Str.ends_with(row.text, " 0 obj"))
    tables = List.keep_if(lines, |row| row.text == "xref")
    match List.first(tables) {
        Ok(xref) => {
            entries = List.len(objects) + 1
            checked = List.fold_with_index(objects, Bool.True, |ok, row, i| {
                num = U64.to_str(i + 1)
                offset = U64.to_str(row.byte)
                digits = Str.count_utf8_bytes(offset)
                file_entry = at(lines, xref.index + 3 + i)
                if digits > 10 { Bool.False } else {
                    padding = Str.join_with(List.repeat("0", 10 - digits), "")
                    ok and row.text == "${num} 0 obj" and row.byte < xref.byte and
                        file_entry == "${padding}${offset} 00000 n "
                }
            })
            List.len(tables) == 1 and entries > 1 and at(lines, 0) == "%PDF-1.4" and
                at(lines, xref.index + 1) == "0 ${U64.to_str(entries)}" and
                at(lines, xref.index + 2) == "0000000000 65535 f " and
                at(lines, xref.index + 2 + entries) == "trailer" and
                Str.ends_with(source, "startxref\n${U64.to_str(xref.byte)}\n%%EOF\n") and checked
        }
        Err(_) => Bool.False
    }
}


expect {
    tiny = Pdf.doc_with_size("", { width: 0, height: 60 }, 99, [])
    landscape = Pdf.doc_with_size("", { width: 500, height: 100 }, 99, [])
    geometry_tiny = Pdf.page_geometry(tiny)
    geometry_wide = Pdf.page_geometry(landscape)
    normal = Pdf.page_geometry(Pdf.doc("", []))
    geometry_tiny.width == 72 and geometry_tiny.height == 72 and geometry_tiny.margin == 24
        and geometry_wide.width == 500 and geometry_wide.height == 100 and geometry_wide.margin == 33
        and normal.width == 612 and normal.height == 792 and normal.margin == 54
        and Str.contains(Pdf.render_str(tiny), "/MediaBox [0 0 72 72]")
}


expect xref_consistent(Pdf.render_str(document))

expect {
    output = Pdf.render_str(document)
    Str.contains(output, "/Count 3 >>") and
        Str.contains(output, "(First sheet) Tj") and
        Str.contains(output, "(Second sheet) Tj") and
        Str.contains(output, "(Third sheet) Tj")
}

expect {
    bounded_source = Pdf.doc("é", [Pdf.bullet_list(["a"]), Pdf.table(["b"], [["c"]]), Pdf.page_break])
    match (Pdf.render_with_budget(bounded_source, { nodes: 7, source_bytes: 5 }),
        Pdf.render_with_budget(bounded_source, { nodes: 6, source_bytes: 5 }),
        Pdf.render_with_budget(bounded_source, { nodes: 7, source_bytes: 4 })) {
        (Ok(rendered), Err(NodeBudgetExceeded), Err(TextBudgetExceeded)) =>
            rendered == Pdf.render_str(bounded_source) and xref_consistent(rendered)
        _ => Bool.False
    }
}

expect match Pdf.render_with_budget(Pdf.doc("", [Pdf.table([], [[], [], []])]), { nodes: 3, source_bytes: 0 }) {
    Err(NodeBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect {
    output = Pdf.render_str(Pdf.doc("", [Pdf.spacer(2000), Pdf.paragraph("Visible after spacer")]))
    Str.contains(output, "54 727 Td (Visible after spacer)") and
        Str.contains(output, "/Count 1 >>") and xref_consistent(output)
}

expect {
    output = Pdf.render_str(Pdf.doc("", [
        Pdf.paragraph("On page one"),
        Pdf.page_break,
        Pdf.spacer(2000),
        Pdf.paragraph("On page two"),
    ]))
    Str.contains(output, "54 727 Td (On page two)") and
        Str.contains(output, "/Count 2 >>") and xref_consistent(output)
}

expect {
    output = Pdf.render_str(Pdf.doc("", [Pdf.spacer(12), Pdf.paragraph("Indented vertically")]))
    Str.contains(output, "54 715 Td (Indented vertically)") and Str.contains(output, "/Count 1 >>")
}

expect {
    table_rows = [["01"], ["02"], ["03"], ["04"], ["05"], ["06"], ["07"]]
    output = Pdf.render_str(Pdf.doc_with_size("", { width: 144, height: 100 }, 10,
        [Pdf.table(["Code"], table_rows)]))
    page_parts = List.drop_first(Str.split_on(output, "\nstream\n"), 1)
    stamp_on_every_page = List.all(page_parts, |part| Str.contains(part, "(Code) Tj"))
    rows_once = List.all(table_rows, |row| {
        cell = List.first(row) ?? ""
        List.len(Str.split_on(output, "(${cell}) Tj")) == 2
    })
    List.len(page_parts) == 3 and stamp_on_every_page and rows_once and xref_consistent(output)
}
expect {
    output = Pdf.render_str(Pdf.doc_with_size("", { width: 144, height: 72 }, 24,
        [Pdf.table(["Key"], [["01"], ["02"]])]))
    Str.contains(output, "/Count 3 >>") and List.len(Str.split_on(output, "(Key) Tj")) == 2
        and Str.contains(output, "(01) Tj") and Str.contains(output, "(02) Tj")
}

expect {
    length_source = Pdf.doc("", [
        Pdf.paragraph("One (short) line"),
        Pdf.page_break,
        Pdf.paragraph("Two: café and a backslash \\"),
        Pdf.paragraph("Another line"),
        Pdf.page_break,
        Pdf.paragraph("Three"),
    ])
    length_output = Pdf.render_str(length_source)
    length_sections = Str.split_on(length_output, "\nstream\n")
    length_indexes : List(U64)
    length_indexes = [1, 2, 3]
    List.len(length_sections) == 4 and xref_consistent(length_output)
        and Str.contains(length_output, "\\(short\\)")
        and List.all(length_indexes, |i| {
            length_before = List.get(length_sections, i - 1) ?? ""
            body_and_tail = List.get(length_sections, i) ?? ""
            match List.first(Str.split_on(body_and_tail, "\nendstream")) {
                Ok(stream_body) =>
                    !Str.is_empty(stream_body) and Str.contains(body_and_tail, "\nendstream")
                    and Str.ends_with(length_before, "<< /Length ${U64.to_str(Str.count_utf8_bytes(stream_body))} >>")
                Err(_) => Bool.False
            }
        })
}

expect {
    usage_doc = Pdf.doc("é", [Pdf.bullet_list(["a"]), Pdf.table(["b"], [["c"]]), Pdf.page_break])
    match (
        Pdf.source_usage(usage_doc, { nodes: 12, source_bytes: 15 }),
        Pdf.source_usage(usage_doc, { nodes: 7, source_bytes: 5 }),
        Pdf.source_usage(usage_doc, { nodes: 6, source_bytes: 5 }),
        Pdf.source_usage(usage_doc, { nodes: 7, source_bytes: 4 }),
        Pdf.source_usage(Pdf.doc("", []), { nodes: 0, source_bytes: 0 }),
    ) {
        (Ok(roomy_usage), Ok(exact_usage), Err(NodeBudgetExceeded), Err(TextBudgetExceeded), Ok(empty_usage)) =>
            roomy_usage.nodes == 7 and roomy_usage.source_bytes == 5
            and exact_usage.nodes == roomy_usage.nodes and exact_usage.source_bytes == roomy_usage.source_bytes
            and empty_usage.nodes == 0 and empty_usage.source_bytes == 0
        _ => Bool.False
    }
}

expect {
    budget_blocks = [
        (Pdf.heading(1, "é"), 1.U64, 2.U64),
        (Pdf.paragraph("🙂"), 1, 4),
        (Pdf.bullet_list(["A", ""]), 3, 1),
        (Pdf.numbered_list(["中", "de"]), 3, 5),
        (Pdf.table(["a", "é"], [["🙂", "b"], [], [""]]), 9, 8),
        (Pdf.rule, 1, 0),
        (Pdf.spacer(0), 1, 0),
        (Pdf.page_break, 1, 0),
    ]
    charge_doc = Pdf.doc("e\u(0301)", List.map(budget_blocks, |(block, _, _)| block))
    List.all(budget_blocks, |(block, expected_nodes, expected_bytes)| {
        block_doc = Pdf.doc("", [block])
        match (Pdf.source_usage(block_doc, { nodes: expected_nodes, source_bytes: expected_bytes }),
            Pdf.source_usage(block_doc, { nodes: expected_nodes - 1, source_bytes: expected_bytes })) {
            (Ok(block_usage), Err(NodeBudgetExceeded)) =>
                block_usage.nodes == expected_nodes and block_usage.source_bytes == expected_bytes
            _ => Bool.False
        }
    }) and match (
        Pdf.source_usage(charge_doc, { nodes: 20, source_bytes: 23 }),
        Pdf.source_usage(charge_doc, { nodes: 20, source_bytes: 22 }),
    ) {
        (Ok(total_usage), Err(TextBudgetExceeded)) => total_usage.nodes == 20 and total_usage.source_bytes == 23
        _ => Bool.False
    }
}

expect {
    accent_doc = Pdf.doc("", [Pdf.paragraph("À café ÿ 🙂 (done)"), Pdf.page_break, Pdf.paragraph("mañana")])
    accent_output = Pdf.render_str(accent_doc)
    Str.contains(accent_output, "(\\300 caf\\351 \\377 ? \\(done\\)) Tj")
        and Str.contains(accent_output, "(ma\\361ana) Tj")
        and xref_consistent(accent_output)
        and List.all(Str.to_utf8(accent_output), |byte| byte < 128)
}

expect {
    expected_octal = [
        "300", "301", "302", "303", "304", "305", "306", "307",
        "310", "311", "312", "313", "314", "315", "316", "317",
        "320", "321", "322", "323", "324", "325", "326", "327",
        "330", "331", "332", "333", "334", "335", "336", "337",
        "340", "341", "342", "343", "344", "345", "346", "347",
        "350", "351", "352", "353", "354", "355", "356", "357",
        "360", "361", "362", "363", "364", "365", "366", "367",
        "370", "371", "372", "373", "374", "375", "376", "377",
    ]
    glyph_checks = List.map_with_index(expected_octal, |octal, index| {
        glyph = Str.from_utf8_lossy([195.U8, 128 + U64.to_u8_wrap(index)])
        output = Pdf.render_str(Pdf.doc("", [Pdf.paragraph(glyph)]))
        Str.contains(output, "(\\${octal}) Tj") and xref_consistent(output)
    })
    List.all(glyph_checks, |is_correct| is_correct)
        and Str.contains(Pdf.render_str(Pdf.doc("", [Pdf.paragraph("¿Ā")])), "(??) Tj")
}

expect {
    punctuation_pdf = Pdf.render_str(Pdf.doc("", [Pdf.paragraph("“A” – ‘B’ — … • 🙂")]))
    Str.contains(punctuation_pdf, "(\\223A\\224 \\226 \\221B\\222 \\227 \\205 \\225 ?) Tj")
        and xref_consistent(punctuation_pdf)
        and List.all(Str.to_utf8(punctuation_pdf), |byte| byte < 128)
}

expect {
    # Two columns with one glyph of estimated width in each cell.
    narrow_doc = Pdf.doc_with_size("", { width: 72, height: 144 }, 24,
        [Pdf.table(["“A", "B"], [["éZ", "🙂X"], ["•U", "—V"]])])
    narrow_output = Pdf.render_str(narrow_doc)
    Str.contains(narrow_output, "(\\223) Tj")
        and Str.contains(narrow_output, "(\\351) Tj")
        and Str.contains(narrow_output, "(?) Tj")
        and Str.contains(narrow_output, "(\\225) Tj")
        and Str.contains(narrow_output, "(\\227) Tj")
        and !Str.contains(narrow_output, "(\\351Z)")
        and xref_consistent(narrow_output)
}

object_body_for_test : Str, U64 -> Str
object_body_for_test = |pdf_output, object_id| {
    header_text = "\n${U64.to_str(object_id)} 0 obj\n"
    after_object = List.get(Str.split_on(pdf_output, header_text), 1) ?? ""
    List.first(Str.split_on(after_object, "\nendobj\n")) ?? ""
}

expect {
    landscape_doc = Pdf.doc_with_size("", { width: 792, height: 612 }, 54, [
        Pdf.paragraph("Landscape alpha"), Pdf.page_break,
        Pdf.paragraph("Landscape beta"), Pdf.page_break,
        Pdf.paragraph("Landscape gamma"),
    ])
    landscape_output = Pdf.render_str(landscape_doc)
    expected_links = [(6.U64, 7.U64, "Landscape alpha"), (8, 9, "Landscape beta"), (10, 11, "Landscape gamma")]
    Str.contains(object_body_for_test(landscape_output, 1), "/Pages 2 0 R")
        and Str.contains(object_body_for_test(landscape_output, 2), "/Kids [6 0 R 8 0 R 10 0 R] /Count 3")
        and List.all(expected_links, |(page_id, stream_id, label)| {
            page_entry = object_body_for_test(landscape_output, page_id)
            stream_entry = object_body_for_test(landscape_output, stream_id)
            Str.contains(page_entry, "/Type /Page /Parent 2 0 R /MediaBox [0 0 792 612]")
                and Str.contains(page_entry, "/Contents ${U64.to_str(stream_id)} 0 R")
                and Str.contains(stream_entry, "(${label}) Tj")
        })
        and xref_consistent(landscape_output)
}

expect {
    empty_doc = Pdf.doc("", [])
    count_input = Pdf.doc("", [
        Pdf.paragraph("first"), Pdf.page_break,
        Pdf.paragraph("second"), Pdf.page_break,
        Pdf.paragraph("third"), Pdf.page_break,
    ])
    full_limit = { nodes: 6, source_bytes: 16 }
    match (
        Pdf.page_count_with_budget(empty_doc, { nodes: 0, source_bytes: 0 }),
        Pdf.page_count_with_budget(count_input, full_limit),
        Pdf.page_count_with_budget(count_input, { ..full_limit, nodes: 5 }),
        Pdf.page_count_with_budget(count_input, { ..full_limit, source_bytes: 15 }),
        Pdf.render_with_budget(count_input, full_limit),
    ) {
        (Ok(1), Ok(3), Err(NodeBudgetExceeded), Err(TextBudgetExceeded), Ok(output)) =>
            Str.contains(object_body_for_test(output, 2), "/Count 3") and xref_consistent(output)
        _ => Bool.False
    }
}

expect {
    repeated = [Pdf.paragraph(Str.repeat("word ", 50))]
    wide_doc = Pdf.doc("Wrap", repeated)
    tight_doc = Pdf.doc_with_size("Wrap", { width: 72, height: 96 }, 18, repeated)
    layout_limit = { nodes: 1, source_bytes: 254 }
    match (
        Pdf.page_count_with_budget(wide_doc, layout_limit),
        Pdf.page_count_with_budget(tight_doc, layout_limit),
        Pdf.render_with_budget(tight_doc, layout_limit),
    ) {
        (Ok(1), Ok(tight_pages), Ok(tight_pdf)) =>
            tight_pages > 1
                and Str.contains(object_body_for_test(tight_pdf, 2), "/Count ${U64.to_str(tight_pages)} >>")
                and Str.contains(object_body_for_test(tight_pdf, 6), "/MediaBox [0 0 72 96]")
                and xref_consistent(tight_pdf)
        _ => Bool.False
    }
}

expect {
    page_limit_doc = Pdf.doc("", [Pdf.paragraph("a"), Pdf.page_break, Pdf.paragraph("b")])
    source_limit = { nodes: 3, source_bytes: 2 }
    match (
        Pdf.render_with_page_limit(page_limit_doc, source_limit, 1),
        Pdf.render_with_page_limit(page_limit_doc, source_limit, 2),
        Pdf.render_with_page_limit(page_limit_doc, { ..source_limit, nodes: 2 }, 0),
        Pdf.render_with_page_limit(Pdf.doc("", []), { nodes: 0, source_bytes: 0 }, 0),
    ) {
        (Err(Pdf.RenderLimitFailure.PageLimitExceeded(2)), Ok(exact_output),
            Err(Pdf.RenderLimitFailure.SourceBudgetExceeded(NodeBudgetExceeded)),
            Err(Pdf.RenderLimitFailure.PageLimitExceeded(1))) =>
                exact_output == Pdf.render_str(page_limit_doc) and xref_consistent(exact_output)
        _ => Bool.False
    }
}

expect {
    slice_source = Pdf.doc("", [
        Pdf.paragraph("One"), Pdf.page_break,
        Pdf.paragraph("Two"), Pdf.page_break,
        Pdf.paragraph("Three"),
    ])
    slice_budget = { nodes: 5, source_bytes: 11 }
    match (
        Pdf.render_page_window(slice_source, slice_budget, 1, 3),
        Pdf.render_page_window(slice_source, slice_budget, 0, 3),
        Pdf.render_page_window(slice_source, slice_budget, 2, 2),
        Pdf.render_page_window(slice_source, slice_budget, 1, 4),
        Pdf.render_page_window(slice_source, { ..slice_budget, source_bytes: 10 }, 0, 3),
    ) {
        (Ok(excerpt), Ok(full_output), Err(Pdf.PageWindowFailure.InvalidWindow),
            Err(Pdf.PageWindowFailure.Outside(3)),
            Err(Pdf.PageWindowFailure.SourceBudgetExceeded(TextBudgetExceeded))) =>
                !Str.contains(excerpt, "(One) Tj")
                and Str.contains(object_body_for_test(excerpt, 7), "(Two) Tj")
                and Str.contains(object_body_for_test(excerpt, 9), "(Three) Tj")
                and Str.contains(object_body_for_test(excerpt, 2), "/Kids [6 0 R 8 0 R] /Count 2")
                and xref_consistent(excerpt) and full_output == Pdf.render_str(slice_source)
        _ => Bool.False
    }
}

expect {
    oracle_labels = ["Alpha", "Beta", "Gamma", "Delta"]
    oracle_doc = Pdf.doc_with_size("", { width: 600, height: 510 }, 36, [
        Pdf.paragraph("Alpha"), Pdf.page_break,
        Pdf.paragraph("Beta"), Pdf.page_break,
        Pdf.paragraph("Gamma"), Pdf.page_break,
        Pdf.paragraph("Delta"),
    ])
    oracle_budget = { nodes: 7, source_bytes: 19 }
    List.all([0.U64, 1, 2, 3], |lo| List.all([1.U64, 2, 3, 4], |hi|
        if lo >= hi { Bool.True }
        else { match Pdf.render_page_window(oracle_doc, oracle_budget, lo, hi) {
            Err(_) => Bool.False
            Ok(excerpt) => {
                expected = List.take_first(List.drop_first(oracle_labels, lo), hi - lo)
                content_ids = List.map_with_index(expected, |label, i|
                    Str.contains(object_body_for_test(excerpt, 7 + i * 2), "(${label}) Tj"))
                visible = List.map_with_index(oracle_labels, |label, i|
                    Str.contains(excerpt, "(${label}) Tj") == (i >= lo and i < hi))
                List.all(content_ids, |valid| valid) and List.all(visible, |valid| valid)
                    and Str.contains(object_body_for_test(excerpt, 2), "/Count ${U64.to_str(hi - lo)} >>")
                    and Str.contains(object_body_for_test(excerpt, 6), "/MediaBox [0 0 600 510]")
                    and xref_consistent(excerpt)
            }
        }}))
}

expect {
    marker_blocks = List.map_with_index(List.repeat(Bool.True, 16), |_, row|
        Pdf.paragraph("Sample ${U64.to_str(row)}: café and a long line that wraps onto the next line."))
    flow_doc = Pdf.doc_with_size("Pagination sample", { width: 190, height: 210 }, 20, List.concat([
        Pdf.heading(1, "Automatic pagination"),
        Pdf.bullet_list(["Short", "Longer line with words that should wrap in this narrow page"]),
        Pdf.table(["Label", "Value"], [["alpha", "1"], ["beta", "2"]]),
        Pdf.rule,
    ], marker_blocks))
    flow_budget = { nodes: 96, source_bytes: 4096 }
    match (
        Pdf.page_count_with_budget(flow_doc, flow_budget),
        Pdf.render_with_budget(flow_doc, flow_budget),
    ) {
        (Ok(page_count), Ok(full_pdf)) => page_count > 1 and page_count < 40 and xref_consistent(full_pdf)
            and List.all(List.map_with_index(List.repeat(Bool.True, page_count), |_, page_index| {
                original_body = object_body_for_test(full_pdf, 7 + page_index * 2)
                match Pdf.render_page_window(flow_doc, flow_budget, page_index, page_index + 1) {
                    Ok(excerpt_pdf) => Str.contains(original_body, "stream")
                        and original_body == object_body_for_test(excerpt_pdf, 7)
                        and Str.contains(object_body_for_test(excerpt_pdf, 2), "/Count 1 >>")
                        and xref_consistent(excerpt_pdf)
                    _ => Bool.False
                }
            }), |matches| matches)
        _ => Bool.False
    }
}

expect {
    dimensions = [0.U32, 71, 72, 73, 612, 792]
    margins = [0.U32, 1, 23, 24, 25, 100, 4294967295]
    List.all(dimensions, |input_width| List.all(dimensions, |input_height| List.all(margins, |input_margin| {
        geom_doc = Pdf.doc_with_size("", { width: input_width, height: input_height }, input_margin, [])
        page = Pdf.page_geometry(geom_doc)
        effective_margin = U32.to_u64(page.margin)
        meets_width = page.width >= 72 and page.width >= input_width
            and (page.width == 72 or page.width == input_width)
        meets_height = page.height >= 72 and page.height >= input_height
            and (page.height == 72 or page.height == input_height)
        meets_margin = page.margin <= input_margin
            and effective_margin * 3 <= U32.to_u64(page.width)
            and effective_margin * 3 <= U32.to_u64(page.height)
            and (page.margin == input_margin
                or (effective_margin + 1) * 3 > U32.to_u64(page.width)
                or (effective_margin + 1) * 3 > U32.to_u64(page.height))
        media_box = "/MediaBox [0 0 ${U64.to_str(U32.to_u64(page.width))} ${U64.to_str(U32.to_u64(page.height))}]"
        meets_width and meets_height and meets_margin and Str.contains(Pdf.render_str(geom_doc), media_box)
    })))
}

expect {
    chosen_doc = Pdf.doc("", [
        Pdf.paragraph("Kept first"), Pdf.page_break,
        Pdf.paragraph("Omitted middle"), Pdf.page_break,
        Pdf.paragraph("Kept third"),
    ])
    chosen_budget = { nodes: 5, source_bytes: 64 }
    match (
        Pdf.render_pages(chosen_doc, chosen_budget, [0, 2]),
        Pdf.render_pages(chosen_doc, chosen_budget, [2, 0]),
        Pdf.render_pages(chosen_doc, chosen_budget, [0, 0]),
        Pdf.render_pages(chosen_doc, chosen_budget, []),
        Pdf.render_pages(chosen_doc, chosen_budget, [0, 3]),
        Pdf.render_pages(chosen_doc, { ..chosen_budget, nodes: 4 }, [0]),
    ) {
        (Ok(excerpt), Err(Pdf.PageSelectionFailure.InvalidSelection), Err(Pdf.PageSelectionFailure.InvalidSelection),
            Err(Pdf.PageSelectionFailure.InvalidSelection), Err(Pdf.PageSelectionFailure.Outside(3)),
            Err(Pdf.PageSelectionFailure.SourceBudgetExceeded(NodeBudgetExceeded))) =>
                Str.contains(object_body_for_test(excerpt, 7), "(Kept first) Tj")
                    and Str.contains(object_body_for_test(excerpt, 9), "(Kept third) Tj")
                    and !Str.contains(excerpt, "Omitted middle")
                    and Str.contains(object_body_for_test(excerpt, 2), "/Count 2 >>")
                    and xref_consistent(excerpt)
        _ => Bool.False
    }
}

expect {
    sample = Pdf.doc("", [
        Pdf.paragraph("Selection marker alpha"), Pdf.page_break,
        Pdf.paragraph("Selection marker beta"), Pdf.page_break,
        Pdf.paragraph("Selection marker gamma"), Pdf.page_break,
        Pdf.paragraph("Selection marker delta"),
    ])
    sample_budget = { nodes: 7, source_bytes: 100 }
    originals = Pdf.render_str(sample)
    selections = [
        [0.U64], [1], [2], [3], [0, 1], [0, 2], [0, 3], [1, 2],
        [1, 3], [2, 3], [0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3], [0, 1, 2, 3],
    ]
    List.all(selections, |chosen| match Pdf.render_pages(sample, sample_budget, chosen) {
        Ok(excerpt) => xref_consistent(excerpt)
            and Str.contains(object_body_for_test(excerpt, 2), "/Count ${U64.to_str(List.len(chosen))} >>")
            and List.all(List.map_with_index(chosen, |original_index, output_index|
                object_body_for_test(originals, 7 + original_index * 2) ==
                    object_body_for_test(excerpt, 7 + output_index * 2)), |valid| valid)
        _ => Bool.False
    })
}

expect {
    many_indices = List.map_with_index(List.repeat(Bool.True, 65), |_, i| i)
    per_page = List.map(many_indices, |index| {
        label = "Page ${U64.to_str(index)}"
        if index == 0 { [Pdf.paragraph(label)] }
        else { [Pdf.page_break, Pdf.paragraph(label)] }
    })
    many_pages = Pdf.doc("", List.fold(per_page, [], List.concat))
    many_budget = { nodes: 129, source_bytes: 1024 }
    match (
        Pdf.render_pages(many_pages, many_budget, List.take_first(many_indices, 64)),
        Pdf.render_pages(many_pages, many_budget, many_indices),
        Pdf.render_pages(many_pages, many_budget, [18446744073709551615]),
    ) {
        (Ok(excerpt), Err(Pdf.PageSelectionFailure.InvalidSelection), Err(Pdf.PageSelectionFailure.Outside(65))) =>
            Str.contains(object_body_for_test(excerpt, 2), "/Count 64 >>")
                and Str.contains(object_body_for_test(excerpt, 133), "(Page 63) Tj")
                and !Str.contains(excerpt, "(Page 64) Tj")
                and xref_consistent(excerpt)
        _ => Bool.False
    }
}

expect match (
    Pdf.indices_from_ranges(5, [{ first: 2, last: 3 }, { first: 5, last: 5 }]),
    Pdf.indices_from_ranges(5, [{ first: 1, last: 2 }, { first: 3, last: 5 }]),
    Pdf.indices_from_ranges(5, [{ first: 1, last: 2 }, { first: 2, last: 3 }]),
    Pdf.indices_from_ranges(5, [{ first: 0, last: 1 }]),
    Pdf.indices_from_ranges(5, [{ first: 4, last: 3 }]),
    Pdf.indices_from_ranges(5, [{ first: 4, last: 6 }]),
    Pdf.indices_from_ranges(80, [{ first: 1, last: 64 }]),
    Pdf.indices_from_ranges(80, [{ first: 1, last: 64 }, { first: 66, last: 66 }]),
) {
    (Ok([1, 2, 4]), Ok([0, 1, 2, 3, 4]), Err(Pdf.PageRangesFailure.InvalidRange),
        Err(Pdf.PageRangesFailure.InvalidRange), Err(Pdf.PageRangesFailure.InvalidRange),
        Err(Pdf.PageRangesFailure.Outside(5)), Ok(at_max), Err(Pdf.PageRangesFailure.TooManyPages)) =>
            List.len(at_max) == 64 and List.get(at_max, 63) == Ok(63)
    _ => Bool.False
}

expect {
    page_ordinals = [1.U64, 2, 3, 4, 5, 6]
    List.all(page_ordinals, |lo_a| List.all(page_ordinals, |hi_a|
        List.all(page_ordinals, |lo_b| List.all(page_ordinals, |hi_b| {
            actual = Pdf.indices_from_ranges(6, [{ first: lo_a, last: hi_a }, { first: lo_b, last: hi_b }])
            ordered = lo_a <= hi_a and hi_a < lo_b and lo_b <= hi_b
            match actual {
                Ok(indices) => ordered and indices == List.map(List.keep_if(page_ordinals, |ordinal|
                    (ordinal >= lo_a and ordinal <= hi_a) or (ordinal >= lo_b and ordinal <= hi_b)), |ordinal| ordinal - 1)
                Err(Pdf.PageRangesFailure.InvalidRange) => !ordered
                _ => Bool.False
            }
        }))))
}

expect {
    full_list = List.map_with_index(List.repeat(Bool.True, 64), |_, i| {
        ordinal = i * 2 + 1
        { first: ordinal, last: ordinal }
    })
    max_ordinal = 18446744073709551615.U64
    match (
        Pdf.indices_from_ranges(128, full_list),
        Pdf.indices_from_ranges(129, List.append(full_list, { first: 129, last: 129 })),
        Pdf.indices_from_ranges(max_ordinal, [{ first: max_ordinal, last: max_ordinal }]),
        Pdf.indices_from_ranges(max_ordinal, [{ first: 1, last: max_ordinal }]),
        Pdf.indices_from_ranges(6, []),
    ) {
        (Ok(full_indices), Err(Pdf.PageRangesFailure.TooManyPages), Ok([18446744073709551614]),
            Err(Pdf.PageRangesFailure.TooManyPages), Err(Pdf.PageRangesFailure.InvalidRange)) =>
                List.len(full_indices) == 64 and List.get(full_indices, 63) == Ok(126)
        _ => Bool.False
    }
}
