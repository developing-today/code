import layout.Layout
import ui.EmbedSlot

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
