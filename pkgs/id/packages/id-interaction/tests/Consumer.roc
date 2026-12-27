import interaction.Form
import interaction.Validate
import interaction.Focus
import interaction.Selection
import interaction.Page
import interaction.Shortcut
import interaction.Filter
import interaction.Toast
import interaction.Pagination
import interaction.ScrollAnchor
import interaction.StepFlow
import interaction.SplitPane
import interaction.DragThreshold
import interaction.LongPress
import interaction.DoubleTap
import interaction.SwipeGesture
import interaction.PinchZoom
import interaction.HoverDelay
import interaction.KeyRepeat
import interaction.CaretClamp
import interaction.KineticScroll
import interaction.SnapGrid
import interaction.ViewportScroll

## Verify externally imported interaction APIs with data-only inputs.
Consumer := {}.{}

# Oracle: shape errors in schema order. Duplicates outrank nontext regardless of order.
entries : List(Form.Entry)
entries = [
    { name: "file", value: NonText },
    { name: "page", value: Text("02") },
    { name: "a", value: NonText },
    { name: "a", value: Text("ignored") },
    { name: "b", value: Text("ignored") },
    { name: "b", value: NonText },
]

expect match Form.failures(entries, ["absent", "page", "file", "a", "b"]) {
    [first, second, third, fourth] =>
        first.field == "absent" and first.reason == Missing and
        second.field == "file" and second.reason == NotText and
        third.field == "a" and third.reason == Duplicate and
        fourth.field == "b" and fourth.reason == Duplicate
    _ => Bool.False
}

# Oracle: the decoded decimal page selects the final two of ten rows.
expect match Form.text(entries, "page") {
    Err(_) => Bool.False
    Ok(text) => match Validate.natural(text, 0, 99) {
        Err(_) => Bool.False
        Ok(number) => match Page.window(10, 4, number) {
            Ok(view) => view.page == 2 and view.pages == 3 and view.start == 8 and view.end == 10
            Err(_) => Bool.False
        }
    }
}

# Oracle: UTF-8 byte lengths, syntax priority, and the U64 range.
expect Validate.required(" \r\n\t", 4) == Err(Blank)
expect Validate.required("", 1) == Err(Blank)
expect Validate.required("é", 1) == Err(TooLong)
expect Validate.required(" é ", 4) == Ok(" é ")
expect Validate.natural("00", 1, 2) == Err(OutOfRange)
expect Validate.natural("999x", 1, 9) == Err(BadDigits)
expect Validate.natural("1", 4, 1) == Err(InvalidBounds)
expect Validate.natural("18446744073709551615", 0, 18446744073709551615) == Ok(18446744073709551615)
expect Validate.natural("18446744073709551616", 0, 18446744073709551615) == Err(OutOfRange)

# Oracle: enabled positions form the ordered cycle [1, 3] when wrapping.
mask : List(Bool)
mask = [Bool.False, Bool.True, Bool.False, Bool.True, Bool.False]

expect Focus.move(mask, None, First, Bool.False) == At(1)
expect Focus.move(mask, At(0), Last, Bool.False) == At(3)
expect Focus.move(mask, At(1), Next, Bool.False) == At(3)
expect Focus.move(mask, At(3), Next, Bool.True) == At(1)
expect Focus.move(mask, At(1), Previous, Bool.True) == At(3)
expect Focus.move(mask, At(1), Previous, Bool.False) == At(1)
expect Focus.move(mask, At(50), Previous, Bool.False) == At(3)
expect Focus.move([Bool.False], None, Next, Bool.True) == None
expect Focus.move([], None, Previous, Bool.True) == None

# Oracle: a drag crossing its anchor keeps the original pivot until a plain pick.
expect {
    pivot = Selection.pick(8, Empty, 3, Bool.False)
    left = Selection.pick(8, pivot, 1, Bool.True)
    right = Selection.pick(8, left, 7, Bool.True)
    reset = Selection.pick(8, right, 2, Bool.False)
    a = Selection.bounds(8, left)
    b = Selection.bounds(8, right)
    c = Selection.bounds(5, right)
    d = Selection.bounds(8, reset)
    a.start == 1 and a.end == 4 and b.start == 3 and b.end == 8 and
        c.start == 3 and c.end == 5 and d.start == 2 and d.end == 3 and
        Selection.bounds(0, right).end == 0
}

# Oracle: each valid row belongs to exactly its containing, at most size-wide page.
contains_row : U64, U64, U64 -> Bool
contains_row = |total, size, row| {
    if row == total { Bool.True }
    else {
        match Page.reveal(total, size, row) {
            Err(_) => Bool.False
            Ok(view) =>
                view.start <= row and row < view.end and view.end <= total and
                view.end - view.start <= size and view.page < view.pages and
                view.start % size == 0 and contains_row(total, size, row + 1)
        }
    }
}

expect List.all([1, 2, 3, 7, 8, 16, 17, 18, 64], |size| contains_row(17, size, 0))
expect match Page.window(1, 0, 0) {
    Err(ZeroSize) => Bool.True
    _ => Bool.False
}
expect match Page.window(0, 10, 99) {
    Ok(view) => view.pages == 0 and view.start == 0 and view.end == 0
    _ => Bool.False
}
expect match Page.window(18446744073709551615, 2, 18446744073709551615) {
    Ok(view) => view.start == 18446744073709551614 and view.end == 18446744073709551615
    _ => Bool.False
}

is_selection : [Empty, Selected(Selection.Range)], U64, U64 -> Bool
is_selection = |selection, anchor, cursor| match selection {
    Empty => Bool.False
    Selected(span) => span.anchor == anchor and span.cursor == cursor
}

expect {
    reversed = Selected({ anchor: 5, cursor: 2 })
    is_selection(Selection.after_remove(8, reversed, 0), 4, 1) and
        is_selection(Selection.after_remove(8, reversed, 3), 4, 2) and
        is_selection(Selection.after_remove(8, reversed, 7), 5, 2)
}

expect {
    forward = Selected({ anchor: 2, cursor: 5 })
    reversed = Selected({ anchor: 5, cursor: 2 })
    is_selection(Selection.after_remove(8, forward, 5), 2, 4) and
        is_selection(Selection.after_remove(8, reversed, 2), 4, 2)
}

expect {
    empty = match Selection.after_remove(1, Selected({ anchor: 0, cursor: 0 }), 0) {
        Empty => Bool.True
        Selected(_) => Bool.False
    }
    empty and
        is_selection(Selection.after_remove(4, Selected({ anchor: 3, cursor: 3 }), 3), 2, 2) and
        is_selection(Selection.after_remove(4, Selected({ anchor: 0, cursor: 0 }), 0), 0, 0) and
        is_selection(Selection.after_remove(4, Selected({ anchor: 10, cursor: 9 }), 4), 3, 3)
}

expect {
    # Virtual page 2 (rows 8..11) vanishes when focused row 8 is removed.
    selection = Selection.after_remove(9, Selected({ anchor: 8, cursor: 8 }), 8)
    match selection {
        Selected(span) => match Page.reveal(8, 4, span.cursor) {
            Ok(view) => span.cursor == 7 and span.anchor == 7 and view.page == 1 and view.start == 4 and view.end == 8
            Err(_) => Bool.False
        }
        Empty => Bool.False
    }
}

expect {
    # A backwards drag keeps its anchor on the later page when an earlier row goes away.
    selection = Selection.after_remove(9, Selected({ anchor: 8, cursor: 4 }), 1)
    match selection {
        Selected(span) => match Page.reveal(8, 4, span.cursor) {
            Ok(view) => span.anchor == 7 and span.cursor == 3 and view.start == 0 and view.end == 4
            Err(_) => Bool.False
        }
        Empty => Bool.False
    }
}

expect Validate.natural_with_limit("0007", 5, 9, 4) == Ok(7)
expect Validate.natural_with_limit("0007", 5, 9, 3) == Err(TooLong)
expect Validate.natural_with_limit("é1", 0, 9, 2) == Err(TooLong)
expect Validate.natural_with_limit("é1", 0, 9, 3) == Err(BadDigits)
expect Validate.natural_with_limit("42", 0, 41, 2) == Err(OutOfRange)
expect Validate.natural_with_limit("0", 9, 1, 1) == Err(InvalidBounds)

expect Focus.reconcile([Bool.True, Bool.False, Bool.True], At(1)) == At(2)
expect Focus.reconcile([Bool.True, Bool.False, Bool.False], At(2)) == At(0)
expect Focus.reconcile([Bool.True, Bool.True, Bool.False], At(1)) == At(1)
expect Focus.reconcile([Bool.True, Bool.False], At(18446744073709551615)) == At(0)
expect Focus.reconcile([Bool.True], None) == None
expect Focus.reconcile([Bool.False, Bool.False], At(1)) == None

expect {
    backward = Selected({ anchor: 7, cursor: 2 })
    is_selection(Selection.after_remove_range(10, backward, 2, 3), 4, 2)
        and is_selection(Selection.after_remove_range(10, backward, 5, 3), 4, 2)
        and is_selection(Selection.after_remove_range(10, backward, 3, 3), 4, 2)
}
expect {
    narrow = Selected({ anchor: 5, cursor: 4 })
    is_selection(Selection.after_remove_range(10, narrow, 3, 4), 3, 3)
        and is_selection(Selection.after_remove_range(10, narrow, 3, 7), 2, 2)
}
expect match Selection.after_remove_range(10, Selected({ anchor: 9, cursor: 0 }), 0, 10) {
    Empty => Bool.True
    _ => Bool.False
}
expect {
    edge = 18446744073709551615.U64
    backward = Selected({ anchor: edge - 1, cursor: 0 })
    is_selection(Selection.after_remove_range(edge, backward, edge - 3, 2), edge - 3, 0)
        and is_selection(Selection.after_remove_range(edge, backward, edge - 3, 5), edge - 1, 0)
}

expect {
    prior = Page.window(20, 5, 1) ?? crash "visible window"
    kept = Page.reflow(20, 2, prior, At(8)) ?? crash "valid reflow"
    not_visible = Page.reflow(20, 2, prior, At(10)) ?? crash "valid reflow"
    anchor = Page.reflow(20, 2, prior, NoFocus) ?? crash "valid reflow"
    at_start_is_kept = not_visible.page == anchor.page and anchor.start == 4
    kept.start == 8 and kept.end == 10 and at_start_is_kept
}
expect {
    prior = Page.window(20, 5, 3) ?? crash "visible window"
    truncated = Page.reflow(7, 3, prior, At(18)) ?? crash "valid smaller list"
    empty = Page.reflow(0, 3, prior, NoFocus) ?? crash "valid empty list"
    truncated.start == 6 and truncated.end == 7 and empty.pages == 0
}

expect {
    reversed = Selected({ anchor: 7, cursor: 2 })
    is_selection(Selection.after_insert_range(10, reversed, 2, 3), 10, 5)
        and is_selection(Selection.after_insert_range(10, reversed, 5, 3), 10, 2)
        and is_selection(Selection.after_insert_range(10, reversed, 10, 3), 7, 2)
}
expect {
    edge = 18446744073709551615.U64
    original = Selected({ anchor: edge - 2, cursor: 0 })
    is_selection(Selection.after_insert_range(edge - 1, original, 0, 1), edge - 1, 1)
        and is_selection(Selection.after_insert_range(edge - 1, original, 0, 2), edge - 2, 0)
        and is_selection(Selection.after_insert_range(8, Selected({ anchor: 12, cursor: 1 }), 9, 1), 7, 1)
}

# Oracle: select_all, count, contains, and collapse normalize stale bounds and preserve Empty.
expect match Selection.select_all(0) {
    Empty => Bool.True
    Selected(_) => Bool.False
}
expect is_selection(Selection.select_all(1), 0, 0)
expect is_selection(Selection.select_all(8), 0, 7)
expect {
    reversed = Selected({ anchor: 6, cursor: 2 })
    Selection.count(8, reversed) == 5 and
        Selection.count(5, reversed) == 3 and
        Selection.count(0, reversed) == 0 and
        Selection.count(8, Empty) == 0 and
        Selection.contains(8, reversed, 2) and
        Selection.contains(8, reversed, 6) and
        Selection.contains(8, reversed, 1) == Bool.False and
        Selection.contains(8, reversed, 7) == Bool.False and
        Selection.contains(5, reversed, 5) == Bool.False and
        Selection.contains(8, Empty, 0) == Bool.False
}
expect {
    reversed = Selected({ anchor: 6, cursor: 2 })
    stale = Selected({ anchor: 12, cursor: 2 })
    empty_collapsed = match Selection.collapse(8, Empty, ToStart) {
        Empty => Bool.True
        Selected(_) => Bool.False
    }
    empty_collapsed and
        is_selection(Selection.collapse(8, reversed, ToStart), 2, 2) and
        is_selection(Selection.collapse(8, reversed, ToEnd), 6, 6) and
        is_selection(Selection.collapse(8, reversed, ToAnchor), 6, 6) and
        is_selection(Selection.collapse(8, reversed, ToCursor), 2, 2) and
        is_selection(Selection.collapse(5, stale, ToEnd), 4, 4)
}

expect {
    batch : List(Form.Entry)
    batch = [
        { name: "name", value: Text("ada") },
        { name: "role", value: Text("admin") },
        { name: "role", value: Text("editor") },
        { name: "avatar", value: NonText },
        { name: "extra", value: Text("x") },
    ]
    Form.text_or(batch, "name", "anon") == "ada"
        and Form.text_or(batch, "nick", "anon") == "anon"
        and Form.text_or(batch, "role", "guest") == "guest"
        and Form.all_texts(batch, "role") == ["admin", "editor"]
        and Form.all_texts(batch, "none") == []
        and Form.all_texts(batch, "avatar") == []
        and Form.field_names(batch) == ["name", "role", "role", "avatar", "extra"]
        and Form.unexpected_fields(batch, ["name", "role"]) == ["avatar", "extra"]
        and Form.failure_count(batch, ["name", "role", "avatar", "missing"]) == 3
}

## Shortcut: key names normalize, and a chord needs a key.
expect Shortcut.normalize_key("esc") == "Escape" and Shortcut.chord("", Shortcut.none) == Err(EmptyKey)

## Filter matches prefixes without case; a Toast queue needs room for one item.
expect Filter.starts_with_ci("RocPlatform", "roc") and !Filter.starts_with_ci("Roc", "RocPlatform")
expect Toast.init(0) == Err(InvalidCapacity)

## Pagination: one public behaviour each, through the package.
expect Pagination.new(100, 0, 1) == Err(InvalidPageSize)

## ScrollAnchor, StepFlow: one public behaviour each, through the package.
expect ScrollAnchor.init(0, 500, 0) == Err(InvalidViewport)
expect StepFlow.init(0) == Err(EmptyFlow)

## SplitPane: one public behaviour each, through the package.
expect SplitPane.init(5_000, 6_000, 4_000) == Err(InvalidBounds)

expect DragThreshold.is_dragging(DragThreshold.update(DragThreshold.init(10, 10, 5), 13, 8))

expect {
    match LongPress.init(10, 20, 100, 50, 4) {
        Ok(press) => LongPress.is_triggered(LongPress.tick(press, 150))
        Err(_) => Bool.False
    }
}

expect {
    match DoubleTap.init(300, 12) {
        Ok(start) => {
            first = DoubleTap.tap(start, 100, 200, 1_000)
            DoubleTap.is_triggered(DoubleTap.tap(first, 106, 206, 1_300))
        }
        Err(_) => Bool.False
    }
}

expect {
    match SwipeGesture.init(40, 15) {
        Ok(cfg) => SwipeGesture.classify(cfg, 100, 100, 140, 100) == Right
        Err(_) => Bool.False
    }
}

expect {
    match PinchZoom.init(5000, 30000, 10000) {
        Ok(bounds) => PinchZoom.apply_ratio(bounds, 25000, 2, 1) == Ok(30000)
        Err(_) => Bool.False
    }
}

## HoverDelay: one public behaviour each, through the package.
expect HoverDelay.init(60001, 100) == Err(InvalidDelay)

## KeyRepeat: one public behaviour each, through the package.
expect KeyRepeat.init(0, 50) == Err(InvalidConfig)

## CaretClamp: one public behaviour each, through the package.

## KineticScroll, SnapGrid, ViewportScroll: one public behaviour each, through the package.
expect KineticScroll.init(110, 100, 5) == Err(InvalidScroll)
expect SnapGrid.init(0, 2) == Err(InvalidGrid)
