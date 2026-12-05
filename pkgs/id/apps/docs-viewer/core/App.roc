import lib.Ui
import lib.Line
import lib.RocJson
import pdf.Pdf

## Pure Multi-Platform Docs / Books / PDF Viewer.
##
## Features:
## - Built-in multi-section Markdown document (headings, paragraphs, lists, TOC)
## - Section pagination (`page <n>`, `next`, `prev`)
## - Case-insensitive full-document search (`search <query>`)
## - Dynamic Markdown loading (`load <markdown>`)
## - Byte-for-byte deterministic PDF 1.4 export via `id-pdf` (`export_pdf` / `pdf`)
## - Container validation: `parse_pdf <raw>` (`corrupt_pdf`) & `parse_epub <raw>` (`corrupt_epub`)
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

Section : {
    page : U64,
    level : U8,
    title : Str,
    lines : List(Str),
}

ParsedDoc : {
    doc_title : Str,
    sections : List(Section),
}

SearchHit : {
    page : U64,
    section_title : Str,
    snippet : Str,
}

Model : {
    markdown : Str,
    page : U64,
    search_query : Str,
    show_toc : Bool,
    exported_pdf : Bool,
    parse_status : Str,
    parse_kind : Str,
    parse_error : Str,
    steps : U64,
    last_msg : Str,
}

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

default_markdown : Str
default_markdown = Str.join_with(
    [
        "# ID Multiplatform Architecture Guide",
        "Welcome to the pure Roc document viewer for Markdown, PDF 1.4, and EPUB containers.",
        "- Compiles once to roc-world, roc-web-wasm, and roc-stdio",
        "- Renders native Semantic JSON v1 with automatic Table of Contents",
        "## Portable Document Export",
        "Deterministic PDF 1.4 export uses id-pdf with standard Type 1 fonts and exact 20-byte xref tables.",
        "1. Parse headings, paragraphs, and lists into PDF blocks",
        "2. Compute exact byte offsets for every PDF object and startxref",
        "3. Emit reproducible %PDF-1.4 output ending with %%EOF",
        "## Container Validation",
        "Binary PDF and EPUB inputs are validated before rendering to isolate corrupt archives.",
        "- PDF requires %PDF-1. header, xref table, and %%EOF trailer",
        "- EPUB requires PK zip magic bytes and application/epub+zip mimetype",
        "## Offline Verification",
        "Every state transition is pure and supports lossless snapshot and restore round-trips.",
        "Search queries index all headings and body lines across every section.",
    ],
    "\n",
)

init : U64 -> Model
init = |_seed| {
    markdown: default_markdown,
    page: 1,
    search_query: "",
    show_toc: Bool.True,
    exported_pdf: Bool.False,
    parse_status: "idle",
    parse_kind: "",
    parse_error: "",
    steps: 0,
    last_msg: "READY docs-viewer page=1/4",
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    parsed_ev = split_raw_command(raw_ev)
    cmd = parsed_ev.cmd
    rest_bytes = parsed_ev.rest_bytes
    if cmd == "" {
        model
    } else if cmd == "next" or cmd == "n" {
        doc = parse_markdown(model.markdown)
        total = section_count(doc)
        next_page = clamp_page(model.page + 1, total)
        {
            markdown: model.markdown,
            page: next_page,
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "PAGE ${U64.to_str(next_page)}/${U64.to_str(total)}",
        }
    } else if cmd == "prev" or cmd == "p" {
        doc = parse_markdown(model.markdown)
        total = section_count(doc)
        prev_page = if model.page > 1 { model.page - 1 } else { 1 }
        clamped = clamp_page(prev_page, total)
        {
            markdown: model.markdown,
            page: clamped,
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "PAGE ${U64.to_str(clamped)}/${U64.to_str(total)}",
        }
    } else if cmd == "page" {
        doc = parse_markdown(model.markdown)
        total = section_count(doc)
        arg_str = Line.format_line(bytes_to_str(trim_ascii_ws(rest_bytes)))
        wanted = parse_u64_or(arg_str, 1)
        clamped = clamp_page(wanted, total)
        {
            markdown: model.markdown,
            page: clamped,
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "PAGE ${U64.to_str(clamped)}/${U64.to_str(total)}",
        }
    } else if cmd == "toc" {
        show = bytes_to_str(lowercase_bytes(trim_ascii_ws(rest_bytes))) != "off"
        doc = parse_markdown(model.markdown)
        titles = List.map(doc.sections, |s| "${U64.to_str(s.page)}. ${s.title}")
        {
            markdown: model.markdown,
            page: model.page,
            search_query: model.search_query,
            show_toc: show,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: if show { "TOC (${U64.to_str(List.len(doc.sections))}): ${Str.join_with(titles, " | ")}" } else { "TOC hidden" },
        }
    } else if cmd == "search" {
        query = Line.format_line(bytes_to_str(trim_ascii_ws(rest_bytes)))
        doc = parse_markdown(model.markdown)
        hits = search_document(doc, query)
        {
            markdown: model.markdown,
            page: model.page,
            search_query: query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "SEARCH query=${query} hits=${U64.to_str(List.len(hits))}",
        }
    } else if cmd == "clear_search" {
        {
            markdown: model.markdown,
            page: model.page,
            search_query: "",
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "SEARCH cleared",
        }
    } else if cmd == "load" {
        decoded_md = bytes_to_str(unescape_newlines_bytes(trim_edge_spaces(rest_bytes)))
        new_md = if decoded_md == "" { default_markdown } else { decoded_md }
        doc = parse_markdown(new_md)
        total = section_count(doc)
        {
            markdown: new_md,
            page: 1,
            search_query: "",
            show_toc: Bool.True,
            exported_pdf: Bool.False,
            parse_status: "idle",
            parse_kind: "",
            parse_error: "",
            steps: model.steps + 1,
            last_msg: "LOAD ok title=${doc.doc_title} pages=${U64.to_str(total)}",
        }
    } else if cmd == "export_pdf" or cmd == "pdf" {
        pdf_str = render_document_pdf(model.markdown)
        pdf_len = Str.count_utf8_bytes(pdf_str)
        {
            markdown: model.markdown,
            page: model.page,
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: Bool.True,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "PDF_EXPORT ok bytes=${U64.to_str(pdf_len)} header=%PDF-1.4 eof=%%EOF",
        }
    } else if cmd == "parse_pdf" {
        payload = unescape_newlines_bytes(trim_edge_spaces(rest_bytes))
        if validate_pdf_bytes(payload) {
            {
                markdown: model.markdown,
                page: model.page,
                search_query: model.search_query,
                show_toc: model.show_toc,
                exported_pdf: model.exported_pdf,
                parse_status: "ok",
                parse_kind: "pdf",
                parse_error: "",
                steps: model.steps + 1,
                last_msg: "PARSE_PDF ok",
            }
        } else {
            {
                markdown: model.markdown,
                page: model.page,
                search_query: model.search_query,
                show_toc: model.show_toc,
                exported_pdf: model.exported_pdf,
                parse_status: "error",
                parse_kind: "pdf",
                parse_error: "corrupt_pdf",
                steps: model.steps + 1,
                last_msg: "ERROR corrupt_pdf",
            }
        }
    } else if cmd == "parse_epub" {
        payload = unescape_newlines_bytes(trim_edge_spaces(rest_bytes))
        if validate_epub_bytes(payload) {
            {
                markdown: model.markdown,
                page: model.page,
                search_query: model.search_query,
                show_toc: model.show_toc,
                exported_pdf: model.exported_pdf,
                parse_status: "ok",
                parse_kind: "epub",
                parse_error: "",
                steps: model.steps + 1,
                last_msg: "PARSE_EPUB ok",
            }
        } else {
            {
                markdown: model.markdown,
                page: model.page,
                search_query: model.search_query,
                show_toc: model.show_toc,
                exported_pdf: model.exported_pdf,
                parse_status: "error",
                parse_kind: "epub",
                parse_error: "corrupt_epub",
                steps: model.steps + 1,
                last_msg: "ERROR corrupt_epub",
            }
        }
    } else if cmd == "quit" {
        {
            markdown: model.markdown,
            page: model.page,
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "BYE",
        }
    } else {
        doc = parse_markdown(model.markdown)
        total = section_count(doc)
        {
            markdown: model.markdown,
            page: clamp_page(model.page, total),
            search_query: model.search_query,
            show_toc: model.show_toc,
            exported_pdf: model.exported_pdf,
            parse_status: model.parse_status,
            parse_kind: model.parse_kind,
            parse_error: model.parse_error,
            steps: model.steps + 1,
            last_msg: "STATUS page=${U64.to_str(clamp_page(model.page, total))}/${U64.to_str(total)} doc=${doc.doc_title}",
        }
    }
}

# =========================================================================
# Markdown Parser, Search & Deterministic PDF 1.4 Exporter
# =========================================================================

parse_markdown : Str -> ParsedDoc
parse_markdown = |md| {
    lines = Line.split_newlines_bytes(Str.to_utf8(md))
    state = List.fold(
        lines,
        { doc_title: "", sections: [], cur_level: 1.U8, cur_title: "", cur_lines: [], has_cur: Bool.False },
        |acc, raw_line_bytes| {
            trimmed = trim_ascii_ws(raw_line_bytes)
            if List.is_empty(trimmed) {
                acc
            } else {
                h = parse_heading_bytes(trimmed)
                if h.level > 0.U8 {
                    flushed = if acc.has_cur {
                        next_p = List.len(acc.sections) + 1
                        List.append(acc.sections, {
                            page: next_p,
                            level: acc.cur_level,
                            title: acc.cur_title,
                            lines: acc.cur_lines,
                        })
                    } else {
                        acc.sections
                    }
                    new_doc_title = if acc.doc_title == "" { h.title } else { acc.doc_title }
                    {
                        doc_title: new_doc_title,
                        sections: flushed,
                        cur_level: h.level,
                        cur_title: h.title,
                        cur_lines: [],
                        has_cur: Bool.True,
                    }
                } else {
                    line_str = Line.format_line(bytes_to_str(trimmed))
                    if acc.has_cur {
                        {
                            doc_title: acc.doc_title,
                            sections: acc.sections,
                            cur_level: acc.cur_level,
                            cur_title: acc.cur_title,
                            cur_lines: List.append(acc.cur_lines, line_str),
                            has_cur: Bool.True,
                        }
                    } else {
                        {
                            doc_title: if acc.doc_title == "" { "Untitled Document" } else { acc.doc_title },
                            sections: acc.sections,
                            cur_level: 1.U8,
                            cur_title: "Overview",
                            cur_lines: [line_str],
                            has_cur: Bool.True,
                        }
                    }
                }
            }
        },
    )
    final_sections = if state.has_cur {
        next_p = List.len(state.sections) + 1
        List.append(state.sections, {
            page: next_p,
            level: state.cur_level,
            title: state.cur_title,
            lines: state.cur_lines,
        })
    } else if List.is_empty(state.sections) {
        [{ page: 1, level: 1.U8, title: "Untitled Document", lines: [""] }]
    } else {
        state.sections
    }
    final_title = if state.doc_title == "" { "Untitled Document" } else { state.doc_title }
    { doc_title: final_title, sections: final_sections }
}

parse_heading_bytes : List(U8) -> { level : U8, title : Str }
parse_heading_bytes = |bytes| {
    hashes = count_leading_byte(bytes, 35, 0, List.len(bytes))
    len = List.len(bytes)
    if hashes >= 1 and hashes <= 6 and hashes < len and byte_at(bytes, hashes) == 32 {
        title_bytes = trim_ascii_ws(List.sublist(bytes, { start: hashes + 1, len: len - hashes - 1 }))
        title = Line.format_line(bytes_to_str(title_bytes))
        lvl = hashes.to_u8_wrap()
        { level: lvl, title: if title == "" { "Section" } else { title } }
    } else {
        { level: 0.U8, title: "" }
    }
}

section_count : ParsedDoc -> U64
section_count = |doc| {
    n = List.len(doc.sections)
    if n == 0 { 1 } else { n }
}

clamp_page : U64, U64 -> U64
clamp_page = |p, total| {
    max_p = if total == 0 { 1 } else { total }
    if p < 1 {
        1
    } else if p > max_p {
        max_p
    } else {
        p
    }
}

current_section : ParsedDoc, U64 -> Section
current_section = |doc, page| {
    clamped = clamp_page(page, section_count(doc))
    List.get(doc.sections, clamped - 1) ?? { page: 1, level: 1.U8, title: doc.doc_title, lines: [] }
}

search_document : ParsedDoc, Str -> List(SearchHit)
search_document = |doc, query| {
    q_bytes = lowercase_bytes(trim_ascii_ws(Str.to_utf8(query)))
    if List.is_empty(q_bytes) {
        []
    } else {
        List.fold(doc.sections, [], |acc, sec| {
            acc1 = if contains_ci_bytes(sec.title, q_bytes) {
                List.append(acc, { page: sec.page, section_title: sec.title, snippet: sec.title })
            } else {
                acc
            }
            List.fold(sec.lines, acc1, |inner, line| {
                if contains_ci_bytes(line, q_bytes) {
                    List.append(inner, { page: sec.page, section_title: sec.title, snippet: line })
                } else {
                    inner
                }
            })
        })
    }
}

render_document_pdf : Str -> Str
render_document_pdf = |md| {
    doc = parse_markdown(md)
    blocks = List.fold_with_index(doc.sections, [], |acc, sec, idx| {
        acc0 = if idx == 0 {
            acc
        } else {
            List.append(acc, Pdf.heading(sec.level, sec.title))
        }
        sec_blocks = lines_to_pdf_blocks(sec.lines)
        List.concat(acc0, sec_blocks)
    })
    Pdf.render_str(Pdf.doc(doc.doc_title, blocks))
}

lines_to_pdf_blocks : List(Str) -> List(Pdf.Block)
lines_to_pdf_blocks = |lines| {
    res = List.fold(lines, { blocks: [], bullets: [], numbered: [] }, |acc, line| {
        info = classify_line(line)
        if info.kind == "bullet" {
            b1 = flush_numbered(acc.blocks, acc.numbered)
            { blocks: b1, bullets: List.append(acc.bullets, info.body), numbered: [] }
        } else if info.kind == "numbered" {
            b1 = flush_bullets(acc.blocks, acc.bullets)
            { blocks: b1, bullets: [], numbered: List.append(acc.numbered, info.body) }
        } else {
            b1 = flush_numbered(flush_bullets(acc.blocks, acc.bullets), acc.numbered)
            { blocks: List.append(b1, Pdf.paragraph(info.body)), bullets: [], numbered: [] }
        }
    })
    flush_numbered(flush_bullets(res.blocks, res.bullets), res.numbered)
}

flush_bullets : List(Pdf.Block), List(Str) -> List(Pdf.Block)
flush_bullets = |blocks, bullets| {
    if List.is_empty(bullets) { blocks } else { List.append(blocks, Pdf.bullet_list(bullets)) }
}

flush_numbered : List(Pdf.Block), List(Str) -> List(Pdf.Block)
flush_numbered = |blocks, numbered| {
    if List.is_empty(numbered) { blocks } else { List.append(blocks, Pdf.numbered_list(numbered)) }
}

classify_line : Str -> { kind : Str, body : Str }
classify_line = |line| {
    bytes = Str.to_utf8(line)
    len = List.len(bytes)
    if len >= 2 and (byte_at(bytes, 0) == 45 or byte_at(bytes, 0) == 42) and byte_at(bytes, 1) == 32 {
        body = bytes_to_str(trim_ascii_ws(List.sublist(bytes, { start: 2, len: len - 2 })))
        { kind: "bullet", body: body }
    } else {
        dot_pos = find_numbered_prefix(bytes, 0, len)
        if dot_pos > 0 and dot_pos + 1 < len and byte_at(bytes, dot_pos) == 46 and byte_at(bytes, dot_pos + 1) == 32 {
            body = bytes_to_str(trim_ascii_ws(List.sublist(bytes, { start: dot_pos + 2, len: len - dot_pos - 2 })))
            { kind: "numbered", body: body }
        } else {
            { kind: "paragraph", body: bytes_to_str(bytes) }
        }
    }
}

find_numbered_prefix : List(U8), U64, U64 -> U64
find_numbered_prefix = |bytes, idx, len| {
    if idx >= len {
        0
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            find_numbered_prefix(bytes, idx + 1, len)
        } else if idx > 0 and b == 46 {
            idx
        } else {
            0
        }
    }
}

# =========================================================================
# PDF & EPUB Container Validation
# =========================================================================

validate_pdf_bytes : List(U8) -> Bool
validate_pdf_bytes = |bytes| {
    len = List.len(bytes)
    # Must begin with `%PDF-1.<digit>` (at least 8 bytes), contain `xref`, and contain `%%EOF` after `xref`.
    has_header = len >= 8
        and bytes_match_at(bytes, [37, 80, 68, 70, 45, 49, 46], 0, 0, 7)
        and byte_at(bytes, 7) >= 48
        and byte_at(bytes, 7) <= 57
    if !has_header {
        Bool.False
    } else {
        xref_off = find_bytes_from(bytes, [120, 114, 101, 102], 8)
        match xref_off {
            Err(_) => Bool.False
            Ok(xo) => {
                eof_off = find_bytes_from(bytes, [37, 37, 69, 79, 70], xo + 4)
                match eof_off {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
            }
        }
    }
}

validate_epub_bytes : List(U8) -> Bool
validate_epub_bytes = |bytes| {
    len = List.len(bytes)
    # Must start with PK zip magic (0x50, 0x4B) and contain `application/epub+zip`.
    has_pk = len >= 22 and byte_at(bytes, 0) == 80 and byte_at(bytes, 1) == 75
    if !has_pk {
        Bool.False
    } else {
        mime = [97, 112, 112, 108, 105, 99, 97, 116, 105, 111, 110, 47, 101, 112, 117, 98, 43, 122, 105, 112]
        match find_bytes_from(bytes, mime, 2) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }
}

# =========================================================================
# Semantic JSON v1 (`view` / `layout`), `stdio_view`, `records`, `snapshot`/`restore`
# =========================================================================

view : Model -> Str
view = |model| render_semantic(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, w, h| render_semantic(model, w, h)

render_semantic : Model, U64, U64 -> Str
render_semantic = |model, _w, _h| {
    doc = parse_markdown(model.markdown)
    total = section_count(doc)
    cur_p = clamp_page(model.page, total)
    sec = current_section(doc, cur_p)
    hits = search_document(doc, model.search_query)

    toc_items = List.map(doc.sections, |s| {
        marker = if s.page == cur_p { "*" } else { " " }
        Ui.item([Ui.link_action("#page-${U64.to_str(s.page)}", "${marker} ${U64.to_str(s.page)}. ${s.title}", "page ${U64.to_str(s.page)}")])
    })
    toc_nav = Ui.nav("Table of Contents", [Ui.list("ordered", toc_items)])

    body_nodes = List.map(sec.lines, |ln| Ui.text(ln))
    page_card = Ui.card(
        "${sec.title} (Page ${U64.to_str(cur_p)}/${U64.to_str(total)})",
        List.concat([Ui.heading(sec.level, sec.title)], body_nodes),
    )

    search_nodes = if model.search_query == "" {
        []
    } else {
        hit_items = List.map(hits, |h| {
            page_number = U64.to_str(h.page)
            label = "Page ${page_number} [${h.section_title}]: ${h.snippet}"
            Ui.item([Ui.link_action("#page-${page_number}", label, "page ${page_number}")])
        })
        [
            Ui.section(
                "Search Results (${U64.to_str(List.len(hits))} for \"${model.search_query}\")",
                [Ui.list("unordered", hit_items)],
            ),
        ]
    }

    parse_nodes = if model.parse_status == "error" {
        [Ui.alert("error", "${model.parse_error}: invalid ${model.parse_kind} container")]
    } else if model.parse_status == "ok" {
        [Ui.alert("success", "Validated ${model.parse_kind} container")]
    } else {
        []
    }

    pdf_nodes = if model.exported_pdf {
        pdf_len = Str.count_utf8_bytes(render_document_pdf(model.markdown))
        [Ui.alert("info", "Deterministic PDF 1.4 ready (${U64.to_str(pdf_len)} bytes)")]
    } else {
        []
    }

    toolbar = Ui.toolbar(
        "Docs Controls",
        [
            Ui.button("prev", "Prev Page"),
            Ui.button("next", "Next Page"),
            Ui.button(if model.show_toc { "toc off" } else { "toc on" }, if model.show_toc { "Hide Contents" } else { "Show Contents" }),
            Ui.button("export_pdf", "Export PDF 1.4"),
        ],
    )

    main_col = Ui.panel("Document", List.concat([page_card], List.concat(search_nodes, List.concat(parse_nodes, pdf_nodes))))
    body = if model.show_toc { Ui.split("h", [30.U16, 70.U16], [toc_nav, main_col]) } else { main_col }

    status = Ui.status_bar_text(
        "Status",
        "Page ${U64.to_str(cur_p)}/${U64.to_str(total)} | ${model.last_msg}",
    )

    root = Ui.document([
        Ui.page(doc.doc_title, [toolbar, body, status]),
    ])

    actions = [
        Ui.action("prev", "prev", "Previous Page"),
        Ui.action("next", "next", "Next Page"),
        Ui.action("toc", if model.show_toc { "toc off" } else { "toc on" }, if model.show_toc { "Hide Contents" } else { "Show Contents" }),
        Ui.action("export_pdf", "export_pdf", "Export Deterministic PDF 1.4"),
    ]

    Ui.render_json(Ui.doc("Docs Viewer - ${doc.doc_title}", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    doc = parse_markdown(model.markdown)
    total = section_count(doc)
    cur_p = clamp_page(model.page, total)
    sec = current_section(doc, cur_p)
    toc_entries = List.map(doc.sections, |s| "${U64.to_str(s.page)}.${s.title}")
    page_header = ["DOCS_VIEWER title=${doc.doc_title} page=${U64.to_str(cur_p)}/${U64.to_str(total)}"]
    toc_lines = if model.show_toc { ["TOC: ${Str.join_with(toc_entries, " | ")}"] } else { [] }
    header = List.concat(List.concat(page_header, toc_lines), ["SECTION [${U64.to_str(sec.page)}]: ${sec.title}"])
    body = List.map(sec.lines, |ln| "  ${ln}")
    footer = [model.last_msg]
    Line.format_lines(List.concat(header, List.concat(body, footer)))
}

records : Model -> Str
records = |model| {
    doc = parse_markdown(model.markdown)
    total = section_count(doc)
    cur_p = clamp_page(model.page, total)
    sec = current_section(doc, cur_p)
    hits = search_document(doc, model.search_query)

    toc_json = List.map(doc.sections, |s| {
        RocJson.Object([
            { key: "page", value: RocJson.Number(U64.to_str(s.page)) },
            { key: "level", value: RocJson.Number(U64.to_str(s.level.to_u64())) },
            { key: "title", value: RocJson.String(s.title) },
        ])
    })

    hits_json = List.map(hits, |h| {
        RocJson.Object([
            { key: "page", value: RocJson.Number(U64.to_str(h.page)) },
            { key: "section", value: RocJson.String(h.section_title) },
            { key: "snippet", value: RocJson.String(h.snippet) },
        ])
    })

    pdf_bytes = if model.exported_pdf {
        Str.count_utf8_bytes(render_document_pdf(model.markdown))
    } else {
        0
    }

    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("docs-viewer") },
            { key: "doc_title", value: RocJson.String(doc.doc_title) },
            { key: "page", value: RocJson.Number(U64.to_str(cur_p)) },
            { key: "total_pages", value: RocJson.Number(U64.to_str(total)) },
            { key: "section_title", value: RocJson.String(sec.title) },
            { key: "toc", value: RocJson.Array(toc_json) },
            { key: "search_query", value: RocJson.String(model.search_query) },
            { key: "search_hit_count", value: RocJson.Number(U64.to_str(List.len(hits))) },
            { key: "search_hits", value: RocJson.Array(hits_json) },
            { key: "pdf_exported", value: RocJson.Bool(model.exported_pdf) },
            { key: "pdf_bytes", value: RocJson.Number(U64.to_str(pdf_bytes)) },
            { key: "parse_status", value: RocJson.String(model.parse_status) },
            { key: "parse_kind", value: RocJson.String(model.parse_kind) },
            { key: "parse_error", value: RocJson.String(model.parse_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "markdown", value: RocJson.String(model.markdown) },
            { key: "page", value: RocJson.Number(U64.to_str(model.page)) },
            { key: "search_query", value: RocJson.String(model.search_query) },
            { key: "show_toc", value: RocJson.Bool(model.show_toc) },
            { key: "exported_pdf", value: RocJson.Bool(model.exported_pdf) },
            { key: "parse_status", value: RocJson.String(model.parse_status) },
            { key: "parse_kind", value: RocJson.String(model.parse_kind) },
            { key: "parse_error", value: RocJson.String(model.parse_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = json_u64_or(obj, "v", 0)
            md = json_str_or(obj, "markdown", "")
            if ver != 1 or md == "" {
                init(0)
            } else {
                doc = parse_markdown(md)
                total = section_count(doc)
                p = clamp_page(json_u64_or(obj, "page", 1), total)
                {
                    markdown: md,
                    page: p,
                    search_query: json_str_or(obj, "search_query", ""),
                    show_toc: json_bool_or(obj, "show_toc", Bool.True),
                    exported_pdf: json_bool_or(obj, "exported_pdf", Bool.False),
                    parse_status: json_str_or(obj, "parse_status", "idle"),
                    parse_kind: json_str_or(obj, "parse_kind", ""),
                    parse_error: json_str_or(obj, "parse_error", ""),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: json_str_or(obj, "last_msg", "RESTORED"),
                }
            }
        }
    }
}

# =========================================================================
# Wasm32-Safe Byte & JSON Helpers (Zero Str Reuse After Str.to_utf8)
# =========================================================================

split_raw_command : Str -> { cmd : Str, rest_bytes : List(U8) }
split_raw_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    if start >= len {
        { cmd: "", rest_bytes: [] }
    } else {
        end_cmd = find_ascii_ws(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: end_cmd - start })
        cmd_clean = if List.len(cmd_raw) > 0 and byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        cmd = bytes_to_str(lowercase_bytes(cmd_clean))
        rest_start = if end_cmd < len and (byte_at(bytes, end_cmd) == 32 or byte_at(bytes, end_cmd) == 9) {
            end_cmd + 1
        } else {
            end_cmd
        }
        rest = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        { cmd: cmd, rest_bytes: rest }
    }
}

unescape_newlines_bytes : List(U8) -> List(U8)
unescape_newlines_bytes = |bytes| unescape_nl_loop(bytes, 0, List.len(bytes), [])

unescape_nl_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_nl_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 92 and idx + 1 < len and byte_at(bytes, idx + 1) == 110 {
            unescape_nl_loop(bytes, idx + 2, len, List.append(acc, 10.U8))
        } else {
            unescape_nl_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

contains_ci_bytes : Str, List(U8) -> Bool
contains_ci_bytes = |hay_str, needle_lower| {
    hay_lower = lowercase_bytes(Str.to_utf8(hay_str))
    match find_bytes_from(hay_lower, needle_lower, 0) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

find_bytes_from : List(U8), List(U8), U64 -> Try(U64, [NotFound])
find_bytes_from = |hay, needle, pos| {
    hlen = List.len(hay)
    nlen = List.len(needle)
    if nlen == 0 or pos + nlen > hlen {
        Err(NotFound)
    } else if bytes_match_at(hay, needle, pos, 0, nlen) {
        Ok(pos)
    } else {
        find_bytes_from(hay, needle, pos + 1)
    }
}

bytes_match_at : List(U8), List(U8), U64, U64, U64 -> Bool
bytes_match_at = |hay, needle, pos, i, nlen| {
    if i >= nlen {
        Bool.True
    } else if byte_at(hay, pos + i) == byte_at(needle, i) {
        bytes_match_at(hay, needle, pos, i + 1, nlen)
    } else {
        Bool.False
    }
}

count_leading_byte : List(U8), U8, U64, U64 -> U64
count_leading_byte = |bytes, target, idx, len| {
    if idx >= len {
        idx
    } else if byte_at(bytes, idx) == target {
        count_leading_byte(bytes, target, idx + 1, len)
    } else {
        idx
    }
}

skip_ascii_ws : List(U8), U64, U64 -> U64
skip_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            skip_ascii_ws(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

find_ascii_ws : List(U8), U64, U64 -> U64
find_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            idx
        } else {
            find_ascii_ws(bytes, idx + 1, len)
        }
    }
}

trim_ascii_ws : List(U8) -> List(U8)
trim_ascii_ws = |bytes| {
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    end = trim_end_ws(bytes, len)
    if start >= end {
        []
    } else {
        List.sublist(bytes, { start: start, len: end - start })
    }
}

trim_edge_spaces : List(U8) -> List(U8)
trim_edge_spaces = |bytes| {
    len = List.len(bytes)
    end = trim_end_crlf(bytes, len)
    List.sublist(bytes, { start: 0, len: end })
}

trim_end_crlf : List(U8), U64 -> U64
trim_end_crlf = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 10 or b == 13 {
            trim_end_crlf(bytes, end - 1)
        } else {
            end
        }
    }
}

trim_end_ws : List(U8), U64 -> U64
trim_end_ws = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_ws(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_u64_loop(bytes, 0, len, 0, fallback)
    }
}

parse_u64_loop : List(U8), U64, U64, U64, U64 -> U64
parse_u64_loop = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_u64_loop(bytes, idx + 1, len, acc * 10 + (b - 48).to_u64(), fallback)
            }
        } else {
            fallback
        }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# =========================================================================
# Inline Expect Tests
# =========================================================================

# Default document parses 4 sections, renders Semantic JSON v1 with Table of Contents, and has zero ESC in stdio
expect {
    m0 = init(0)
    doc = parse_markdown(m0.markdown)
    v = view(m0)
    sv = stdio_view(m0)
    List.len(doc.sections) == 4
    and Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(v, "Table of Contents")
    and !Line.has_escape(sv)
    and wants(m0) == "{}"
}

# Pagination: next, prev, page <n>, and boundary clamping
expect {
    m0 = init(0)
    m1 = update(m0, 1, "next")
    m2 = update(m1, 1, "page 4")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "prev")
    m5 = update(m4, 1, "page 0")
    m6 = update(m5, 1, "page 999")
    m1.page == 2
    and m2.page == 4
    and m3.page == 4
    and m4.page == 3
    and m5.page == 1
    and m6.page == 4
}

# Search finds case-insensitive matches across sections and clears cleanly
expect {
    m0 = init(0)
    m1 = update(m0, 1, "search EPUB")
    m2 = update(m1, 1, "clear_search")
    Str.contains(records(m1), "\"search_query\":\"EPUB\"")
    and !Str.contains(records(m1), "\"search_hit_count\":0")
    and Str.contains(records(m2), "\"search_hit_count\":0")
}

# TOC command & dynamic load command with escaped newlines
expect {
    m0 = init(0)
    m_toc = update(m0, 1, "toc")
    m_load = update(m0, 1, "load # Custom Book\\nFirst paragraph.\\n## Chapter Two\\nSecond paragraph.")
    doc = parse_markdown(m_load.markdown)
    Str.contains(m_toc.last_msg, "TOC (4):")
    and doc.doc_title == "Custom Book"
    and List.len(doc.sections) == 2
    and m_load.page == 1
}

# Deterministic PDF 1.4 export via id-pdf: identical bytes, header, xref, 20-byte free entry, %%EOF
expect {
    m0 = init(0)
    m1 = update(m0, 1, "export_pdf")
    p1 = render_document_pdf(m1.markdown)
    p2 = render_document_pdf(m1.markdown)
    p1 == p2
    and Str.starts_with(p1, "%PDF-1.4\n")
    and Str.ends_with(p1, "%%EOF\n")
    and Str.contains(p1, "xref\n")
    and Str.contains(p1, "0000000000 65535 f \n")
    and Str.contains(p1, "/Type /Catalog")
    and Str.contains(p1, "/Type /Pages")
    and m1.exported_pdf
    and Str.contains(records(m1), "\"pdf_exported\":true")
}

# Container validation: parse_pdf accepts valid PDF 1.4 and rejects truncated/corrupt input with corrupt_pdf
expect {
    m0 = init(0)
    valid_pdf = render_document_pdf(m0.markdown)
    m_ok = update(m0, 1, "parse_pdf ${valid_pdf}")
    m_bad = update(m0, 1, "parse_pdf %PDF-CORRUPT-TRUNCATED")
    m_ok.parse_status == "ok"
    and m_ok.parse_error == ""
    and m_bad.parse_status == "error"
    and m_bad.parse_error == "corrupt_pdf"
    and Str.contains(records(m_bad), "\"parse_error\":\"corrupt_pdf\"")
}

# Container validation: parse_epub accepts PK + application/epub+zip and rejects invalid input with corrupt_epub
expect {
    m0 = init(0)
    m_ok = update(m0, 1, "parse_epub PK\u(03)\u(04)mimetypeapplication/epub+zip")
    m_bad = update(m0, 1, "parse_epub NOT-A-ZIP-ARCHIVE")
    m_ok.parse_status == "ok"
    and m_ok.parse_error == ""
    and m_bad.parse_status == "error"
    and m_bad.parse_error == "corrupt_epub"
    and Str.contains(records(m_bad), "\"parse_error\":\"corrupt_epub\"")
}

# Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(update(init(0), 1, "page 3"), 1, "search xref"), 1, "export_pdf")
    rt = restore(snapshot(m1))
    bad = restore("<<<malformed-not-json-\u(00)-snapshot>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and records(rt) == records(m1)
    and bad.page == 1
    and bad.search_query == ""
}

expect {
    visible = update(init(0), 1, "load # Opening\\nFirst body is retained.\\n# Next\\nSecond body is retained.")
    hidden = update(visible, 1, "toc off")
    paged = update(hidden, 1, "next")
    resumed = restore(snapshot(paged))
    shown = update(resumed, 1, "toc on")
    bare = update(resumed, 1, "toc")
    Str.contains(view(visible), "Table of Contents")
    and !Str.contains(view(hidden), "Table of Contents")
    and Str.contains(view(hidden), "First body is retained.")
    and !Str.contains(stdio_view(hidden), "TOC:")
    and Str.contains(records(hidden), "\"toc\":")
    and !resumed.show_toc
    and resumed.page == paged.page
    and Str.contains(view(resumed), "Second body is retained.")
    and !Str.contains(stdio_view(resumed), "TOC:")
    and Str.contains(view(shown), "Table of Contents")
    and Str.contains(stdio_view(shown), "TOC:")
    and shown.page == resumed.page
    and bare.show_toc
}

expect {
    loaded = update(init(0), 1, "load # Opening\\nIntroduction only.\\n# Recipes\\nNeedle in the recipe.\\n# Notes\\nThe other needle.")
    hidden = update(loaded, 1, "toc off")
    searched = update(hidden, 1, "search needle")
    hits = view(searched)
    opened = update(searched, 1, "page 3")
    opened_doc = parse_markdown(opened.markdown)
    opened_section = current_section(opened_doc, opened.page)
    !Str.contains(hits, "Table of Contents")
    and Str.contains(hits, "\"kind\":\"link\",\"attrs\":{\"to\":\"#page-2\",\"label\":\"Page 2 [Recipes]: Needle in the recipe.\",\"action\":\"page 2\"}")
    and Str.contains(hits, "\"kind\":\"link\",\"attrs\":{\"to\":\"#page-3\",\"label\":\"Page 3 [Notes]: The other needle.\",\"action\":\"page 3\"}")
    and opened.page == 3 and opened_section.title == "Notes"
    and opened.search_query == "needle" and !opened.show_toc
    and Str.contains(view(opened), "\"action\":\"page 2\"")
}
