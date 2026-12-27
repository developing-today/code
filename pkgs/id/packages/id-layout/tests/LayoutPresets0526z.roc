import layout.Layout

## Public package regression tests for `layout.Layout` preset catalog, aliases, and split invariants.
LayoutPresets0526z := {}.{}

# All 12 declared preset_names resolve cleanly, plus the hyphenated id-default-home alias.
expect List.len(Layout.preset_names) == 12
    and List.all(
        Layout.preset_names,
        |name| match Layout.preset(name) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        },
    )
    and match (Layout.preset("id_default_home"), Layout.preset("id-default-home"), Layout.preset("no_such_preset")) {
        (Ok(a), Ok(b), Err(UnknownPreset)) => {
            rect = { x: 0.U32, y: 0.U32, width: 1200.U32, height: 800.U32 }
            Layout.solve(a, rect) == Layout.solve(b, rect)
        }
        _ => Bool.False
    }

# Split presets: split_v stacks rows along Y, split_h places columns along X with exact span conservation.
expect {
    parent = { x: 10.U32, y: 20.U32, width: 101.U32, height: 81.U32 }
    v_slots = Layout.solve(Layout.preset_split_v, parent)
    h_slots = Layout.solve(Layout.preset_split_h, parent)
    v_ok = match v_slots {
        [top, bottom] =>
            top.rect.x == 10 and bottom.rect.x == 10
                and top.rect.width == 101 and bottom.rect.width == 101
                and top.rect.y == 20
                and bottom.rect.y == top.rect.y + top.rect.height
                and top.rect.height + bottom.rect.height == 81
        _ => Bool.False
    }
    h_ok = match h_slots {
        [left, right] =>
            left.rect.y == 20 and right.rect.y == 20
                and left.rect.height == 81 and right.rect.height == 81
                and left.rect.x == 10
                and right.rect.x == left.rect.x + left.rect.width
                and left.rect.width + right.rect.width == 101
        _ => Bool.False
    }
    v_ok and h_ok
}

# Every preset produces at least one active slot within parent bounds at standard desktop dimensions.
expect {
    parent = { x: 0.U32, y: 0.U32, width: 1440.U32, height: 900.U32 }
    List.all(
        Layout.preset_names,
        |name| match Layout.preset(name) {
            Ok(tree) => {
                slots = Layout.solve(tree, parent)
                has_active = List.any(slots, |s| s.active)
                in_bounds = List.all(
                    slots,
                    |s| s.rect.x + s.rect.width <= parent.width
                        and s.rect.y + s.rect.height <= parent.height,
                )
                !List.is_empty(slots) and has_active and in_bounds
            }
            Err(_) => Bool.False
        },
    )
}
