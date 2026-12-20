import layout.Layout

Consumer := {}.{}

## Check every slot against the next expected edge, not merely a total
## that could hide overlap plus a gap. Exercise the public package import.
covers_thirds : Bool, U32, U32 -> Bool
covers_thirds = |vertical, width, height| {
    origin_x = 17.U32
    origin_y = 23.U32
    parent = { x: origin_x, y: origin_y, width, height }
    tree = if vertical { Layout.preset_thirds_v } else { Layout.preset_thirds_h }
    slots = Layout.solve(tree, parent)
    origin = if vertical { origin_y } else { origin_x }
    end = origin + if vertical { height } else { width }
    folded = List.fold(slots, { next: origin, valid: Bool.True }, |acc, slot| {
        start = if vertical { slot.rect.y } else { slot.rect.x }
        span = if vertical { slot.rect.height } else { slot.rect.width }
        same_plane = if vertical {
            slot.rect.x == origin_x and slot.rect.width == width
        } else {
            slot.rect.y == origin_y and slot.rect.height == height
        }
        valid = acc.valid and slot.active and same_plane and start == acc.next and start + span <= end
        { next: start + span, valid }
    })
    folded.valid and folded.next == end and List.len(slots) == 3
}

spans : List(U32)
spans = [0, 1, 2, 3, 4, 37, 100, 101]

expect List.all(spans, |width| covers_thirds(Bool.False, width, 13))
expect List.all(spans, |height| covers_thirds(Bool.True, 13, height))
expect covers_thirds(Bool.True, 0, 101) and covers_thirds(Bool.False, 101, 0)

expect {
    edge = 4294967295.U32
    slots = Layout.solve(Layout.preset_single, { x: edge - 2, y: edge - 1, width: 3, height: 2 })
    match (Layout.hit_test(slots, edge, edge), Layout.hit_test(slots, edge - 3, edge)) {
        (Ok(hit), Err(NotFound)) => hit.rect.x == edge - 2 and hit.rect.y == edge - 1 and hit.active
        _ => Bool.False
    }
}

expect {
    slots = Layout.solve(Layout.preset_single, { x: 7, y: 9, width: 3, height: 2 })
    match (Layout.hit_test(slots, 9, 10), Layout.hit_test(slots, 10, 10), Layout.hit_test(slots, 9, 11)) {
        (Ok(_), Err(NotFound), Err(NotFound)) => Bool.True
        _ => Bool.False
    }
}

expect {
    edge = 4294967295.U32
    slots = Layout.solve(Layout.preset_quarters, { x: edge - 1, y: edge - 1, width: 10, height: 10 })
    match slots {
        [a, b, c, d] =>
            a.rect == { x: edge - 1, y: edge - 1, width: 1, height: 1 } and
                b.rect == { x: edge, y: edge - 1, width: 1, height: 1 } and
                c.rect == { x: edge - 1, y: edge, width: 1, height: 1 } and
                d.rect == { x: edge, y: edge, width: 1, height: 1 }
        _ => Bool.False
    }
}

expect {
    edge = 4294967295.U32
    slots = Layout.solve(Layout.preset_thirds_h, { x: edge, y: 0, width: 1, height: 1 })
    match slots {
        [a, b, c] => a.rect.x == edge and a.rect.width == 1 and
            b.rect.x == edge and b.rect.width == 0 and c.rect.x == edge and c.rect.width == 0
        _ => Bool.False
    }
}

expect {
    edge = 4294967295.U32
    slots = Layout.solve(Layout.preset_multi_side_panel, { x: edge, y: edge, width: 200, height: 200 })
    match (slots, Layout.hit_test(slots, edge, edge)) {
        ([left, main, right], Ok(hit)) =>
            left.rect.x == edge and left.rect.width == 1 and left.rect.height == 1 and
                main.rect.x == edge and main.rect.width == 0 and
                right.rect.x == edge and right.rect.width == 0 and hit.slot_id == "left_panel"
        _ => Bool.False
    }
}

expect {
    edge = 4294967295.U32
    slots = Layout.solve(Layout.preset_tabbed, { x: edge, y: edge - 1, width: 200, height: 200 })
    match (slots, Layout.hit_test(slots, edge, edge - 1), Layout.hit_test(slots, edge, edge)) {
        ([selected, hidden1, hidden2], Err(NotFound), Ok(hit)) =>
            selected.rect.y == edge and selected.rect.height == 1 and selected.rect.width == 1 and
                hidden1.rect.width == 0 and hidden2.rect.width == 0 and
                !hidden1.active and !hidden2.active and hit.slot_id == "tab_1"
        _ => Bool.False
    }
}

expect {
    slots = Layout.solve(Layout.preset_tabbed, { x: 0, y: 0, width: 100, height: 40 })
    visible = Layout.active_slots(slots)
    found = Layout.find_slot(slots, "tab_2")
    missing = Layout.find_slot(slots, "no_such_slot")
    match (visible, found, missing) {
        ([only], Ok(tab2), Err(NotFound)) =>
            only.slot_id == "tab_1" and
                !tab2.active and
                Layout.slot_count(Layout.preset_tabbed) == 3 and
                Layout.rect_area(only.rect) == 3900.U64
        _ => Bool.False
    }
}

expect Layout.rect_area({ x: 0, y: 0, width: 100000, height: 100000 }) == 10000000000.U64
