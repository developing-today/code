import lib.Line

## Pure descriptors only. Query bytes and frames must cross the real host
## capability and schema gates before any live query or subscription.
Graph := {}.{
    GraphQuery(row) := {
        descriptor_bytes : List(U8),
        decode_row : (List(U8) -> Try(row, [InvalidRow])),
    }.{}

    GraphFrame := [RowAdded(List(U8)), RowRemoved(Str), Reset].{}
    GraphDelta(row) := [Added(row), Removed(Str), ResetRequired].{}
    GraphBatch(row) := [BatchDeltas(List(GraphDelta(row))), BatchResetRequired].{}

    query : List(U8), (List(U8) -> Try(row, [InvalidRow])) -> GraphQuery(row)
    query = |descriptor_bytes, decode_row| { descriptor_bytes, decode_row }

    ## A reset invalidates the caller's projection; it is not an empty row.
    ## A removal uses an opaque identifier rather than evaluating raw data.
    decode_delta : GraphQuery(row), GraphFrame -> Try(GraphDelta(row), [InvalidRow])
    decode_delta = |descriptor, frame| match frame {
        RowAdded(bytes) => match (descriptor.decode_row)(bytes) {
            Ok(row) => Ok(Added(row))
            Err(InvalidRow) => Err(InvalidRow)
        }
        RowRemoved(id) => Ok(Removed(id))
        Reset => Ok(ResetRequired)
    }

    ## A reset anywhere invalidates the entire batch; no decoded row
    ## from this batch should be applied to the caller's former view.
    decode_batch : GraphQuery(row), List(GraphFrame) -> Try(GraphBatch(row), [InvalidRow])
    decode_batch = |descriptor, frames| {
        resets = List.any(frames, |frame| match frame {
            Reset => Bool.True
            _ => Bool.False
        })
        if resets {
            Ok(BatchResetRequired)
        } else {
            decoded = List.fold(frames, Ok([]), |acc, frame| match acc {
                Err(InvalidRow) => Err(InvalidRow)
                Ok(deltas) => match decode_delta(descriptor, frame) {
                    Ok(delta) => Ok(List.append(deltas, delta))
                    Err(InvalidRow) => Err(InvalidRow)
                }
            })
            match decoded {
                Ok(deltas) => Ok(BatchDeltas(deltas))
                Err(InvalidRow) => Err(InvalidRow)
            }
        }
    }

    ## Limit a cursorless subscription batch before running row decoders.
    ## A reset counts as a frame but costs zero payload bytes.
    decode_batch_with_limits : GraphQuery(row), List(GraphFrame), { frames : U64, payload_bytes : U64 } ->
        Try(GraphBatch(row), [FrameBudgetExceeded, PayloadBudgetExceeded, InvalidRow])
    decode_batch_with_limits = |descriptor, frames, limits| {
        if List.len(frames) > limits.frames {
            Err(FrameBudgetExceeded)
        } else {
            match remaining_payload_budget(frames, limits.payload_bytes) {
                Err(PayloadBudgetExceeded) => Err(PayloadBudgetExceeded)
                Ok(_) => match decode_batch(descriptor, frames) {
                    Ok(result) => Ok(result)
                    Err(InvalidRow) => Err(InvalidRow)
                }
            }
        }
    }

    GraphPage := { prior : U64, through : U64, frames : List(GraphFrame) }.{}
    PageResult(row) := [PageDeltas({ next : U64, deltas : List(GraphDelta(row)) }), PageResetRequired].{}

    ## Apply only to a page the host supplied for this query. The watermarks
    ## describe a covered interval, not the number of visible rows. A filtered
    ## empty interval can still advance; a reset requires a new projection.
    decode_page : GraphQuery(row), U64, GraphPage -> Try(PageResult(row),
        [CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])
    decode_page = |descriptor, saved, page| {
        if page.prior != saved {
            Err(CursorMismatch)
        } else if page.through < page.prior {
            Err(InvertedPage)
        } else if List.len(page.frames) > 256 {
            Err(TooManyFrames)
        } else if page.through == page.prior and List.len(page.frames) != 0 {
            Err(StalledPage)
        } else {
            match decode_batch(descriptor, page.frames) {
                Ok(BatchDeltas(deltas)) => Ok(PageDeltas({ next: page.through, deltas: deltas }))
                Ok(BatchResetRequired) => Ok(PageResetRequired)
                Err(InvalidRow) => Err(InvalidRow)
            }
        }
    }

    ## Decode at most 16 host-supplied pages from one saved cursor.
    ## If a page refuses or resets, no prefix deltas or cursor are returned.
    ## Like decode_page, this neither authenticates nor fetches the pages.
    decode_pages : GraphQuery(row), U64, List(GraphPage) -> Try(PageResult(row),
        [TooManyPages, CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])
    decode_pages = |descriptor, saved, pages| {
        if List.len(pages) > 16 {
            Err(TooManyPages)
        } else {
            List.fold(pages, Ok(PageDeltas({ next: saved, deltas: [] })), |state, page| match state {
                Err(reason) => Err(reason)
                Ok(PageResetRequired) => Ok(PageResetRequired)
                Ok(PageDeltas(prefix)) => match decode_page(descriptor, prefix.next, page) {
                    Err(reason) => Err(reason)
                    Ok(PageResetRequired) => Ok(PageResetRequired)
                    Ok(PageDeltas(decoded)) =>
                        Ok(PageDeltas({ next: decoded.next, deltas: List.concat(prefix.deltas, decoded.deltas) }))
                }
            })
        }
    }

    ## An optional aggregate frame budget, checked before any row decoder runs.
    ## Count every frame, including resets; filtered empty pages cost nothing.
    ## The original per-page and page-count limits still apply.
    decode_pages_with_budget : GraphQuery(row), U64, List(GraphPage), U64 -> Try(PageResult(row),
        [TooManyPages, FrameBudgetExceeded, CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])
    decode_pages_with_budget = |descriptor, saved, pages, max_frames| {
        if List.len(pages) > 16 {
            Err(TooManyPages)
        } else {
            match remaining_frame_budget(pages, max_frames) {
                Err(FrameBudgetExceeded) => Err(FrameBudgetExceeded)
                Ok(_) => match decode_pages(descriptor, saved, pages) {
                    Ok(decoded) => Ok(decoded)
                    Err(reason) => Err(reason)
                }
            }
        }
    }

    ## Further bound the payload bytes which a caller is prepared to decode.
    ## Charge raw added-row bytes and UTF-8 removal IDs, not wire overhead or
    ## decoded objects. Refuse an oversized batch before running any decoder.
    decode_pages_with_limits : GraphQuery(row), U64, List(GraphPage), { frames : U64, payload_bytes : U64 } -> Try(PageResult(row),
        [TooManyPages, FrameBudgetExceeded, PayloadBudgetExceeded, CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])
    decode_pages_with_limits = |descriptor, saved, pages, limits| {
        if List.len(pages) > 16 {
            Err(TooManyPages)
        } else if List.any(pages, |page| List.len(page.frames) > 256) {
            Err(TooManyFrames)
        } else {
            match remaining_frame_budget(pages, limits.frames) {
                Err(FrameBudgetExceeded) => Err(FrameBudgetExceeded)
                Ok(_) => {
                    remaining = List.fold(pages, Ok(limits.payload_bytes), |state, page| match state {
                        Err(PayloadBudgetExceeded) => Err(PayloadBudgetExceeded)
                        Ok(left) => remaining_payload_budget(page.frames, left)
                    })
                    match remaining {
                        Err(PayloadBudgetExceeded) => Err(PayloadBudgetExceeded)
                        Ok(_) => match decode_pages(descriptor, saved, pages) {
                            Ok(result) => Ok(result)
                            Err(reason) => Err(reason)
                        }
                    }
                }
            }
        }
    }

    ## A caller may choose a smaller page budget than the SDK ceiling.
    ## Every page counts, including empty cursor-advance pages. Excess pages
    ## are rejected before scanning frames or decoding rows.
    decode_pages_with_page_limit : GraphQuery(row), U64, List(GraphPage), { pages : U64, frames : U64, payload_bytes : U64 } -> Try(PageResult(row),
        [TooManyPages, FrameBudgetExceeded, PayloadBudgetExceeded, CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])
    decode_pages_with_page_limit = |descriptor, saved, pages, limits| {
        if List.len(pages) > limits.pages {
            Err(TooManyPages)
        } else {
            decode_pages_with_limits(descriptor, saved, pages, { frames: limits.frames, payload_bytes: limits.payload_bytes })
        }
    }

    ## Validate continuity and budgets, then require the independently
    ## expected final cursor. Reset still requires a new projection.
    ## This is not authentication of the host or either watermark.
    decode_to_expected_cursor : GraphQuery(row), U64, U64, List(GraphPage), { pages : U64, frames : U64, payload_bytes : U64 } -> Try(PageResult(row),
        [TooManyPages, FrameBudgetExceeded, PayloadBudgetExceeded, CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow, UnexpectedFinalCursor])
    decode_to_expected_cursor = |descriptor, saved, expected, pages, limits| match decode_pages_with_page_limit(descriptor, saved, pages, limits) {
        Err(reason) => Err(reason)
        Ok(PageResetRequired) => Ok(PageResetRequired)
        Ok(PageDeltas(result)) => {
            if result.next == expected { Ok(PageDeltas(result)) }
            else { Err(UnexpectedFinalCursor) }
        }
    }

    remaining_payload_budget : List(GraphFrame), U64 -> Try(U64, [PayloadBudgetExceeded])
    remaining_payload_budget = |frames, budget| List.fold_until(frames, Ok(budget), |state, frame| match state {
        Err(PayloadBudgetExceeded) => Break(Err(PayloadBudgetExceeded))
        Ok(left) => {
            bytes = match frame {
                RowAdded(encoded) => List.len(encoded)
                RowRemoved(id) => Str.count_utf8_bytes(id)
                Reset => 0
            }
            if bytes > left { Break(Err(PayloadBudgetExceeded)) } else { Continue(Ok(left - bytes)) }
        }
    })

    remaining_frame_budget : List(GraphPage), U64 -> Try(U64, [FrameBudgetExceeded])
    remaining_frame_budget = |pages, max_frames| List.fold(pages, Ok(max_frames), |state, page| match state {
        Err(FrameBudgetExceeded) => Err(FrameBudgetExceeded)
        Ok(left) => {
            size = List.len(page.frames)
            if size > left { Err(FrameBudgetExceeded) } else { Ok(left - size) }
        }
    })

    ## Pure proposals for id graph. The host checks IDs, object existence,
    ## field bounds and the caller's authority before applying any proposal.
    Operation := [
        Document(Str, Str),
        Link(Str, Str, Str, Str, Bool),
        TextProperty(Str, Str, Str),
        IntProperty(Str, Str, I64),
        BoolProperty(Str, Str, Bool),
    ].{}

    ## Distinguish raw descriptor keys from app-local names and id:// URIs.
    ## This shape check cannot tell whether the object exists or is readable.
    is_descriptor_id : Str -> Bool
    is_descriptor_id = |identifier| {
        prefix = Str.to_utf8("content/raw-blake3-256.")
        n = List.len(prefix)
        bytes = Str.to_utf8(identifier)
        if List.len(bytes) != n + 64 {
            Bool.False
        } else {
            List.sublist(bytes, { start: 0, len: n }) == prefix and
                List.all(List.drop_first(bytes, n), |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))
        }
    }

    ## Emit a single JSON request. No path, credentials or implicit execution.
    plan : List(Operation) -> Try(Str, [TooManyOperations, RequestTooLarge])
    plan = |operations| plan_with_budget(operations, 8388608)

    ## A smaller application budget counts final UTF-8 bytes, including
    ## escaping, commas and the outer envelope. It cannot raise the hard cap.
    plan_with_budget : List(Operation), U64 -> Try(Str, [TooManyOperations, RequestTooLarge])
    plan_with_budget = |operations, max_bytes| {
        limit = if max_bytes < 8388608 { max_bytes } else { 8388608 }
        prefix = "{\"operations\":["
        suffix = "]}"
        overhead = List.len(Str.to_utf8(prefix)) + List.len(Str.to_utf8(suffix))
        if List.len(operations) > 1024 {
            Err(TooManyOperations)
        } else if limit < overhead {
            Err(RequestTooLarge)
        } else {
            bounded = List.fold(operations, Ok({ remaining: limit - overhead, parts: [] }), |state, operation| match state {
                Err(RequestTooLarge) => Err(RequestTooLarge)
                Ok(acc) => {
                    comma = if List.len(acc.parts) == 0 { 0 } else { 1 }
                    if comma > acc.remaining or raw_fields_fit(operation, acc.remaining - comma) == Bool.False {
                        Err(RequestTooLarge)
                    } else {
                        fragment = encode_operation(operation)
                        size = List.len(Str.to_utf8(fragment))
                        if size > acc.remaining - comma {
                            Err(RequestTooLarge)
                        } else {
                            Ok({ remaining: acc.remaining - comma - size, parts: List.append(acc.parts, fragment) })
                        }
                    }
                }
            })
            match bounded {
                Ok(acc) => Ok(Str.join_with([prefix, Str.join_with(acc.parts, ","), suffix], ""))
                Err(RequestTooLarge) => Err(RequestTooLarge)
            }
        }
    }

    ## Bound a proposal by both operation count and final UTF-8 bytes.
    ## The caller count can lower but never raise the SDK hard cap.
    ## Refuse excessive operations before creating JSON fragments.
    plan_with_limits : List(Operation), { operations : U64, bytes : U64 } -> Try(Str, [TooManyOperations, RequestTooLarge])
    plan_with_limits = |operations, limits| {
        if List.len(operations) > limits.operations {
            Err(TooManyOperations)
        } else {
            plan_with_budget(operations, limits.bytes)
        }
    }

    ## Quoting never shrinks these fields. Refuse a raw oversize operation
    ## before creating its escaped JSON fragment.
    raw_fields_fit : Operation, U64 -> Bool
    raw_fields_fit = |operation, remaining| {
        fields = match operation {
            Document(label, text) => [label, text]
            Link(source, relation, target, note, _) => [source, relation, target, note]
            TextProperty(subject, key, value) => [subject, key, value]
            IntProperty(subject, key, _) => [subject, key]
            BoolProperty(subject, key, _) => [subject, key]
        }
        match List.fold(fields, Ok(remaining), |state, field| match state {
            Err(TooLong) => Err(TooLong)
            Ok(left) => {
                size = List.len(Str.to_utf8(field))
                if size > left { Err(TooLong) } else { Ok(left - size) }
            }
        }) {
            Ok(_) => Bool.True
            Err(TooLong) => Bool.False
        }
    }

    encode_operation : Operation -> Str
    encode_operation = |op| match op {
        Document(label, text) =>
            "{\"op\":\"document\",\"format\":\"text\",\"label\":${Line.json_quote(label)},\"text\":${Line.json_quote(text)}}"
        Link(source, relation, target, note, undirected) => {
            shared = if undirected { "true" } else { "false" }
            "{\"op\":\"link\",\"from\":${Line.json_quote(source)},\"relation\":${Line.json_quote(relation)},\"to\":${Line.json_quote(target)},\"note\":${Line.json_quote(note)},\"undirected\":${shared}}"
        }
        TextProperty(subject, key, value) =>
            "{\"op\":\"property\",\"subject\":${Line.json_quote(subject)},\"key\":${Line.json_quote(key)},\"value\":${Line.json_quote(value)}}"
        IntProperty(subject, key, value) =>
            "{\"op\":\"property\",\"subject\":${Line.json_quote(subject)},\"key\":${Line.json_quote(key)},\"value\":${I64.to_str(value)}}"
        BoolProperty(subject, key, value) => {
            flag = if value { "true" } else { "false" }
            "{\"op\":\"property\",\"subject\":${Line.json_quote(subject)},\"key\":${Line.json_quote(key)},\"value\":${flag}}"
        }
    }

    ## True when a frame is a projection reset signal.
    is_reset_frame : GraphFrame -> Bool
    is_reset_frame = |frame| match frame {
        Reset => Bool.True
        _ => Bool.False
    }

    ## Byte cost charged against payload budgets for a single frame.
    frame_payload_bytes : GraphFrame -> U64
    frame_payload_bytes = |frame| match frame {
        RowAdded(encoded) => List.len(encoded)
        RowRemoved(id) => Str.count_utf8_bytes(id)
        Reset => 0
    }

    ## True when a page carries zero frames (for example, a filtered cursor advance).
    is_empty_page : GraphPage -> Bool
    is_empty_page = |page| List.is_empty(page.frames)

    ## Width of a page's watermark interval; returns 0 when inverted or empty.
    page_span : GraphPage -> U64
    page_span = |page| if page.through > page.prior { page.through - page.prior } else { 0 }

    ## Stable lowercase kind tag for an operation proposal.
    operation_kind : Operation -> Str
    operation_kind = |op| match op {
        Document(_, _) => "document"
        Link(_, _, _, _, _) => "link"
        TextProperty(_, _, _) => "text_property"
        IntProperty(_, _, _) => "int_property"
        BoolProperty(_, _, _) => "bool_property"
    }
}

expect Graph.is_reset_frame(Graph.GraphFrame.Reset) and
    !Graph.is_reset_frame(Graph.GraphFrame.RowAdded([1, 2])) and
    !Graph.is_reset_frame(Graph.GraphFrame.RowRemoved("n1"))

expect Graph.frame_payload_bytes(Graph.GraphFrame.Reset) == 0 and
    Graph.frame_payload_bytes(Graph.GraphFrame.RowAdded([10, 20, 30])) == 3 and
    Graph.frame_payload_bytes(Graph.GraphFrame.RowRemoved("node-1")) == 6

expect Graph.is_empty_page({ prior: 4, through: 9, frames: [] }) and
    !Graph.is_empty_page({ prior: 4, through: 9, frames: [Graph.GraphFrame.Reset] }) and
    Graph.page_span({ prior: 4, through: 9, frames: [] }) == 5 and
    Graph.page_span({ prior: 9, through: 4, frames: [] }) == 0

expect Graph.operation_kind(Graph.Operation.Document("title", "body")) == "document" and
    Graph.operation_kind(Graph.Operation.Link("a", "rel", "b", "", Bool.False)) == "link" and
    Graph.operation_kind(Graph.Operation.TextProperty("s", "k", "v")) == "text_property" and
    Graph.operation_kind(Graph.Operation.IntProperty("s", "k", 42)) == "int_property" and
    Graph.operation_kind(Graph.Operation.BoolProperty("s", "k", Bool.True)) == "bool_property"
