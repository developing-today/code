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

        from_str : Str -> Try(Kind, [InvalidEmbedKind])
        from_str = |raw| match raw {
            "app" => Ok(App)
            "wasm" => Ok(Wasm)
            _ => Err(InvalidEmbedKind)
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

    ## Parse a semantic wire record back into a typed `Spec`.
    from_wire : Wire -> Try(Spec, [InvalidEmbedKind])
    from_wire = |wire| match Kind.from_str(wire.kind) {
        Ok(kind) => Ok({
            kind,
            app_id: wire.app_id,
            slot: wire.slot,
            mode: Layout.EmbedMode.from_str(wire.mode),
            src: wire.src,
            caps: wire.caps,
            fallback: wire.fallback,
        })
        Err(InvalidEmbedKind) => Err(InvalidEmbedKind)
    }

    ## True when the embed slot declares non-empty identifiers and (for Wasm) a module source.
    is_valid : Spec -> Bool
    is_valid = |spec| {
        has_ids = spec.app_id != "" and spec.slot != ""
        has_src = match spec.kind {
            App => Bool.True
            Wasm => spec.src != ""
        }
        has_ids and has_src
    }

    ## True when the embed slot requests a specific named host capability.
    has_cap : Spec, Str -> Bool
    has_cap = |spec, cap| match List.find_first(spec.caps, |item| item == cap) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}
