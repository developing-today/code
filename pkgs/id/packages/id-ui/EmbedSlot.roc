## Closed embed kind plus layout-aligned slot mode for semantic UI.
import layout.Layout

EmbedSlot := {}.{
    Kind := [App, Wasm].{
        is_eq : Kind, Kind -> Bool
        is_eq = |a, b| to_str(a) == to_str(b)

        to_str : Kind -> Str
        to_str = |kind| match kind {
            App => "app"
            Wasm => "wasm"
        }

        from_str : Str -> Try(Kind, [UnknownKind])
        from_str = |raw| match raw {
            "app" => Ok(App)
            "wasm" => Ok(Wasm)
            _ => Err(UnknownKind)
        }
    }

    ## Fields required to describe one embedded app or Wasm asset.
    Spec : {
        kind : Kind,
        app_id : Str,
        slot : Str,
        mode : Layout.EmbedMode,
        src : Str,
        caps : List(Str),
        fallback : Str,
    }

    ## Current semantic wire shape for an embed slot (matches `Ui.EmbedSlotSpec`).
    Wire : {
        kind : Str,
        app_id : Str,
        slot : Str,
        mode : Str,
        src : Str,
        caps : List(Str),
        fallback : Str,
    }

    ## Lower the typed contract to the existing semantic wire labels.
    to_wire : Spec -> Wire
    to_wire = |spec| {
        kind: spec.kind.to_str(),
        app_id: spec.app_id,
        slot: spec.slot,
        mode: spec.mode.to_str(),
        src: spec.src,
        caps: spec.caps,
        fallback: spec.fallback,
    }

    ## True when the embed slot hosts a native/Roc app.
    is_app : Spec -> Bool
    is_app = |spec| spec.kind.to_str() == "app"

    ## True when the embed slot hosts a Wasm asset.
    is_wasm : Spec -> Bool
    is_wasm = |spec| spec.kind.to_str() == "wasm"

    ## True when the requested capability string is declared on the slot spec.
    has_cap : Spec, Str -> Bool
    has_cap = |spec, target| List.fold(spec.caps, Bool.False, |found, cap|
        found or cap == target
    )

    ## True when the slot declares a non-empty fallback message or target.
    has_fallback : Spec -> Bool
    has_fallback = |spec| spec.fallback != ""

    ## Return a copy of the slot spec with an updated fallback string.
    with_fallback : Spec, Str -> Spec
    with_fallback = |spec, fallback| { ..spec, fallback }
}

expect {
    match EmbedSlot.Kind.from_str("app") {
        Ok(k) => k.to_str() == "app"
        Err(_) => Bool.False
    }
}

expect {
    match EmbedSlot.Kind.from_str("wasm") {
        Ok(k) => k.to_str() == "wasm"
        Err(_) => Bool.False
    }
}

expect {
    match EmbedSlot.Kind.from_str("iframe") {
        Err(UnknownKind) => Bool.True
        _ => Bool.False
    }
}

expect {
    spec : EmbedSlot.Spec
    spec = {
        kind: EmbedSlot.Kind.Wasm,
        app_id: "chess",
        slot: "main",
        mode: Layout.EmbedMode.Integrate,
        src: "/wasm/chess.wasm",
        caps: ["audio", "gamepad"],
        fallback: "",
    }
    wire = EmbedSlot.to_wire(spec)
    updated = EmbedSlot.with_fallback(spec, "Wasm unavailable")
    EmbedSlot.is_wasm(spec)
    and not EmbedSlot.is_app(spec)
    and EmbedSlot.has_cap(spec, "gamepad")
    and not EmbedSlot.has_cap(spec, "camera")
    and not EmbedSlot.has_fallback(spec)
    and EmbedSlot.has_fallback(updated)
    and wire.kind == "wasm"
    and wire.mode == "integrate"
}
