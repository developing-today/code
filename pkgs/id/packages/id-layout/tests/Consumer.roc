import layout.FlexTrack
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
    slots = Layout.solve(Layout.preset_quarters, { x: 5, y: 7, width: 40, height: 25 })
    active = Layout.active_slots(slots)
    found = match (Layout.find_slot(slots, "bottom_right"), Layout.find_slot(slots, "missing")) {
        (Ok(s), Err(NotFound)) => s.active and s.rect.width == 20 and s.rect.height == 12
        _ => Bool.False
    }
    List.len(active) == 4 and Layout.total_active_area(slots) == 1000.U64 and found
}

expect {
    slots = Layout.solve(Layout.preset_tabbed, { x: 0, y: 0, width: 50, height: 11 })
    active = Layout.active_slots(slots)
    List.len(active) == 1 and Layout.total_active_area(slots) == 500.U64
}

expect {
    view_edge = 4294967295.U32
    match (
        Layout.intersect_rect({ x: view_edge - 1, y: view_edge, width: 200, height: 2 },
            { x: view_edge, y: view_edge, width: 2, height: 200 }),
        Layout.intersect_rect({ x: 0, y: 0, width: 5, height: 5 }, { x: 5, y: 1, width: 2, height: 3 }),
        Layout.intersect_rect({ x: 1, y: 1, width: 0, height: 5 }, { x: 0, y: 0, width: 8, height: 8 }),
    ) {
        (Ok(one_pixel), Err(Empty), Err(Empty)) =>
            one_pixel.x == view_edge and one_pixel.y == view_edge and one_pixel.width == 1 and one_pixel.height == 1
        _ => Bool.False
    }
}

expect {
    view_slots = Layout.solve(Layout.preset_quarters, { x: 5, y: 7, width: 40, height: 24 })
    view_clips = Layout.clip_active_slots(view_slots, { x: 17, y: 11, width: 16, height: 6 })
    match (view_clips, List.get(view_slots, 0), List.get(view_slots, 1)) {
        ([clip_left, clip_right], Ok(original_left), Ok(original_right)) =>
            clip_left.slot_id == original_left.slot_id and clip_right.slot_id == original_right.slot_id
            and clip_left.app_id == original_left.app_id and clip_right.session_id == original_right.session_id
            and clip_left.rect == { x: 17, y: 11, width: 8, height: 6 }
            and clip_right.rect == { x: 25, y: 11, width: 8, height: 6 }
        _ => Bool.False
    }
}

expect {
    view_tabbed = Layout.solve(Layout.preset_tabbed, { x: 0, y: 0, width: 80, height: 60 })
    view_active = Layout.clip_active_slots(view_tabbed, { x: 0, y: 0, width: 80, height: 60 })
    List.len(view_active) == 1 and List.is_empty(Layout.clip_active_slots(view_tabbed, { x: 0, y: 0, width: 0, height: 60 }))
}

expect {
    focus_grid = Layout.solve(Layout.preset_quarters, { x: 5, y: 7, width: 40, height: 24 })
    match focus_grid {
        [upper_left, upper_right, _, lower_right] => match (
            Layout.focus_step(focus_grid, upper_left.slot_id, Layout.FocusDirection.Forward),
            Layout.focus_step(focus_grid, upper_left.slot_id, Layout.FocusDirection.Backward),
            Layout.focus_step(focus_grid, lower_right.slot_id, Layout.FocusDirection.Forward),
            Layout.focus_step(focus_grid, "stale-id", Layout.FocusDirection.Backward),
        ) {
            (Ok(forward_step), Ok(backward_step), Ok(wrapped_step), Ok(recovered_step)) =>
                forward_step.slot_id == upper_right.slot_id and backward_step.slot_id == lower_right.slot_id
                and wrapped_step.slot_id == upper_left.slot_id and recovered_step.slot_id == upper_left.slot_id
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    focus_edge = 4294967295.U32
    focus_narrow = Layout.solve(Layout.preset_thirds_h, { x: focus_edge, y: 0, width: 1, height: 1 })
    focus_tabs = Layout.solve(Layout.preset_tabbed, { x: 0, y: 0, width: 80, height: 80 })
    focus_offscreen = Layout.clip_active_slots(focus_tabs, { x: 800, y: 800, width: 20, height: 20 })
    match (focus_narrow, focus_tabs) {
        ([only, empty_slot, _], [visible_tab, hidden_tab, _]) => match (
            Layout.focus_step(focus_narrow, empty_slot.slot_id, Layout.FocusDirection.Forward),
            Layout.focus_step(focus_tabs, hidden_tab.slot_id, Layout.FocusDirection.Backward),
            Layout.focus_step(focus_offscreen, visible_tab.slot_id, Layout.FocusDirection.Forward),
        ) {
            (Ok(nonempty_step), Ok(visible_step), Err(NotFound)) =>
                nonempty_step.slot_id == only.slot_id and visible_step.slot_id == visible_tab.slot_id
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    endpoint_grid = Layout.solve(Layout.preset_quarters, { x: 5, y: 7, width: 40, height: 24 })
    match endpoint_grid {
        [first_slot, middle_slot, _, last_slot] => match (
            Layout.focus_endpoint(endpoint_grid, Layout.FocusEndpoint.First),
            Layout.focus_endpoint(endpoint_grid, Layout.FocusEndpoint.Last),
            Layout.focus_endpoint([{ ..first_slot, active: Bool.False }, middle_slot,
                { ..last_slot, rect: { ..last_slot.rect, width: 0 } }], Layout.FocusEndpoint.Last),
        ) {
            (Ok(first_focus), Ok(last_focus), Ok(filtered_focus)) =>
                first_focus.slot_id == first_slot.slot_id and last_focus.slot_id == last_slot.slot_id
                and filtered_focus.slot_id == middle_slot.slot_id
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (
    Layout.focus_endpoint([], Layout.FocusEndpoint.First),
    Layout.focus_endpoint([], Layout.FocusEndpoint.Last),
) {
    (Err(NotFound), Err(NotFound)) => Bool.True
    _ => Bool.False
}

expect {
    fixtures = Layout.solve(Layout.preset_quarters, { x: 0, y: 0, width: 40, height: 20 })
    match List.first(fixtures) {
        Err(_) => Bool.False
        Ok(template) => {
            huge = { ..template, rect: { x: 0, y: 0, width: 4294967295, height: 4294967295 } }
            huge_hidden = { ..huge, active: Bool.False }
            match (
                Layout.total_active_area_checked(fixtures),
                Layout.total_active_area_checked([huge, huge_hidden]),
                Layout.total_active_area_checked([huge, huge]),
            ) {
                (Ok(normal), Ok(single), Err(Overflow)) =>
                    normal == 800 and single == 18446744065119617025
                    and Layout.total_active_area([huge, huge]) == 18446744073709551615
                _ => Bool.False
            }
        }
    }
}

# The gap is deducted before distributing the uneven remainder.
expect FlexTrack.split_two(101, 1, 1, 2) == Ok({ first: 50, second: 49, gap: 2 })
