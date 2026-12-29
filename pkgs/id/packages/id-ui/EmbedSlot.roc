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

    ## True when the slot names its app and slot, and a Wasm slot also names
    ## the module it loads.
    is_valid : Spec -> Bool
    is_valid = |spec| {
        has_ids = spec.app_id != "" and spec.slot != ""
        has_src = match spec.kind {
            App => Bool.True
            Wasm => spec.src != ""
        }
        has_ids and has_src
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

    ## Parse a semantic wire record back into a typed Spec, rejecting unknown kind or mode labels.
    from_wire : Wire -> Try(Spec, [UnknownKind, UnknownMode])
    from_wire = |wire| match Kind.from_str(wire.kind) {
        Err(UnknownKind) => Err(UnknownKind)
        Ok(kind) => match wire.mode {
            "embed" => Ok({
                kind,
                app_id: wire.app_id,
                slot: wire.slot,
                mode: Layout.EmbedMode.Embed,
                src: wire.src,
                caps: wire.caps,
                fallback: wire.fallback,
            })
            "integrate" => Ok({
                kind,
                app_id: wire.app_id,
                slot: wire.slot,
                mode: Layout.EmbedMode.Integrate,
                src: wire.src,
                caps: wire.caps,
                fallback: wire.fallback,
            })
            _ => Err(UnknownMode)
        }
    }

    ## Idempotently add a non-empty capability string to the slot spec.
    with_cap : Spec, Str -> Spec
    with_cap = |spec, cap| {
        if cap == "" or has_cap(spec, cap) {
            spec
        } else {
            { ..spec, caps: List.append(spec.caps, cap) }
        }
    }

    ## Remove a capability string from the slot spec if present.
    without_cap : Spec, Str -> Spec
    without_cap = |spec, target| {
        ..spec,
        caps: List.keep_if(spec.caps, |cap| cap != target),
    }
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
    and !EmbedSlot.is_app(spec)
    and EmbedSlot.has_cap(spec, "gamepad")
    and !EmbedSlot.has_cap(spec, "camera")
    and !EmbedSlot.has_fallback(spec)
    and EmbedSlot.has_fallback(updated)
    and wire.kind == "wasm"
    and wire.mode == "integrate"
}

expect {
    spec : EmbedSlot.Spec
    spec = {
        kind: EmbedSlot.Kind.App,
        app_id: "notes",
        slot: "side",
        mode: Layout.EmbedMode.Embed,
        src: "/app/notes",
        caps: ["storage"],
        fallback: "Unavailable",
    }
    wire = EmbedSlot.to_wire(spec)
    roundtrip_ok = match EmbedSlot.from_wire(wire) {
        Ok(parsed) =>
            EmbedSlot.is_app(parsed)
                and parsed.mode.to_str() == "embed"
                and parsed.app_id == "notes"
                and EmbedSlot.has_cap(parsed, "storage")
        Err(_) => Bool.False
    }
    bad_mode_ok = match EmbedSlot.from_wire({ ..wire, mode: "popup" }) {
        Err(UnknownMode) => Bool.True
        _ => Bool.False
    }
    added = EmbedSlot.with_cap(EmbedSlot.with_cap(spec, "audio"), "audio")
    removed = EmbedSlot.without_cap(added, "storage")
    roundtrip_ok
    and bad_mode_ok
    and List.len(added.caps) == 2
    and EmbedSlot.has_cap(added, "audio")
    and !EmbedSlot.has_cap(removed, "storage")
    and List.len(removed.caps) == 1
}
