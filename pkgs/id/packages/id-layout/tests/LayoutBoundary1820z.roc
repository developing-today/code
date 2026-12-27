import layout.Layout

LayoutBoundary1820z := {}.{}

# Single-slot preset preserves exact parent bounds, including degenerate 0x0 and non-zero origins.
expect {
    parent = { x: 50.U32, y: 75.U32, width: 320.U32, height: 240.U32 }
    slots = Layout.solve(Layout.preset_single, parent)
    match slots {
        [only] => only.active and only.rect == parent
        _ => Bool.False
    }
}

expect {
    zero = { x: 0.U32, y: 0.U32, width: 0.U32, height: 0.U32 }
    slots = Layout.solve(Layout.preset_single, zero)
    match slots {
        [only] => only.active and only.rect == zero and Layout.hit_test(slots, 0, 0) == Err(NotFound)
        _ => Bool.False
    }
}

# Quarters preset produces 4 active slots that cover exact parent width and height across even and odd sizes.
quarters_cover : U32, U32 -> Bool
quarters_cover = |width, height| {
    parent = { x: 10.U32, y: 20.U32, width, height }
    slots = Layout.solve(Layout.preset_quarters, parent)
    match slots {
        [tl, tr, bl, br] =>
            tl.active and tr.active and bl.active and br.active
                and tl.rect.x == 10 and tl.rect.y == 20
                and tr.rect.x == tl.rect.x + tl.rect.width
                and tl.rect.width + tr.rect.width == width
                and bl.rect.width + br.rect.width == width
                and tl.rect.height + bl.rect.height == height
                and tr.rect.height + br.rect.height == height
                and bl.rect.y == tl.rect.y + tl.rect.height
                and br.rect.y == tr.rect.y + tr.rect.height
        _ => Bool.False
    }
}

expect List.all([0, 1, 2, 3, 10, 11, 101], |span| quarters_cover(span, 13) and quarters_cover(13, span))

# Hit-testing enforces half-open [x, x+width) x [y, y+height) boundaries.
expect {
    slots = Layout.solve(Layout.preset_single, { x: 10.U32, y: 20.U32, width: 5.U32, height: 4.U32 })
    in_tl = match Layout.hit_test(slots, 10, 20) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    in_br = match Layout.hit_test(slots, 14, 23) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    out_left = Layout.hit_test(slots, 9, 20) == Err(NotFound)
    out_top = Layout.hit_test(slots, 10, 19) == Err(NotFound)
    out_right = Layout.hit_test(slots, 15, 23) == Err(NotFound)
    out_bottom = Layout.hit_test(slots, 14, 24) == Err(NotFound)
    in_tl and in_br and out_left and out_top and out_right and out_bottom
}

# Horizontal and vertical thirds preserve exact total span with no overlap or gaps.
thirds_span_exact : Bool, U32 -> Bool
thirds_span_exact = |vertical, total| {
    parent = if vertical {
        { x: 5.U32, y: 9.U32, width: 40.U32, height: total }
    } else {
        { x: 5.U32, y: 9.U32, width: total, height: 40.U32 }
    }
    tree = if vertical { Layout.preset_thirds_v } else { Layout.preset_thirds_h }
    slots = Layout.solve(tree, parent)
    summed = List.fold(slots, 0.U32, |acc, s| acc + if vertical { s.rect.height } else { s.rect.width })
    List.len(slots) == 3 and summed == total
}

expect List.all([0, 1, 2, 3, 5, 19, 64], |n| thirds_span_exact(Bool.False, n) and thirds_span_exact(Bool.True, n))
