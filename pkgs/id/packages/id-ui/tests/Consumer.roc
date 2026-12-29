import layout.Layout
import ui.FocusTrap
import ui.EmbedSlot
import ui.FocusRing
import ui.Viewport
import ui.SplitPane

## Consumer-level examples for the typed embed-slot contract.
Consumer := {}.{}

# Oracle: a Wasm embed preserves payload fields and uses the existing Layout mode wire value.
wasm_spec : EmbedSlot.Spec
wasm_spec = {
    kind: EmbedSlot.Kind.Wasm,
    app_id: "chess",
    slot: "board",
    mode: Layout.EmbedMode.Integrate,
    src: "/apps/chess.wasm",
    caps: ["world.read"],
    fallback: "Open the app",
}

wasm_wire = EmbedSlot.to_wire(wasm_spec)
expect wasm_wire == {
    kind: "wasm",
    app_id: "chess",
    slot: "board",
    mode: "integrate",
    src: "/apps/chess.wasm",
    caps: ["world.read"],
    fallback: "Open the app",
}

# Oracle: the alternate closed Kind and shared EmbedMode produce their stable wire labels.
app_wire = EmbedSlot.to_wire({
    kind: EmbedSlot.Kind.App,
    app_id: "calendar",
    slot: "agenda",
    mode: Layout.EmbedMode.Embed,
    src: "",
    caps: [],
    fallback: "",
})
expect app_wire.kind == "app" and app_wire.mode == "embed"

# Oracle: typed EmbedSlot specs round-trip cleanly through Wire and reject unknown kinds.
expect EmbedSlot.is_valid(wasm_spec)
expect EmbedSlot.has_cap(wasm_spec, "world.read")
expect !EmbedSlot.has_cap(wasm_spec, "world.write")

expect match EmbedSlot.from_wire(wasm_wire) {
    Ok(roundtripped) =>
        EmbedSlot.Kind.is_eq(roundtripped.kind, EmbedSlot.Kind.Wasm) and
        Layout.EmbedMode.is_eq(roundtripped.mode, Layout.EmbedMode.Integrate) and
        roundtripped.app_id == "chess" and
        roundtripped.slot == "board" and
        roundtripped.src == "/apps/chess.wasm" and
        EmbedSlot.has_cap(roundtripped, "world.read")
    Err(_) => Bool.False
}

expect match EmbedSlot.from_wire({ ..wasm_wire, kind: "iframe" }) {
    Err(UnknownKind) => Bool.True
    _ => Bool.False
}

expect !EmbedSlot.is_valid({ ..wasm_spec, src: "" })
expect !EmbedSlot.is_valid({ ..wasm_spec, app_id: "" })
expect EmbedSlot.is_valid({
    kind: EmbedSlot.Kind.App,
    app_id: "calendar",
    slot: "agenda",
    mode: Layout.EmbedMode.Embed,
    src: "",
    caps: [],
    fallback: "",
})

## FocusRing, Viewport: one public behaviour each, through the package.
expect FocusRing.current(FocusRing.init([])) == Err(NoFocus)
expect Viewport.classify_width(360) == Compact

## SplitPane: one public behaviour each, through the package.
expect SplitPane.layout_mode({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.False }) == SplitPane

# Wrapping inside a dialog preserves the outside focus target on release.
expect match FocusTrap.create(2) {
    Ok(trap) => {
        opened = FocusTrap.activate(trap, 7)
        wrapped = FocusTrap.step_next(FocusTrap.step_next(opened))
        released = FocusTrap.deactivate(wrapped)
        wrapped.current_slot == 0 and !released.state.active and released.restore_slot == 7
    }
    Err(_) => Bool.False
}
expect FocusTrap.create(0) == Err(ZeroSlots)
