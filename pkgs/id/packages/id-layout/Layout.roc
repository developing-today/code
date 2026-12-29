## Pure recursive layout engine (`LayoutNode`, 12 presets, deterministic integer
## solver, hit-testing, tagged JSON encode/decode, and XL/LG/MD/SM multi-page
## breakpoint splitting).
##
## Split axis convention (consistent across all presets and `solve`):
## - `Horizontal` (`"h"`): lays children left-to-right along the X axis
##   (dividing `rect.width` into side-by-side columns).
## - `Vertical` (`"v"`): lays children top-to-bottom along the Y axis
##   (dividing `rect.height` into stacked rows).

Rect : {
    x : U32,
    y : U32,
    width : U32,
    height : U32,
}


SplitDir := [Vertical, Horizontal].{
    is_eq : SplitDir, SplitDir -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : SplitDir -> Str
    to_str = |d| match d {
        Vertical => "v"
        Horizontal => "h"
    }

    from_str : Str -> SplitDir
    from_str = |s| if s == "v" or s == "vertical" { Vertical } else { Horizontal }
}

SidePos := [Left, Right, Top, Bottom].{
    is_eq : SidePos, SidePos -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : SidePos -> Str
    to_str = |p| match p {
        Left => "left"
        Right => "right"
        Top => "top"
        Bottom => "bottom"
    }

    from_str : Str -> Try(SidePos, [InvalidSidePos])
    from_str = |s| match s {
        "left" => Ok(Left)
        "right" => Ok(Right)
        "top" => Ok(Top)
        "bottom" => Ok(Bottom)
        _ => Err(InvalidSidePos)
    }
}

TabBarPos := [TabTop, TabBottom].{
    is_eq : TabBarPos, TabBarPos -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : TabBarPos -> Str
    to_str = |p| match p {
        TabTop => "top"
        TabBottom => "bottom"
    }

    from_str : Str -> TabBarPos
    from_str = |s| if s == "bottom" { TabBottom } else { TabTop }
}

Breakpoint := [XL, LG, MD, SM].{
    is_eq : Breakpoint, Breakpoint -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : Breakpoint -> Str
    to_str = |bp| match bp {
        XL => "xl"
        LG => "lg"
        MD => "md"
        SM => "sm"
    }
}

LeafData : {
    slot_id : Str,
    app_id : Str,
    session_id : Str,
    title : Str,
    min_w : U32,
    min_h : U32,
    mode : Layout.EmbedMode,
}

LayoutNode := [
    Leaf(LeafData),
    Split({
        dir : SplitDir,
        weights : List(U16),
        children : List(LayoutNode),
    }),
    Grid({
        cols : List(U16),
        rows : List(U16),
        cells : List(LayoutNode),
    }),
    SidePanel({
        sides : List({
            pos : SidePos,
            weight : U16,
            collapsible : Bool,
            node : LayoutNode,
        }),
        center : LayoutNode,
    }),
    Tabs({
        bar_pos : TabBarPos,
        active_idx : U32,
        tabs : List({
            id : Str,
            label : Str,
            badge : Str,
            node : LayoutNode,
        }),
    }),
]

SideSpec : {
    pos : SidePos,
    weight : U16,
    collapsible : Bool,
    node : LayoutNode,
}

TabSpec : {
    id : Str,
    label : Str,
    badge : Str,
    node : LayoutNode,
}

ResolvedSlot : {
    slot_id : Str,
    app_id : Str,
    session_id : Str,
    title : Str,
    mode : Layout.EmbedMode,
    rect : Rect,
    active : Bool,
}

PageView : {
    id : Str,
    label : Str,
    root : LayoutNode,
}

JsonVal := [
    JNull,
    JBool(Bool),
    JInt(I64),
    JStr(Str),
    JArr(List(JsonVal)),
    JObj(List({ key : Str, value : JsonVal })),
]

Layout := {}.{
    EmbedMode := [Embed, Integrate].{
        is_eq : EmbedMode, EmbedMode -> Bool
        is_eq = |a, b| to_str(a) == to_str(b)

        to_str : EmbedMode -> Str
        to_str = |m| match m {
            Embed => "embed"
            Integrate => "integrate"
        }

        from_str : Str -> EmbedMode
        from_str = |s| if s == "integrate" { Integrate } else { Embed }
    }

    max_depth : U64
    max_depth = 64

    # =========================================================================
    # Constructors
    # =========================================================================

    leaf : Str, Str, Str, Str -> LayoutNode
    leaf = |slot_id, app_id, session_id, title| {
        Leaf({
            slot_id: slot_id,
            app_id: app_id,
            session_id: session_id,
            title: title,
            min_w: 0,
            min_h: 0,
            mode: Embed,
        })
    }

    leaf_full : LeafData -> LayoutNode
    leaf_full = |data| Leaf(data)

    # =========================================================================
    # All 12 Named Presets (plus `id-default-home` alias)
    # =========================================================================

    preset_names : List(Str)
    preset_names = [
        "single",
        "split_v",
        "split_h",
        "quarters",
        "thirds_v",
        "thirds_h",
        "1m3",
        "2m3",
        "side_panel",
        "multi_side_panel",
        "tabbed",
        "id_default_home",
    ]

    ## Resolve any of the 12 built-in presets by name (also accepts `"id-default-home"`).
    preset : Str -> Try(LayoutNode, [UnknownPreset])
    preset = |name| match name {
        "single" => Ok(preset_single)
        "split_v" => Ok(preset_split_v)
        "split_h" => Ok(preset_split_h)
        "quarters" => Ok(preset_quarters)
        "thirds_v" => Ok(preset_thirds_v)
        "thirds_h" => Ok(preset_thirds_h)
        "1m3" => Ok(preset_1m3)
        "2m3" => Ok(preset_2m3)
        "side_panel" => Ok(preset_side_panel)
        "multi_side_panel" => Ok(preset_multi_side_panel)
        "tabbed" => Ok(preset_tabbed)
        "id_default_home" => Ok(preset_id_default_home)
        "id-default-home" => Ok(preset_id_default_home)
        _ => Err(UnknownPreset)
    }

    preset_single : LayoutNode
    preset_single = leaf("main", "", "sess_main", "Main")

    preset_split_v : LayoutNode
    preset_split_v = Split({
        dir: Vertical,
        weights: [50, 50],
        children: [
            leaf("top", "", "sess_top", "Top"),
            leaf("bottom", "", "sess_bottom", "Bottom"),
        ],
    })

    preset_split_h : LayoutNode
    preset_split_h = Split({
        dir: Horizontal,
        weights: [50, 50],
        children: [
            leaf("left", "", "sess_left", "Left"),
            leaf("right", "", "sess_right", "Right"),
        ],
    })

    preset_quarters : LayoutNode
    preset_quarters = Grid({
        cols: [50, 50],
        rows: [50, 50],
        cells: [
            leaf("top_left", "", "sess_tl", "Top Left"),
            leaf("top_right", "", "sess_tr", "Top Right"),
            leaf("bottom_left", "", "sess_bl", "Bottom Left"),
            leaf("bottom_right", "", "sess_br", "Bottom Right"),
        ],
    })

    preset_thirds_v : LayoutNode
    preset_thirds_v = Split({
        dir: Vertical,
        weights: [1, 1, 1],
        children: [
            leaf("top", "", "sess_top", "Top"),
            leaf("middle", "", "sess_middle", "Middle"),
            leaf("bottom", "", "sess_bottom", "Bottom"),
        ],
    })

    preset_thirds_h : LayoutNode
    preset_thirds_h = Split({
        dir: Horizontal,
        weights: [1, 1, 1],
        children: [
            leaf("left", "", "sess_left", "Left"),
            leaf("center", "", "sess_center", "Center"),
            leaf("right", "", "sess_right", "Right"),
        ],
    })

    preset_1m3 : LayoutNode
    preset_1m3 = Split({
        dir: Horizontal,
        weights: [60, 40],
        children: [
            leaf("main", "", "sess_main", "Main"),
            Split({
                dir: Vertical,
                weights: [1, 1, 1],
                children: [
                    leaf("sub_1", "", "sess_sub_1", "Secondary 1"),
                    leaf("sub_2", "", "sess_sub_2", "Secondary 2"),
                    leaf("sub_3", "", "sess_sub_3", "Secondary 3"),
                ],
            }),
        ],
    })

    preset_2m3 : LayoutNode
    preset_2m3 = Split({
        dir: Horizontal,
        weights: [60, 40],
        children: [
            Split({
                dir: Vertical,
                weights: [50, 50],
                children: [
                    leaf("main_1", "", "sess_main_1", "Main 1"),
                    leaf("main_2", "", "sess_main_2", "Main 2"),
                ],
            }),
            Split({
                dir: Vertical,
                weights: [1, 1, 1],
                children: [
                    leaf("sub_1", "", "sess_sub_1", "Secondary 1"),
                    leaf("sub_2", "", "sess_sub_2", "Secondary 2"),
                    leaf("sub_3", "", "sess_sub_3", "Secondary 3"),
                ],
            }),
        ],
    })

    preset_side_panel : LayoutNode
    preset_side_panel = SidePanel({
        sides: [
            { pos: Left, weight: 25, collapsible: Bool.True, node: leaf("sidebar", "", "sess_sidebar", "Sidebar") },
        ],
        center: leaf("main", "", "sess_main", "Main"),
    })

    preset_multi_side_panel : LayoutNode
    preset_multi_side_panel = SidePanel({
        sides: [
            { pos: Left, weight: 20, collapsible: Bool.True, node: leaf("left_panel", "", "sess_left_panel", "Left Panel") },
            { pos: Right, weight: 20, collapsible: Bool.True, node: leaf("right_panel", "", "sess_right_panel", "Right Panel") },
        ],
        center: leaf("main", "", "sess_main", "Main"),
    })

    preset_tabbed : LayoutNode
    preset_tabbed = Tabs({
        bar_pos: TabTop,
        active_idx: 0,
        tabs: [
            { id: "tab_1", label: "Tab 1", badge: "", node: leaf("tab_1", "", "sess_tab_1", "Tab 1") },
            { id: "tab_2", label: "Tab 2", badge: "", node: leaf("tab_2", "", "sess_tab_2", "Tab 2") },
            { id: "tab_3", label: "Tab 3", badge: "", node: leaf("tab_3", "", "sess_tab_3", "Tab 3") },
        ],
    })

    ## Default `id` home view:
    ## - Top: QOTD banner (collapsible)
    ## - Left: Global All-`id` Interactive Stream (collapsible)
    ## - Center: Explorer + Obsidian-style Interactive Graph
    ## - Right: Merged Recent + Recommendations + Live Activity (collapsible)
    ## - Bottom: Apps & Background sessions tab bar
    preset_id_default_home : LayoutNode
    preset_id_default_home = SidePanel({
        sides: [
            { pos: Top, weight: 8, collapsible: Bool.True, node: leaf("qotd", "qotd", "sess_qotd", "QOTD") },
            { pos: Left, weight: 24, collapsible: Bool.True, node: leaf("stream", "stream", "sess_stream", "Stream") },
            { pos: Right, weight: 24, collapsible: Bool.True, node: leaf("discover", "discover", "sess_discover", "Discover") },
            {
                pos: Bottom,
                weight: 10,
                collapsible: Bool.False,
                node: Tabs({
                    bar_pos: TabBottom,
                    active_idx: 0,
                    tabs: [
                        { id: "apps", label: "Apps/BG", badge: "0", node: leaf("apps", "apps-bar", "sess_apps", "Apps/BG") },
                    ],
                }),
            },
        ],
        center: leaf("explore_graph", "graph-explorer", "sess_explore_graph", "Explore+Graph"),
    })

    # =========================================================================
    # Deterministic Integer Layout Solver
    # =========================================================================

    ## Solve a recursive `LayoutNode` into concrete integer rectangles inside `rect`.
    ## Guarantees zero gaps, zero overlaps among active slots, zero overflows,
    ## and safe handling of degenerate 0-weight or 0-dimension inputs.
    solve : LayoutNode, Rect -> List(ResolvedSlot)
    solve = |node, rect| {
        # 2^32 is an exclusive endpoint, not a valid U32 origin.
        width = clip_extent(rect.x, rect.width)
        height = clip_extent(rect.y, rect.height)
        solve_inner(node, { ..rect, width, height }, Bool.True, 0)
    }

    clip_extent : U32, U32 -> U32
    clip_extent = |origin, extent| {
        available = 4294967296.U64 - origin.to_u64()
        if extent.to_u64() > available { available.to_u32_wrap() } else { extent }
    }

    # A saturated cursor can only denote an empty trailing child when the
    # parent has been clipped and the partition preserves its total extent.
    coord_add : U32, U32 -> U32
    coord_add = |origin, offset| {
        remaining = 4294967295.U32 - origin
        if offset > remaining { 4294967295.U32 } else { origin + offset }
    }

    solve_inner : LayoutNode, Rect, Bool, U64 -> List(ResolvedSlot)
    solve_inner = |node, rect, active, depth| {
        if depth >= max_depth {
            []
        } else {
            match node {
                Leaf(data) => [
                    {
                        slot_id: data.slot_id,
                        app_id: data.app_id,
                        session_id: data.session_id,
                        title: data.title,
                        mode: data.mode,
                        rect: rect,
                        active: active,
                    },
                ]
                Split(sp) => {
                    count = List.len(sp.children)
                    if count == 0 {
                        []
                    } else {
                        total_span = match sp.dir {
                            Horizontal => rect.width
                            Vertical => rect.height
                        }
                        spans = partition_span(total_span, sp.weights, count)
                        folded = List.fold_with_index(sp.children, { offset: 0.U32, slots: [] }, |acc, child, idx| {
                            span = List.get(spans, idx) ?? 0.U32
                            child_rect = match sp.dir {
                                Horizontal => { x: coord_add(rect.x, acc.offset), y: rect.y, width: span, height: rect.height }
                                Vertical => { x: rect.x, y: coord_add(rect.y, acc.offset), width: rect.width, height: span }
                            }
                            child_slots = solve_inner(child, child_rect, active, depth + 1)
                            { offset: acc.offset + span, slots: List.concat(acc.slots, child_slots) }
                        })
                        folded.slots
                    }
                }
                Grid(g) => {
                    num_cols = List.len(g.cols)
                    num_rows = List.len(g.rows)
                    if num_cols == 0 or num_rows == 0 or List.is_empty(g.cells) {
                        []
                    } else {
                        col_spans = partition_span(rect.width, g.cols, num_cols)
                        row_spans = partition_span(rect.height, g.rows, num_rows)
                        col_xs = prefix_offsets(col_spans, rect.x)
                        row_ys = prefix_offsets(row_spans, rect.y)
                        List.fold_with_index(g.cells, [], |acc, cell_node, idx| {
                            r = idx / num_cols
                            c = idx % num_cols
                            if r >= num_rows {
                                acc
                            } else {
                                cx = List.get(col_xs, c) ?? rect.x
                                ry = List.get(row_ys, r) ?? rect.y
                                cw = List.get(col_spans, c) ?? 0.U32
                                rh = List.get(row_spans, r) ?? 0.U32
                                cell_rect = { x: cx, y: ry, width: cw, height: rh }
                                List.concat(acc, solve_inner(cell_node, cell_rect, active, depth + 1))
                            }
                        })
                    }
                }
                SidePanel(sp) => solve_side_panel(sp.sides, sp.center, rect, active, depth)
                Tabs(tb) => {
                    count = List.len(tb.tabs)
                    if count == 0 {
                        []
                    } else {
                        active_u64 = U32.to_u64(tb.active_idx) % count
                        bar_h : U32
                        bar_h = if rect.height > 1.U32 { 1.U32 } else { 0.U32 }
                        content_h = rect.height - bar_h
                        content_y = match tb.bar_pos {
                            TabTop => coord_add(rect.y, bar_h)
                            TabBottom => rect.y
                        }
                        content_rect = { x: rect.x, y: content_y, width: rect.width, height: content_h }
                        hidden_rect = { x: rect.x, y: content_y, width: 0.U32, height: 0.U32 }
                        List.fold_with_index(tb.tabs, [], |acc, tab_spec, idx| {
                            is_active = active and idx == active_u64
                            target_rect = if is_active { content_rect } else { hidden_rect }
                            List.concat(acc, solve_inner(tab_spec.node, target_rect, is_active, depth + 1))
                        })
                    }
                }
            }
        }
    }

    solve_side_panel : List(SideSpec), LayoutNode, Rect, Bool, U64 -> List(ResolvedSlot)
    solve_side_panel = |sides, center, rect, active, depth| {
        top_sides = List.keep_if(sides, |s| s.pos == Top)
        bottom_sides = List.keep_if(sides, |s| s.pos == Bottom)
        left_sides = List.keep_if(sides, |s| s.pos == Left)
        right_sides = List.keep_if(sides, |s| s.pos == Right)

        # Vertical allocation: [top_weights..., center_v_weight, bottom_weights...]
        top_w = List.map(top_sides, |s| s.weight)
        bot_w = List.map(bottom_sides, |s| s.weight)
        v_side_sum = sum_u16(top_w) + sum_u16(bot_w)
        center_v_w : U16
        center_v_w = if v_side_sum < 100 { (100 - v_side_sum).to_u16_wrap() } else { 40.U16 }
        v_weights = List.concat(List.append(top_w, center_v_w), bot_w)
        v_spans = partition_span(rect.height, v_weights, List.len(v_weights))

        top_count = List.len(top_sides)
        top_spans = List.take_first(v_spans, top_count)
        mid_h = List.get(v_spans, top_count) ?? 0.U32
        bot_spans = List.drop_first(v_spans, top_count + 1)

        top_done = List.fold_with_index(top_sides, { y: rect.y, slots: [] }, |acc, side, idx| {
            h = List.get(top_spans, idx) ?? 0.U32
            r = { x: rect.x, y: acc.y, width: rect.width, height: h }
            { y: coord_add(acc.y, h), slots: List.concat(acc.slots, solve_inner(side.node, r, active, depth + 1)) }
        })
        mid_y = top_done.y
        bot_y_start = coord_add(mid_y, mid_h)

        # Horizontal allocation inside the middle band: [left_weights..., center_h_weight, right_weights...]
        left_w = List.map(left_sides, |s| s.weight)
        right_w = List.map(right_sides, |s| s.weight)
        h_side_sum = sum_u16(left_w) + sum_u16(right_w)
        center_h_w : U16
        center_h_w = if h_side_sum < 100 { (100 - h_side_sum).to_u16_wrap() } else { 40.U16 }
        h_weights = List.concat(List.append(left_w, center_h_w), right_w)
        h_spans = partition_span(rect.width, h_weights, List.len(h_weights))

        left_count = List.len(left_sides)
        left_spans = List.take_first(h_spans, left_count)
        center_w = List.get(h_spans, left_count) ?? 0.U32
        right_spans = List.drop_first(h_spans, left_count + 1)

        left_done = List.fold_with_index(left_sides, { x: rect.x, slots: [] }, |acc, side, idx| {
            w = List.get(left_spans, idx) ?? 0.U32
            r = { x: acc.x, y: mid_y, width: w, height: mid_h }
            { x: coord_add(acc.x, w), slots: List.concat(acc.slots, solve_inner(side.node, r, active, depth + 1)) }
        })
        center_rect = { x: left_done.x, y: mid_y, width: center_w, height: mid_h }
        center_slots = solve_inner(center, center_rect, active, depth + 1)

        right_done = List.fold_with_index(right_sides, { x: coord_add(left_done.x, center_w), slots: [] }, |acc, side, idx| {
            w = List.get(right_spans, idx) ?? 0.U32
            r = { x: acc.x, y: mid_y, width: w, height: mid_h }
            { x: coord_add(acc.x, w), slots: List.concat(acc.slots, solve_inner(side.node, r, active, depth + 1)) }
        })

        bot_done = List.fold_with_index(bottom_sides, { y: bot_y_start, slots: [] }, |acc, side, idx| {
            h = List.get(bot_spans, idx) ?? 0.U32
            r = { x: rect.x, y: acc.y, width: rect.width, height: h }
            { y: coord_add(acc.y, h), slots: List.concat(acc.slots, solve_inner(side.node, r, active, depth + 1)) }
        })

        List.concat(
            List.concat(top_done.slots, left_done.slots),
            List.concat(center_slots, List.concat(right_done.slots, bot_done.slots)),
        )
    }

    sum_u16 : List(U16) -> U64
    sum_u16 = |xs| List.fold(xs, 0.U64, |acc, w| acc + w.to_u64())

    ## Partition `total` integer units across `count` buckets proportionally to
    ## `weights`. Guarantees `sum(result) == total` with zero gaps and zero
    ## division by zero (all-zero weights fall back to equal shares).
    partition_span : U32, List(U16), U64 -> List(U32)
    partition_span = |total, weights, count| {
        if count == 0 {
            []
        } else if total == 0.U32 {
            List.repeat(0.U32, count)
        } else {
            raw_weights = List.map_with_index(List.repeat(0.U8, count), |_, i| {
                match List.get(weights, i) {
                    Ok(w) => w.to_u64()
                    Err(_) => 1.U64
                }
            })
            raw_sum = List.fold(raw_weights, 0.U64, |acc, w| acc + w)
            eff_weights = if raw_sum == 0.U64 {
                List.repeat(1.U64, count)
            } else {
                raw_weights
            }
            eff_sum = if raw_sum == 0.U64 { count } else { raw_sum }
            total_u64 = total.to_u64()
            bases = List.map(eff_weights, |w| ((total_u64 * w) / eff_sum).to_u32_wrap())
            used = List.fold(bases, 0.U64, |acc, b| acc + b.to_u64())
            rem = total_u64 - used
            distribute_remainder(bases, eff_weights, rem, 0, count, [])
        }
    }

    distribute_remainder : List(U32), List(U64), U64, U64, U64, List(U32) -> List(U32)
    distribute_remainder = |bases, weights, rem, idx, count, acc| {
        if idx >= count {
            acc
        } else {
            base = List.get(bases, idx) ?? 0.U32
            w = List.get(weights, idx) ?? 0.U64
            if rem > 0.U64 and w > 0.U64 {
                distribute_remainder(bases, weights, rem - 1.U64, idx + 1, count, List.append(acc, base + 1.U32))
            } else {
                distribute_remainder(bases, weights, rem, idx + 1, count, List.append(acc, base))
            }
        }
    }

    prefix_offsets : List(U32), U32 -> List(U32)
    prefix_offsets = |spans, origin| {
        folded = List.fold(spans, { cur: origin, out: [] }, |acc, s| {
            { cur: coord_add(acc.cur, s), out: List.append(acc.out, acc.cur) }
        })
        folded.out
    }

    # =========================================================================
    # Hit-Testing & Slot Collection
    # =========================================================================

    ## Return the first active slot containing point `(x, y)`.
    hit_test : List(ResolvedSlot), U32, U32 -> Try(ResolvedSlot, [NotFound])
    hit_test = |slots, x, y| hit_test_loop(slots, x, y, 0, List.len(slots))

    hit_test_loop : List(ResolvedSlot), U32, U32, U64, U64 -> Try(ResolvedSlot, [NotFound])
    hit_test_loop = |slots, x, y, idx, len| {
        if idx >= len {
            Err(NotFound)
        } else {
            match List.get(slots, idx) {
                Ok(slot) => {
                    r = slot.rect
                    hit = slot.active
                        and r.width > 0.U32
                        and r.height > 0.U32
                        and x >= r.x
                        and x - r.x < r.width
                        and y >= r.y
                        and y - r.y < r.height
                    if hit {
                        Ok(slot)
                    } else {
                        hit_test_loop(slots, x, y, idx + 1, len)
                    }
                }
                Err(_) => Err(NotFound)
            }
        }
    }

    ## Look up the first resolved slot matching `slot_id`.
    find_slot : List(ResolvedSlot), Str -> Try(ResolvedSlot, [NotFound])
    find_slot = |slots, slot_id| find_slot_loop(slots, slot_id, 0, List.len(slots))

    ## Look up the first resolved slot matching `session_id`.
    find_slot_by_session : List(ResolvedSlot), Str -> Try(ResolvedSlot, [NotFound])
    find_slot_by_session = |slots, session_id| find_slot_by_session_loop(slots, session_id, 0, List.len(slots))

    find_slot_by_session_loop : List(ResolvedSlot), Str, U64, U64 -> Try(ResolvedSlot, [NotFound])
    find_slot_by_session_loop = |slots, session_id, idx, len| {
        if idx >= len {
            Err(NotFound)
        } else {
            match List.get(slots, idx) {
                Ok(slot) =>
                    if slot.session_id == session_id {
                        Ok(slot)
                    } else {
                        find_slot_by_session_loop(slots, session_id, idx + 1, len)
                    }
                Err(_) => Err(NotFound)
            }
        }
    }

    ## Exact integer area of `rect` in `U64` (never overflows `U64`).
    rect_area : Rect -> U64
    rect_area = |rect| rect.width.to_u64() * rect.height.to_u64()

    ## Half-open point-in-rectangle check without `U32` addition overflow.
    rect_contains_point : Rect, U32, U32 -> Bool
    rect_contains_point = |rect, x, y|
        rect.width > 0.U32
            and rect.height > 0.U32
            and x >= rect.x
            and x - rect.x < rect.width
            and y >= rect.y
            and y - rect.y < rect.height

    ## True when `rect` has zero width or zero height.
    rect_is_empty : Rect -> Bool
    rect_is_empty = |rect| rect.width == 0.U32 or rect.height == 0.U32

    ## True when `inner` lies completely inside `outer` (both non-empty) without `U32` overflow.
    rect_contains_rect : Rect, Rect -> Bool
    rect_contains_rect = |outer, inner| {
        if rect_is_empty(outer) or rect_is_empty(inner) {
            Bool.False
        } else {
            outer_right = outer.x.to_u64() + clip_extent(outer.x, outer.width).to_u64()
            outer_bottom = outer.y.to_u64() + clip_extent(outer.y, outer.height).to_u64()
            inner_right = inner.x.to_u64() + clip_extent(inner.x, inner.width).to_u64()
            inner_bottom = inner.y.to_u64() + clip_extent(inner.y, inner.height).to_u64()
            inner.x >= outer.x
                and inner.y >= outer.y
                and inner_right <= outer_right
                and inner_bottom <= outer_bottom
        }
    }

    ## Shrink `rect` inward on all four sides by `pad`, clamping width/height to zero on collapse.
    rect_inset : Rect, U32 -> Rect
    rect_inset = |rect, pad| {
        two_pad = pad.to_u64() * 2.U64
        w = if rect.width.to_u64() > two_pad { (rect.width.to_u64() - two_pad).to_u32_wrap() } else { 0.U32 }
        h = if rect.height.to_u64() > two_pad { (rect.height.to_u64() - two_pad).to_u32_wrap() } else { 0.U32 }
        dx = if w == 0.U32 { rect.width / 2.U32 } else { pad }
        dy = if h == 0.U32 { rect.height / 2.U32 } else { pad }
        { x: coord_add(rect.x, dx), y: coord_add(rect.y, dy), width: w, height: h }
    }

    ## Smallest bounding rectangle enclosing `first` and `second`, ignoring an empty input.
    rect_union : Rect, Rect -> Rect
    rect_union = |first, second| {
        if rect_is_empty(first) {
            second
        } else if rect_is_empty(second) {
            first
        } else {
            x = if first.x < second.x { first.x } else { second.x }
            y = if first.y < second.y { first.y } else { second.y }
            first_right = first.x.to_u64() + clip_extent(first.x, first.width).to_u64()
            second_right = second.x.to_u64() + clip_extent(second.x, second.width).to_u64()
            first_bottom = first.y.to_u64() + clip_extent(first.y, first.height).to_u64()
            second_bottom = second.y.to_u64() + clip_extent(second.y, second.height).to_u64()
            right = if first_right > second_right { first_right } else { second_right }
            bottom = if first_bottom > second_bottom { first_bottom } else { second_bottom }
            { x, y, width: (right - x.to_u64()).to_u32_wrap(), height: (bottom - y.to_u64()).to_u32_wrap() }
        }
    }

    find_slot_loop : List(ResolvedSlot), Str, U64, U64 -> Try(ResolvedSlot, [NotFound])
    find_slot_loop = |slots, slot_id, idx, len| {
        if idx >= len {
            Err(NotFound)
        } else {
            match List.get(slots, idx) {
                Ok(slot) =>
                    if slot.slot_id == slot_id {
                        Ok(slot)
                    } else {
                        find_slot_loop(slots, slot_id, idx + 1, len)
                    }
                Err(_) => Err(NotFound)
            }
        }
    }

    ## Nonempty half-open intersection within the coordinate ceiling.
    intersect_rect : Rect, Rect -> Try(Rect, [Empty])
    intersect_rect = |first, second| {
        x = if first.x > second.x { first.x } else { second.x }
        y = if first.y > second.y { first.y } else { second.y }
        first_right = first.x.to_u64() + clip_extent(first.x, first.width).to_u64()
        second_right = second.x.to_u64() + clip_extent(second.x, second.width).to_u64()
        first_bottom = first.y.to_u64() + clip_extent(first.y, first.height).to_u64()
        second_bottom = second.y.to_u64() + clip_extent(second.y, second.height).to_u64()
        right = if first_right < second_right { first_right } else { second_right }
        bottom = if first_bottom < second_bottom { first_bottom } else { second_bottom }
        if right <= x.to_u64() or bottom <= y.to_u64() { Err(Empty) }
        else { Ok({ x, y, width: (right - x.to_u64()).to_u32_wrap(), height: (bottom - y.to_u64()).to_u32_wrap() }) }
    }

    ## Clip active slots without changing IDs, metadata, or display order.
    ## Off-viewport, empty, and inactive slots are omitted.
    clip_active_slots : List(ResolvedSlot), Rect -> List(ResolvedSlot)
    clip_active_slots = |slots, viewport| List.fold(slots, [], |clipped, slot| {
        if !slot.active { clipped }
        else { match intersect_rect(slot.rect, viewport) {
            Ok(rect) => List.append(clipped, { ..slot, rect })
            Err(_) => clipped
        } }
    })

    FocusDirection := [Forward, Backward].{}

    focus_eligible : ResolvedSlot -> Bool
    focus_eligible = |slot| slot.active and slot.rect.width > 0 and slot.rect.height > 0

    ## First or last eligible slot for host Home/End-style navigation.
    FocusEndpoint := [First, Last].{}

    focus_endpoint : List(ResolvedSlot), FocusEndpoint -> Try(ResolvedSlot, [NotFound])
    focus_endpoint = |slots, endpoint| match endpoint {
        FocusEndpoint.First => List.fold_until(slots, Err(NotFound), |prior, slot|
            if focus_eligible(slot) { Break(Ok(slot)) } else { Continue(prior) })
        FocusEndpoint.Last => List.fold(slots, Err(NotFound), |prior, slot|
            if focus_eligible(slot) { Ok(slot) } else { prior })
    }

    ## Navigate in resolved slot order, skipping inactive or empty slots.
    ## Missing focus starts at the first eligible slot in either direction.
    focus_step : List(ResolvedSlot), Str, FocusDirection -> Try(ResolvedSlot, [NotFound])
    focus_step = |slots, current_id, direction| {
        eligible = List.keep_if(slots, focus_eligible)
        size = List.len(eligible)
        if size == 0 { Err(NotFound) }
        else {
            indexed = List.map_with_index(eligible, |slot, at| { slot, at })
            selected = List.fold_until(indexed, size, |_, item|
                if item.slot.slot_id == current_id { Break(item.at) } else { Continue(size) })
            next = if selected == size { 0 }
                else { match direction {
                    FocusDirection.Forward => if selected + 1 == size { 0 } else { selected + 1 }
                    FocusDirection.Backward => if selected == 0 { size - 1 } else { selected - 1 }
                } }
            match List.get(eligible, next) {
                Ok(slot) => Ok(slot)
                Err(_) => Err(NotFound)
            }
        }
    }

    ## Return only the active (visible) slots from a solved layout.
    active_slots : List(ResolvedSlot) -> List(ResolvedSlot)
    active_slots = |slots| List.keep_if(slots, |s| s.active)

    ## Return the `slot_id` of every active (visible) slot in resolved order.
    active_slot_ids : List(ResolvedSlot) -> List(Str)
    active_slot_ids = |slots| List.map(active_slots(slots), |s| s.slot_id)

    ## Return all `slot_id` strings in deterministic pre-order traversal.
    slot_ids : LayoutNode -> List(Str)
    slot_ids = |node| List.map(collect_slots(node), |s| s.slot_id)

    ## Sum active slot areas, saturating if combined layouts exceed U64.
    total_active_area : List(ResolvedSlot) -> U64
    total_active_area = |slots| match total_active_area_checked(slots) {
        Ok(total) => total
        Err(Overflow) => 18446744073709551615
    }

    ## Return an explicit error when the exact area sum does not fit U64.
    ## This is a sum of slots, not a geometric union.
    total_active_area_checked : List(ResolvedSlot) -> Try(U64, [Overflow])
    total_active_area_checked = |slots| List.fold_until(slots, Ok(0.U64), |prior, slot| match prior {
        Err(reason) => Break(Err(reason))
        Ok(sum) => if !slot.active { Continue(Ok(sum)) }
            else {
                area = slot.rect.width.to_u64() * slot.rect.height.to_u64()
                if area > 18446744073709551615 - sum { Break(Err(Overflow)) }
                else { Continue(Ok(sum + area)) }
            }
    })

    ## Collect every `LeafData` in deterministic pre-order traversal (including
    ## inactive tabs) so `SessionPool` can preserve all live sessions.
    collect_slots : LayoutNode -> List(LeafData)
    collect_slots = |node| collect_slots_inner(node, 0)

    collect_slots_inner : LayoutNode, U64 -> List(LeafData)
    collect_slots_inner = |node, depth| {
        if depth >= max_depth {
            []
        } else {
            match node {
                Leaf(data) => [data]
                Split(sp) => List.fold(sp.children, [], |acc, c| List.concat(acc, collect_slots_inner(c, depth + 1)))
                Grid(g) => List.fold(g.cells, [], |acc, c| List.concat(acc, collect_slots_inner(c, depth + 1)))
                SidePanel(sp) => {
                    side_slots = List.fold(sp.sides, [], |acc, s| List.concat(acc, collect_slots_inner(s.node, depth + 1)))
                    List.concat(side_slots, collect_slots_inner(sp.center, depth + 1))
                }
                Tabs(tb) => List.fold(tb.tabs, [], |acc, t| List.concat(acc, collect_slots_inner(t.node, depth + 1)))
            }
        }
    }

    # =========================================================================
    # Responsive XL / LG / MD / SM Multi-Page Breakpoint Splitter
    # =========================================================================

    ## Classify pixel viewport width into `XL`/`LG`/`MD`/`SM` (`1280/1024/640`).
    breakpoint_px : U32 -> Breakpoint
    breakpoint_px = |width_px| {
        if width_px >= 1280.U32 {
            XL
        } else if width_px >= 1024.U32 {
            LG
        } else if width_px >= 640.U32 {
            MD
        } else {
            SM
        }
    }

    ## Classify terminal column width into `XL`/`LG`/`MD`/`SM` (`120/90/60`).
    breakpoint_cols : U32 -> Breakpoint
    breakpoint_cols = |cols| {
        if cols >= 120.U32 {
            XL
        } else if cols >= 90.U32 {
            LG
        } else if cols >= 60.U32 {
            MD
        } else {
            SM
        }
    }

    ## Split a `LayoutNode` into 1 or more switchable pages for `bp`, preserving
    ## every `slot_id` and `session_id` verbatim across breakpoint transitions.
    split_for_breakpoint : LayoutNode, Breakpoint -> List(PageView)
    split_for_breakpoint = |node, bp| match bp {
        XL => [{ id: "workspace", label: "Workspace", root: node }]
        LG => split_lg(node)
        MD => split_md(node)
        SM => split_sm(node)
    }

    split_lg : LayoutNode -> List(PageView)
    split_lg = |node| match node {
        SidePanel(sp) => {
            right_collapsible = List.keep_if(sp.sides, |s| s.pos == Right and s.collapsible)
            if List.is_empty(right_collapsible) {
                [{ id: "workspace", label: "Workspace", root: node }]
            } else {
                kept = List.keep_if(sp.sides, |s| !(s.pos == Right and s.collapsible))
                primary = SidePanel({ sides: kept, center: sp.center })
                drawer_pages = List.map(right_collapsible, |s| page_from_node(s.node, "drawer", "Drawer"))
                List.concat([{ id: "workspace", label: "Workspace", root: primary }], drawer_pages)
            }
        }
        _ => [{ id: "workspace", label: "Workspace", root: node }]
    }

    split_md : LayoutNode -> List(PageView)
    split_md = |node| match node {
        SidePanel(sp) => {
            top_bottom = List.keep_if(sp.sides, |s| s.pos == Top or s.pos == Bottom)
            left_right = List.keep_if(sp.sides, |s| s.pos == Left or s.pos == Right)
            main_root : LayoutNode
            main_root = if List.is_empty(top_bottom) {
                sp.center
            } else {
                SidePanel({ sides: top_bottom, center: sp.center })
            }
            main_page = page_from_node(sp.center, "workspace", "Workspace")
            side_pages = List.map(left_right, |s| page_from_node(s.node, "panel", "Panel"))
            List.concat([{ id: main_page.id, label: main_page.label, root: main_root }], side_pages)
        }
        Grid(g) => {
            leaves = collect_slots(Grid(g))
            if List.len(leaves) <= 2 {
                [{ id: "workspace", label: "Workspace", root: node }]
            } else {
                half = List.len(leaves) / 2
                first_half = List.take_first(leaves, half)
                second_half = List.drop_first(leaves, half)
                [
                    { id: "page_1", label: "Page 1", root: Split({ dir: Vertical, weights: List.repeat(1.U16, List.len(first_half)), children: List.map(first_half, |lf| Leaf(lf)) }) },
                    { id: "page_2", label: "Page 2", root: Split({ dir: Vertical, weights: List.repeat(1.U16, List.len(second_half)), children: List.map(second_half, |lf| Leaf(lf)) }) },
                ]
            }
        }
        _ => [{ id: "workspace", label: "Workspace", root: node }]
    }

    split_sm : LayoutNode -> List(PageView)
    split_sm = |node| match node {
        SidePanel(sp) => {
            # Priority order: center first (explore_graph), then Left (stream),
            # Right (discover), Bottom (apps), Top (qotd) — matches `id_default_home`
            # 5-page mobile breakdown while preserving every `slot_id` and `session_id`.
            center_page = page_from_node(sp.center, "center", "Main")
            left_pages = List.map(List.keep_if(sp.sides, |s| s.pos == Left), |s| page_from_node(s.node, "left", "Left"))
            right_pages = List.map(List.keep_if(sp.sides, |s| s.pos == Right), |s| page_from_node(s.node, "right", "Right"))
            bottom_pages = List.map(List.keep_if(sp.sides, |s| s.pos == Bottom), |s| page_from_node(s.node, "bottom", "Apps/BG"))
            top_pages = List.map(List.keep_if(sp.sides, |s| s.pos == Top), |s| page_from_node(s.node, "top", "Top"))
            List.concat(
                List.concat([center_page], left_pages),
                List.concat(right_pages, List.concat(bottom_pages, top_pages)),
            )
        }
        _ => {
            leaves = collect_slots(node)
            if List.is_empty(leaves) {
                [{ id: "workspace", label: "Workspace", root: node }]
            } else {
                List.map(leaves, |lf| {
                    lbl = if lf.title == "" { lf.slot_id } else { lf.title }
                    { id: lf.slot_id, label: lbl, root: Leaf(lf) }
                })
            }
        }
    }

    page_from_node : LayoutNode, Str, Str -> PageView
    page_from_node = |node, fallback_id, fallback_label| {
        match List.first(collect_slots(node)) {
            Ok(lf) => {
                pid = if lf.slot_id == "" { fallback_id } else { lf.slot_id }
                plbl = if lf.title == "" { fallback_label } else { lf.title }
                { id: pid, label: plbl, root: node }
            }
            Err(_) => { id: fallback_id, label: fallback_label, root: node }
        }
    }

    # =========================================================================
    # Tagged JSON Encode & Decode (Self-Contained, Wasm32-Safe)
    # =========================================================================

    encode : LayoutNode -> Str
    encode = |node| encode_inner(node, 0)

    encode_inner : LayoutNode, U64 -> Str
    encode_inner = |node, depth| {
        if depth >= max_depth {
            "{\"kind\":\"leaf\",\"slot_id\":\"\",\"app_id\":\"\",\"session_id\":\"\",\"title\":\"\",\"min_w\":0,\"min_h\":0,\"mode\":\"embed\"}"
        } else {
            match node {
                Leaf(d) => {
                    parts = [
                        "\"kind\":\"leaf\"",
                        "\"slot_id\":${json_quote(d.slot_id)}",
                        "\"app_id\":${json_quote(d.app_id)}",
                        "\"session_id\":${json_quote(d.session_id)}",
                        "\"title\":${json_quote(d.title)}",
                        "\"min_w\":${U32.to_str(d.min_w)}",
                        "\"min_h\":${U32.to_str(d.min_h)}",
                        "\"mode\":${json_quote(EmbedMode.to_str(d.mode))}",
                    ]
                    "{${Str.join_with(parts, ",")}}"
                }
                Split(sp) => {
                    w_str = Str.join_with(List.map(sp.weights, U16.to_str), ",")
                    c_str = Str.join_with(List.map(sp.children, |c| encode_inner(c, depth + 1)), ",")
                    "{\"kind\":\"split\",\"dir\":${json_quote(SplitDir.to_str(sp.dir))},\"weights\":[${w_str}],\"children\":[${c_str}]}"
                }
                Grid(g) => {
                    cols_str = Str.join_with(List.map(g.cols, U16.to_str), ",")
                    rows_str = Str.join_with(List.map(g.rows, U16.to_str), ",")
                    cells_str = Str.join_with(List.map(g.cells, |c| encode_inner(c, depth + 1)), ",")
                    "{\"kind\":\"grid\",\"cols\":[${cols_str}],\"rows\":[${rows_str}],\"cells\":[${cells_str}]}"
                }
                SidePanel(sp) => {
                    sides_str = Str.join_with(List.map(sp.sides, |s| {
                        coll = if s.collapsible { "true" } else { "false" }
                        "{\"pos\":${json_quote(SidePos.to_str(s.pos))},\"weight\":${U16.to_str(s.weight)},\"collapsible\":${coll},\"node\":${encode_inner(s.node, depth + 1)}}"
                    }), ",")
                    "{\"kind\":\"side_panel\",\"sides\":[${sides_str}],\"center\":${encode_inner(sp.center, depth + 1)}}"
                }
                Tabs(tb) => {
                    tabs_str = Str.join_with(List.map(tb.tabs, |t| {
                        "{\"id\":${json_quote(t.id)},\"label\":${json_quote(t.label)},\"badge\":${json_quote(t.badge)},\"node\":${encode_inner(t.node, depth + 1)}}"
                    }), ",")
                    "{\"kind\":\"tabs\",\"bar_pos\":${json_quote(TabBarPos.to_str(tb.bar_pos))},\"active_idx\":${U32.to_str(tb.active_idx)},\"tabs\":[${tabs_str}]}"
                }
            }
        }
    }

    decode : Str -> Try(LayoutNode, [InvalidJson])
    decode = |text| {
        bytes = Str.to_utf8(text)
        len = List.len(bytes)
        start = skip_ws(bytes, 0, len)
        match parse_jval(bytes, start, len, 0) {
            Err(_) => Err(InvalidJson)
            Ok(parsed) => {
                tail = skip_ws(bytes, parsed.next, len)
                if tail != len {
                    Err(InvalidJson)
                } else {
                    jval_to_node(parsed.val, 0)
                }
            }
        }
    }

    jval_to_node : JsonVal, U64 -> Try(LayoutNode, [InvalidJson])
    jval_to_node = |jv, depth| {
        if depth >= max_depth {
            Err(InvalidJson)
        } else {
            match jv {
                JObj(fields) => {
                    kind = obj_str(fields, "kind")?
                    match kind {
                        "leaf" => {
                            slot_id = obj_str(fields, "slot_id")?
                            app_id = obj_str_or(fields, "app_id", "")
                            session_id = obj_str_or(fields, "session_id", "")
                            title = obj_str_or(fields, "title", "")
                            min_w = obj_u32_or(fields, "min_w", 0.U32)?
                            min_h = obj_u32_or(fields, "min_h", 0.U32)?
                            mode_str = obj_str_or(fields, "mode", "embed")
                            Ok(Leaf({
                                slot_id: slot_id,
                                app_id: app_id,
                                session_id: session_id,
                                title: title,
                                min_w: min_w,
                                min_h: min_h,
                                mode: EmbedMode.from_str(mode_str),
                            }))
                        }
                        "split" => {
                            dir_str = obj_str(fields, "dir")?
                            weights = obj_u16_list(fields, "weights")?
                            child_vals = obj_arr(fields, "children")?
                            children = decode_node_list(child_vals, 0, List.len(child_vals), [], depth + 1)?
                            Ok(Split({
                                dir: SplitDir.from_str(dir_str),
                                weights: weights,
                                children: children,
                            }))
                        }
                        "grid" => {
                            cols = obj_u16_list(fields, "cols")?
                            rows = obj_u16_list(fields, "rows")?
                            cell_vals = obj_arr(fields, "cells")?
                            cells = decode_node_list(cell_vals, 0, List.len(cell_vals), [], depth + 1)?
                            Ok(Grid({ cols: cols, rows: rows, cells: cells }))
                        }
                        "side_panel" => {
                            side_vals = obj_arr(fields, "sides")?
                            sides = decode_side_list(side_vals, 0, List.len(side_vals), [], depth + 1)?
                            center_val = obj_get(fields, "center")?
                            center = jval_to_node(center_val, depth + 1)?
                            Ok(SidePanel({ sides: sides, center: center }))
                        }
                        "tabs" => {
                            bar_pos_str = obj_str_or(fields, "bar_pos", "top")
                            active_idx = obj_u32_or(fields, "active_idx", 0.U32)?
                            tab_vals = obj_arr(fields, "tabs")?
                            tabs = decode_tab_list(tab_vals, 0, List.len(tab_vals), [], depth + 1)?
                            Ok(Tabs({
                                bar_pos: TabBarPos.from_str(bar_pos_str),
                                active_idx: active_idx,
                                tabs: tabs,
                            }))
                        }
                        _ => Err(InvalidJson)
                    }
                }
                _ => Err(InvalidJson)
            }
        }
    }

    decode_node_list : List(JsonVal), U64, U64, List(LayoutNode), U64 -> Try(List(LayoutNode), [InvalidJson])
    decode_node_list = |vals, idx, len, acc, depth| {
        if idx >= len {
            Ok(acc)
        } else {
            v = match List.get(vals, idx) {
                Ok(x) => x
                Err(_) => JNull
            }
            node = jval_to_node(v, depth)?
            decode_node_list(vals, idx + 1, len, List.append(acc, node), depth)
        }
    }

    decode_side_list : List(JsonVal), U64, U64, List(SideSpec), U64 -> Try(List(SideSpec), [InvalidJson])
    decode_side_list = |vals, idx, len, acc, depth| {
        if idx >= len {
            Ok(acc)
        } else {
            v = match List.get(vals, idx) {
                Ok(x) => x
                Err(_) => JNull
            }
            match v {
                JObj(fields) => {
                    pos_s = obj_str(fields, "pos")?
                    pos = match SidePos.from_str(pos_s) {
                        Ok(p) => p
                        Err(_) => return Err(InvalidJson)
                    }
                    weight = obj_u16_or(fields, "weight", 20.U16)?
                    collapsible = obj_bool_or(fields, "collapsible", Bool.False)
                    nv = obj_get(fields, "node")?
                    node = jval_to_node(nv, depth)?
                    spec = { pos: pos, weight: weight, collapsible: collapsible, node: node }
                    decode_side_list(vals, idx + 1, len, List.append(acc, spec), depth)
                }
                _ => Err(InvalidJson)
            }
        }
    }

    decode_tab_list : List(JsonVal), U64, U64, List(TabSpec), U64 -> Try(List(TabSpec), [InvalidJson])
    decode_tab_list = |vals, idx, len, acc, depth| {
        if idx >= len {
            Ok(acc)
        } else {
            v = match List.get(vals, idx) {
                Ok(x) => x
                Err(_) => JNull
            }
            match v {
                JObj(fields) => {
                    id = obj_str(fields, "id")?
                    label = obj_str_or(fields, "label", id)
                    badge = obj_str_or(fields, "badge", "")
                    nv = obj_get(fields, "node")?
                    node = jval_to_node(nv, depth)?
                    spec = { id: id, label: label, badge: badge, node: node }
                    decode_tab_list(vals, idx + 1, len, List.append(acc, spec), depth)
                }
                _ => Err(InvalidJson)
            }
        }
    }

    # --- Minimal JSON AST helpers ---

    obj_get : List({ key : Str, value : JsonVal }), Str -> Try(JsonVal, [InvalidJson])
    obj_get = |fields, wanted| obj_get_loop(fields, wanted, 0, List.len(fields))

    obj_get_loop : List({ key : Str, value : JsonVal }), Str, U64, U64 -> Try(JsonVal, [InvalidJson])
    obj_get_loop = |fields, wanted, idx, len| {
        if idx >= len {
            Err(InvalidJson)
        } else {
            match List.get(fields, idx) {
                Ok(entry) => if entry.key == wanted { Ok(entry.value) } else { obj_get_loop(fields, wanted, idx + 1, len) }
                Err(_) => Err(InvalidJson)
            }
        }
    }

    obj_str : List({ key : Str, value : JsonVal }), Str -> Try(Str, [InvalidJson])
    obj_str = |fields, key| match obj_get(fields, key)? {
        JStr(s) => Ok(s)
        _ => Err(InvalidJson)
    }

    obj_str_or : List({ key : Str, value : JsonVal }), Str, Str -> Str
    obj_str_or = |fields, key, fallback| match obj_get(fields, key) {
        Ok(JStr(s)) => s
        _ => fallback
    }

    obj_bool_or : List({ key : Str, value : JsonVal }), Str, Bool -> Bool
    obj_bool_or = |fields, key, fallback| match obj_get(fields, key) {
        Ok(JBool(b)) => b
        _ => fallback
    }

    obj_u32_or : List({ key : Str, value : JsonVal }), Str, U32 -> Try(U32, [InvalidJson])
    obj_u32_or = |fields, key, fallback| match obj_get(fields, key) {
        Err(_) => Ok(fallback)
        Ok(JInt(n)) =>
            if n < 0 or n > 4294967295 {
                Err(InvalidJson)
            } else {
                Ok(n.to_u64_wrap().to_u32_wrap())
            }
        Ok(_) => Err(InvalidJson)
    }

    obj_u16_or : List({ key : Str, value : JsonVal }), Str, U16 -> Try(U16, [InvalidJson])
    obj_u16_or = |fields, key, fallback| match obj_get(fields, key) {
        Err(_) => Ok(fallback)
        Ok(JInt(n)) =>
            if n < 0 or n > 65535 {
                Err(InvalidJson)
            } else {
                Ok(n.to_u64_wrap().to_u16_wrap())
            }
        Ok(_) => Err(InvalidJson)
    }

    obj_arr : List({ key : Str, value : JsonVal }), Str -> Try(List(JsonVal), [InvalidJson])
    obj_arr = |fields, key| match obj_get(fields, key)? {
        JArr(xs) => Ok(xs)
        _ => Err(InvalidJson)
    }

    obj_u16_list : List({ key : Str, value : JsonVal }), Str -> Try(List(U16), [InvalidJson])
    obj_u16_list = |fields, key| {
        vals = obj_arr(fields, key)?
        decode_u16_list(vals, 0, List.len(vals), [])
    }

    decode_u16_list : List(JsonVal), U64, U64, List(U16) -> Try(List(U16), [InvalidJson])
    decode_u16_list = |vals, idx, len, acc| {
        if idx >= len {
            Ok(acc)
        } else {
            match List.get(vals, idx) {
                Ok(JInt(n)) =>
                    if n < 0 or n > 65535 {
                        Err(InvalidJson)
                    } else {
                        decode_u16_list(vals, idx + 1, len, List.append(acc, n.to_u64_wrap().to_u16_wrap()))
                    }
                _ => Err(InvalidJson)
            }
        }
    }

    # --- Minimal JSON parser (bytes-only, wasm32-safe) ---

    parse_jval : List(U8), U64, U64, U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jval = |bytes, at, len, depth| {
        if depth >= max_depth or at >= len {
            Err(InvalidJson)
        } else {
            b = byte_at(bytes, at)
            if b == 110 {
                match_lit(bytes, at, len, [110, 117, 108, 108], JNull)
            } else if b == 116 {
                match_lit(bytes, at, len, [116, 114, 117, 101], JBool(Bool.True))
            } else if b == 102 {
                match_lit(bytes, at, len, [102, 97, 108, 115, 101], JBool(Bool.False))
            } else if b == 34 {
                parsed = parse_jstr(bytes, at + 1, len, [])?
                Ok({ val: JStr(parsed.text), next: parsed.next })
            } else if b == 91 {
                parse_jarr(bytes, skip_ws(bytes, at + 1, len), len, depth + 1)
            } else if b == 123 {
                parse_jobj(bytes, skip_ws(bytes, at + 1, len), len, depth + 1)
            } else if b == 45 or (b >= 48 and b <= 57) {
                parse_jint(bytes, at, len)
            } else {
                Err(InvalidJson)
            }
        }
    }

    match_lit : List(U8), U64, U64, List(U8), JsonVal -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    match_lit = |bytes, at, len, expected, val| {
        elen = List.len(expected)
        if at + elen > len {
            Err(InvalidJson)
        } else if bytes_match(bytes, at, expected, 0, elen) {
            Ok({ val: val, next: at + elen })
        } else {
            Err(InvalidJson)
        }
    }

    bytes_match : List(U8), U64, List(U8), U64, U64 -> Bool
    bytes_match = |bytes, at, expected, i, elen| {
        if i >= elen {
            Bool.True
        } else if byte_at(bytes, at + i) == byte_at(expected, i) {
            bytes_match(bytes, at, expected, i + 1, elen)
        } else {
            Bool.False
        }
    }

    parse_jstr : List(U8), U64, U64, List(U8) -> Try({ text : Str, next : U64 }, [InvalidJson])
    parse_jstr = |bytes, at, len, acc| {
        if at >= len {
            Err(InvalidJson)
        } else {
            b = byte_at(bytes, at)
            if b == 34 {
                match Str.from_utf8(acc) {
                    Ok(text) => Ok({ text: text, next: at + 1 })
                    Err(_) => Err(InvalidJson)
                }
            } else if b == 92 {
                if at + 1 >= len {
                    Err(InvalidJson)
                } else {
                    esc = byte_at(bytes, at + 1)
                    if esc == 34 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 34))
                    } else if esc == 92 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 92))
                    } else if esc == 47 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 47))
                    } else if esc == 98 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 8))
                    } else if esc == 102 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 12))
                    } else if esc == 110 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 10))
                    } else if esc == 114 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 13))
                    } else if esc == 116 {
                        parse_jstr(bytes, at + 2, len, List.append(acc, 9))
                    } else if esc == 117 and at + 5 < len {
                        code = parse_hex4(bytes, at + 2)?
                        if code >= 55296 and code <= 56319 {
                            # High UTF-16 surrogate (0xD800..=0xDBFF) must be paired with \uDC00..\uDFFF
                            if at + 11 < len and byte_at(bytes, at + 6) == 92 and byte_at(bytes, at + 7) == 117 {
                                low = parse_hex4(bytes, at + 8)?
                                if low >= 56320 and low <= 57343 {
                                    cp = 65536 + (code - 55296) * 1024 + (low - 56320)
                                    parse_jstr(bytes, at + 12, len, List.concat(acc, encode_utf8_cp(cp)))
                                } else {
                                    Err(InvalidJson)
                                }
                            } else {
                                Err(InvalidJson)
                            }
                        } else if code >= 56320 and code <= 57343 {
                            # Unpaired low UTF-16 surrogate (0xDC00..=0xDFFF)
                            Err(InvalidJson)
                        } else {
                            parse_jstr(bytes, at + 6, len, List.concat(acc, encode_utf8_cp(code)))
                        }
                    } else {
                        Err(InvalidJson)
                    }
                }
            } else if b < 32 {
                Err(InvalidJson)
            } else {
                parse_jstr(bytes, at + 1, len, List.append(acc, b))
            }
        }
    }

    parse_hex4 : List(U8), U64 -> Try(U64, [InvalidJson])
    parse_hex4 = |bytes, at| {
        d0 = hex_val(byte_at(bytes, at))?
        d1 = hex_val(byte_at(bytes, at + 1))?
        d2 = hex_val(byte_at(bytes, at + 2))?
        d3 = hex_val(byte_at(bytes, at + 3))?
        Ok(d0 * 4096 + d1 * 256 + d2 * 16 + d3)
    }

    hex_val : U8 -> Try(U64, [InvalidJson])
    hex_val = |b| {
        if b >= 48 and b <= 57 {
            Ok((b - 48).to_u64())
        } else if b >= 65 and b <= 70 {
            Ok((b - 55).to_u64())
        } else if b >= 97 and b <= 102 {
            Ok((b - 87).to_u64())
        } else {
            Err(InvalidJson)
        }
    }

    encode_utf8_cp : U64 -> List(U8)
    encode_utf8_cp = |cp| {
        if cp < 128 {
            [cp.to_u8_wrap()]
        } else if cp < 2048 {
            [(192 + (cp / 64)).to_u8_wrap(), (128 + (cp % 64)).to_u8_wrap()]
        } else if cp < 65536 {
            [
                (224 + (cp / 4096)).to_u8_wrap(),
                (128 + ((cp / 64) % 64)).to_u8_wrap(),
                (128 + (cp % 64)).to_u8_wrap(),
            ]
        } else {
            [
                (240 + (cp / 262144)).to_u8_wrap(),
                (128 + ((cp / 4096) % 64)).to_u8_wrap(),
                (128 + ((cp / 64) % 64)).to_u8_wrap(),
                (128 + (cp % 64)).to_u8_wrap(),
            ]
        }
    }

    parse_jint : List(U8), U64, U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jint = |bytes, at, len| {
        neg = byte_at(bytes, at) == 45
        start = if neg { at + 1 } else { at }
        if start >= len {
            Err(InvalidJson)
        } else {
            first = byte_at(bytes, start)
            if first < 48 or first > 57 {
                Err(InvalidJson)
            } else if first == 48 and start + 1 < len and byte_at(bytes, start + 1) >= 48 and byte_at(bytes, start + 1) <= 57 {
                # RFC 8259 forbids leading zeros like 01 or -01
                Err(InvalidJson)
            } else {
                res = parse_digits(bytes, start, len, 0.U64, neg)?
                val = if neg {
                    if res.acc == 9223372036854775808.U64 {
                        (-9223372036854775807.I64) - 1.I64
                    } else {
                        0.I64 - res.acc.to_i64_wrap()
                    }
                } else {
                    res.acc.to_i64_wrap()
                }
                Ok({ val: JInt(val), next: res.next })
            }
        }
    }

    parse_digits : List(U8), U64, U64, U64, Bool -> Try({ acc : U64, next : U64 }, [InvalidJson])
    parse_digits = |bytes, at, len, acc, neg| {
        if at >= len {
            Ok({ acc: acc, next: at })
        } else {
            b = byte_at(bytes, at)
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                max_div10 = 922337203685477580.U64
                max_rem = if neg { 8.U64 } else { 7.U64 }
                if acc > max_div10 or (acc == max_div10 and digit > max_rem) {
                    Err(InvalidJson)
                } else {
                    parse_digits(bytes, at + 1, len, acc * 10.U64 + digit, neg)
                }
            } else {
                Ok({ acc: acc, next: at })
            }
        }
    }

    parse_jarr : List(U8), U64, U64, U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jarr = |bytes, at, len, depth| {
        if at >= len {
            Err(InvalidJson)
        } else if byte_at(bytes, at) == 93 {
            Ok({ val: JArr([]), next: at + 1 })
        } else {
            parse_jarr_elems(bytes, at, len, [], depth)
        }
    }

    parse_jarr_elems : List(U8), U64, U64, List(JsonVal), U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jarr_elems = |bytes, at, len, acc, depth| {
        if at >= len {
            Err(InvalidJson)
        } else {
            elem = parse_jval(bytes, at, len, depth)?
            next_acc = List.append(acc, elem.val)
            after = skip_ws(bytes, elem.next, len)
            if after >= len {
                Err(InvalidJson)
            } else if byte_at(bytes, after) == 44 {
                parse_jarr_elems(bytes, skip_ws(bytes, after + 1, len), len, next_acc, depth)
            } else if byte_at(bytes, after) == 93 {
                Ok({ val: JArr(next_acc), next: after + 1 })
            } else {
                Err(InvalidJson)
            }
        }
    }

    parse_jobj : List(U8), U64, U64, U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jobj = |bytes, at, len, depth| {
        if at >= len {
            Err(InvalidJson)
        } else if byte_at(bytes, at) == 125 {
            Ok({ val: JObj([]), next: at + 1 })
        } else {
            parse_jobj_fields(bytes, at, len, [], depth)
        }
    }

    parse_jobj_fields : List(U8), U64, U64, List({ key : Str, value : JsonVal }), U64 -> Try({ val : JsonVal, next : U64 }, [InvalidJson])
    parse_jobj_fields = |bytes, at, len, acc, depth| {
        if at >= len or byte_at(bytes, at) != 34 {
            Err(InvalidJson)
        } else {
            key_res = parse_jstr(bytes, at + 1, len, [])?
            colon_at = skip_ws(bytes, key_res.next, len)
            if colon_at >= len or byte_at(bytes, colon_at) != 58 {
                Err(InvalidJson)
            } else {
                val_res = parse_jval(bytes, skip_ws(bytes, colon_at + 1, len), len, depth)?
                next_acc = List.append(acc, { key: key_res.text, value: val_res.val })
                after = skip_ws(bytes, val_res.next, len)
                if after >= len {
                    Err(InvalidJson)
                } else if byte_at(bytes, after) == 44 {
                    parse_jobj_fields(bytes, skip_ws(bytes, after + 1, len), len, next_acc, depth)
                } else if byte_at(bytes, after) == 125 {
                    Ok({ val: JObj(next_acc), next: after + 1 })
                } else {
                    Err(InvalidJson)
                }
            }
        }
    }

    skip_ws : List(U8), U64, U64 -> U64
    skip_ws = |bytes, at, len| {
        if at >= len {
            len
        } else {
            b = byte_at(bytes, at)
            if b == 32 or b == 9 or b == 10 or b == 13 {
                skip_ws(bytes, at + 1, len)
            } else {
                at
            }
        }
    }

    json_quote : Str -> Str
    json_quote = |text| {
        bytes = Str.to_utf8(text)
        escaped = List.fold(bytes, [34.U8], |out, b| {
            if b == 34 {
                List.append(List.append(out, 92.U8), 34.U8)
            } else if b == 92 {
                List.append(List.append(out, 92.U8), 92.U8)
            } else if b == 8 {
                List.append(List.append(out, 92.U8), 98.U8)
            } else if b == 9 {
                List.append(List.append(out, 92.U8), 116.U8)
            } else if b == 10 {
                List.append(List.append(out, 92.U8), 110.U8)
            } else if b == 12 {
                List.append(List.append(out, 92.U8), 102.U8)
            } else if b == 13 {
                List.append(List.append(out, 92.U8), 114.U8)
            } else if b < 32 {
                List.concat(out, [92.U8, 117.U8, 48.U8, 48.U8, hex_nibble(b / 16), hex_nibble(b % 16)])
            } else {
                List.append(out, b)
            }
        })
        bytes_to_str(List.append(escaped, 34.U8))
    }

    hex_nibble : U8 -> U8
    hex_nibble = |n| if n < 10 { 48.U8 + n } else { 87.U8 + n }

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

    bytes_to_str : List(U8) -> Str
    bytes_to_str = |bytes| match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

# --- Inline expect tests ---

# All 12 presets + id-default-home alias resolve cleanly
expect List.len(Layout.preset_names) == 12
expect List.fold(Layout.preset_names, Bool.True, |ok, name| ok and match Layout.preset(name) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
})
expect match Layout.preset("id-default-home") {
    Ok(node) => Layout.encode(node) == Layout.encode(Layout.preset_id_default_home)
    Err(_) => Bool.False
}
expect match Layout.preset("nonexistent") {
    Err(UnknownPreset) => Bool.True
    Ok(_) => Bool.False
}

# Deterministic integer solver: zero gaps, zero overflows on uneven dimensions (101x37)
expect {
    slots = Layout.solve(Layout.preset_thirds_h, { x: 0.U32, y: 0.U32, width: 101.U32, height: 37.U32 })
    total_w = List.fold(slots, 0.U32, |acc, s| acc + s.rect.width)
    s0 = List.get(slots, 0)
    s1 = List.get(slots, 1)
    s2 = List.get(slots, 2)
    match (s0, s1, s2) {
        (Ok(a), Ok(b), Ok(c)) =>
            total_w == 101.U32
            and a.rect.x == 0.U32
            and a.rect.width == 34.U32
            and b.rect.x == 34.U32
            and b.rect.width == 34.U32
            and c.rect.x == 68.U32
            and c.rect.width == 33.U32
            and a.rect.height == 37.U32
        _ => Bool.False
    }
}

# Grid 2x2 quarters tiles 100x50 completely with exact area sum = 5000
expect {
    slots = Layout.solve(Layout.preset_quarters, { x: 10.U32, y: 20.U32, width: 100.U32, height: 50.U32 })
    area = List.fold(slots, 0.U64, |acc, s| acc + s.rect.width.to_u64() * s.rect.height.to_u64())
    List.len(slots) == 4 and area == 5000.U64
}

# Degenerate zero weights and zero dimensions never divide by zero or panic
expect {
    zero_w = Split({ dir: Horizontal, weights: [0.U16, 0.U16], children: [Layout.leaf("a", "", "", "A"), Layout.leaf("b", "", "", "B")] })
    s1 = Layout.solve(zero_w, { x: 0.U32, y: 0.U32, width: 10.U32, height: 5.U32 })
    s2 = Layout.solve(zero_w, { x: 0.U32, y: 0.U32, width: 0.U32, height: 0.U32 })
    w_sum = List.fold(s1, 0.U32, |acc, s| acc + s.rect.width)
    w_sum == 10.U32 and List.len(s2) == 2
}

# SidePanel id_default_home tiles full 1280x800 rect cleanly with zero overflow and valid hit_test
expect {
    slots = Layout.solve(Layout.preset_id_default_home, { x: 0.U32, y: 0.U32, width: 1280.U32, height: 800.U32 })
    hit_center = Layout.hit_test(slots, 640.U32, 400.U32)
    hit_top = Layout.hit_test(slots, 640.U32, 5.U32)
    hit_left = Layout.hit_test(slots, 20.U32, 400.U32)
    hit_right = Layout.hit_test(slots, 1260.U32, 400.U32)
    hit_out = Layout.hit_test(slots, 2000.U32, 2000.U32)
    c_ok = match hit_center {
        Ok(s) => s.slot_id == "explore_graph"
        Err(_) => Bool.False
    }
    t_ok = match hit_top {
        Ok(s) => s.slot_id == "qotd"
        Err(_) => Bool.False
    }
    l_ok = match hit_left {
        Ok(s) => s.slot_id == "stream"
        Err(_) => Bool.False
    }
    r_ok = match hit_right {
        Ok(s) => s.slot_id == "discover"
        Err(_) => Bool.False
    }
    o_ok = match hit_out {
        Err(NotFound) => Bool.True
        Ok(_) => Bool.False
    }
    c_ok and t_ok and l_ok and r_ok and o_ok
}

# Tabs activates only active_idx for hit_test while collect_slots keeps all tabs alive
expect {
    slots = Layout.solve(Layout.preset_tabbed, { x: 0.U32, y: 0.U32, width: 80.U32, height: 24.U32 })
    all_leaves = Layout.collect_slots(Layout.preset_tabbed)
    active_count = List.count_if(slots, |s| s.active)
    hit = Layout.hit_test(slots, 10.U32, 5.U32)
    hit_ok = match hit {
        Ok(s) => s.slot_id == "tab_1" and s.rect.y == 1.U32 and s.rect.height == 23.U32
        Err(_) => Bool.False
    }
    List.len(all_leaves) == 3 and active_count == 1 and hit_ok
}

# JSON encode/decode round-trip across every LayoutNode variant (all 12 presets)
expect List.fold(Layout.preset_names, Bool.True, |ok, name| {
    if !ok {
        Bool.False
    } else {
        match Layout.preset(name) {
            Err(_) => Bool.False
            Ok(node) => {
                encoded = Layout.encode(node)
                match Layout.decode(encoded) {
                    Ok(roundtripped) => Layout.encode(roundtripped) == encoded
                    Err(_) => Bool.False
                }
            }
        }
    }
})

# Breakpoint thresholds (px and cols) and SM 5-page breakdown of id_default_home
expect Layout.breakpoint_px(1280.U32) == XL
expect Layout.breakpoint_px(1024.U32) == LG
expect Layout.breakpoint_px(640.U32) == MD
expect Layout.breakpoint_px(639.U32) == SM
expect Layout.breakpoint_cols(120.U32) == XL
expect Layout.breakpoint_cols(90.U32) == LG
expect Layout.breakpoint_cols(60.U32) == MD
expect Layout.breakpoint_cols(59.U32) == SM

expect {
    pages = Layout.split_for_breakpoint(Layout.preset_id_default_home, SM)
    page_ids = List.map(pages, |p| p.id)
    orig_sessions = List.map(Layout.collect_slots(Layout.preset_id_default_home), |s| s.session_id)
    page_sessions = List.fold(pages, [], |acc, p| List.concat(acc, List.map(Layout.collect_slots(p.root), |s| s.session_id)))
    all_preserved = List.fold(orig_sessions, Bool.True, |ok, sid| ok and List.any(page_sessions, |ps| ps == sid))
    page_ids == ["explore_graph", "stream", "discover", "apps", "qotd"] and all_preserved
}

# XL, LG, MD breakpoints also preserve all slot_id and session_id entries
expect {
    orig = Layout.collect_slots(Layout.preset_id_default_home)
    check_bp = |bp| {
        pages = Layout.split_for_breakpoint(Layout.preset_id_default_home, bp)
        found = List.fold(pages, [], |acc, p| List.concat(acc, Layout.collect_slots(p.root)))
        List.fold(orig, Bool.True, |ok, s| {
            ok and List.any(found, |f| f.slot_id == s.slot_id and f.session_id == s.session_id)
        })
    }
    check_bp(XL) and check_bp(LG) and check_bp(MD) and check_bp(SM)
}

# 1m3 (4 slots) and 2m3 (5 slots) tile 100x60 completely with exact area 6000
expect {
    s1 = Layout.solve(Layout.preset_1m3, { x: 0.U32, y: 0.U32, width: 100.U32, height: 60.U32 })
    s2 = Layout.solve(Layout.preset_2m3, { x: 0.U32, y: 0.U32, width: 100.U32, height: 60.U32 })
    a1 = List.fold(s1, 0.U64, |acc, s| acc + U32.to_u64(s.rect.width) * U32.to_u64(s.rect.height))
    a2 = List.fold(s2, 0.U64, |acc, s| acc + U32.to_u64(s.rect.width) * U32.to_u64(s.rect.height))
    List.len(s1) == 4 and a1 == 6000.U64 and List.len(s2) == 5 and a2 == 6000.U64
}

# SidePanel with excessive weights (>= 100) clamps cleanly without underflow or overflow
expect {
    heavy = SidePanel({
        sides: [
            { pos: Left, weight: 80.U16, collapsible: Bool.True, node: Layout.leaf("l", "", "", "L") },
            { pos: Right, weight: 80.U16, collapsible: Bool.True, node: Layout.leaf("r", "", "", "R") },
            { pos: Top, weight: 80.U16, collapsible: Bool.True, node: Layout.leaf("t", "", "", "T") },
            { pos: Bottom, weight: 80.U16, collapsible: Bool.True, node: Layout.leaf("b", "", "", "B") },
        ],
        center: Layout.leaf("c", "", "", "C"),
    })
    slots = Layout.solve(heavy, { x: 0.U32, y: 0.U32, width: 100.U32, height: 100.U32 })
    area = List.fold(slots, 0.U64, |acc, s| acc + U32.to_u64(s.rect.width) * U32.to_u64(s.rect.height))
    all_in_bounds = List.fold(slots, Bool.True, |ok, s| {
        ok and s.rect.x + s.rect.width <= 100.U32 and s.rect.y + s.rect.height <= 100.U32
    })
    List.len(slots) == 5 and area == 10000.U64 and all_in_bounds
}

# Invalid JSON and unknown kinds are rejected cleanly
expect match Layout.decode("{not json") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"bogus\"}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\"} trailing") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}

# Integer overflow and I64::MIN never trap; out-of-range integers return Err(InvalidJson)
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":99999999999999999999}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":9223372036854775808}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":9223372036854775807}") {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":-9223372036854775808}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":-9223372036854775808}") {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":-9223372036854775809}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":-99999999999999999999}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}

# Trailing commas in JSON objects and arrays are rejected cleanly
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"split\",\"dir\":\"h\",\"weights\":[1,2,],\"children\":[]}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}

# Out-of-range u16/u32 values and wrong JSON types are rejected (zero silent wrap)
expect match Layout.decode("{\"kind\":\"side_panel\",\"sides\":[{\"pos\":\"left\",\"weight\":65536,\"collapsible\":false,\"node\":{\"kind\":\"leaf\",\"slot_id\":\"l\"}}],\"center\":{\"kind\":\"leaf\",\"slot_id\":\"c\"}}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"side_panel\",\"sides\":[{\"pos\":\"left\",\"weight\":-1,\"collapsible\":false,\"node\":{\"kind\":\"leaf\",\"slot_id\":\"l\"}}],\"center\":{\"kind\":\"leaf\",\"slot_id\":\"c\"}}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"side_panel\",\"sides\":[{\"pos\":\"left\",\"weight\":\"bad\",\"collapsible\":false,\"node\":{\"kind\":\"leaf\",\"slot_id\":\"l\"}}],\"center\":{\"kind\":\"leaf\",\"slot_id\":\"c\"}}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":4294967296}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":-1}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_h\":\"nope\"}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"tabs\",\"active_idx\":4294967296,\"tabs\":[]}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"tabs\",\"active_idx\":-1,\"tabs\":[]}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":4294967295,\"min_h\":0}") {
    Ok(Leaf(l)) => l.min_w == 4294967295.U32 and l.min_h == 0.U32
    _ => Bool.False
}

# Unpaired UTF-16 surrogates are rejected; valid surrogate pairs decode to UTF-8
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\uD800\"}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\uDFFF\"}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\uD83D\\u0041\"}") {
    Err(InvalidJson) => Bool.True
    Ok(_) => Bool.False
}
expect match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\uD83D\\uDE80\"}") {
    Ok(Leaf(l)) => l.slot_id == "🚀"
    _ => Bool.False
}

# Slot query helpers: find_slot, active_slots, and total_active_area
expect {
    slots = Layout.solve(Layout.preset_tabbed, { x: 0.U32, y: 0.U32, width: 80.U32, height: 24.U32 })
    active = Layout.active_slots(slots)
    found = match Layout.find_slot(slots, "tab_2") {
        Ok(s) => !s.active and s.rect.width == 0.U32
        Err(_) => Bool.False
    }
    missing = match Layout.find_slot(slots, "no_such_slot") {
        Err(NotFound) => Bool.True
        Ok(_) => Bool.False
    }
    List.len(active) == 1 and Layout.total_active_area(slots) == 1840.U64 and found and missing
}

# Rect & slot query helpers: rect_area, rect_contains_point, slot_ids, active_slot_ids, find_slot_by_session
expect {
    r = { x: 10.U32, y: 20.U32, width: 30.U32, height: 40.U32 }
    empty = { x: 10.U32, y: 20.U32, width: 0.U32, height: 40.U32 }
    edge = { x: 4294967290.U32, y: 0.U32, width: 5.U32, height: 2.U32 }
    Layout.rect_area(r) == 1200.U64
        and Layout.rect_area(empty) == 0.U64
        and Layout.rect_contains_point(r, 10.U32, 20.U32)
        and Layout.rect_contains_point(r, 39.U32, 59.U32)
        and !Layout.rect_contains_point(r, 40.U32, 20.U32)
        and !Layout.rect_contains_point(r, 10.U32, 60.U32)
        and !Layout.rect_contains_point(empty, 10.U32, 20.U32)
        and Layout.rect_contains_point(edge, 4294967294.U32, 1.U32)
        and !Layout.rect_contains_point(edge, 4294967295.U32, 1.U32)
}

expect {
    slots = Layout.solve(Layout.preset_tabbed, { x: 0.U32, y: 0.U32, width: 80.U32, height: 24.U32 })
    by_sess = match Layout.find_slot_by_session(slots, "sess_tab_2") {
        Ok(s) => s.slot_id == "tab_2" and !s.active
        Err(_) => Bool.False
    }
    missing = match Layout.find_slot_by_session(slots, "sess_none") {
        Err(NotFound) => Bool.True
        Ok(_) => Bool.False
    }
    Layout.slot_ids(Layout.preset_tabbed) == ["tab_1", "tab_2", "tab_3"]
        and Layout.active_slot_ids(slots) == ["tab_1"]
        and by_sess
        and missing
}

# Rect geometry helpers: rect_is_empty, rect_contains_rect, rect_inset, rect_union
expect {
    outer = { x: 10.U32, y: 20.U32, width: 100.U32, height: 80.U32 }
    inner = { x: 20.U32, y: 30.U32, width: 40.U32, height: 30.U32 }
    empty = { x: 0.U32, y: 0.U32, width: 0.U32, height: 10.U32 }
    inset = Layout.rect_inset(outer, 5.U32)
    collapsed = Layout.rect_inset({ x: 10.U32, y: 10.U32, width: 6.U32, height: 4.U32 }, 5.U32)
    unioned = Layout.rect_union(
        { x: 0.U32, y: 5.U32, width: 10.U32, height: 10.U32 },
        { x: 15.U32, y: 0.U32, width: 10.U32, height: 20.U32 },
    )
    Layout.rect_is_empty(empty)
        and !Layout.rect_is_empty(outer)
        and Layout.rect_contains_rect(outer, inner)
        and !Layout.rect_contains_rect(inner, outer)
        and !Layout.rect_contains_rect(outer, empty)
        and inset == { x: 15.U32, y: 25.U32, width: 90.U32, height: 70.U32 }
        and Layout.rect_is_empty(collapsed)
        and unioned == { x: 0.U32, y: 0.U32, width: 25.U32, height: 20.U32 }
        and Layout.rect_union(empty, inner) == inner
}
